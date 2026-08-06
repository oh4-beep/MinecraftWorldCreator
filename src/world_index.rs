//! Searchable place and street index written alongside a generated world.
//!
//! Arnis already knows every name OpenStreetMap carries for the area it builds —
//! parks, shops, streets, house numbers — but that all gets thrown away once the
//! blocks are placed. This module keeps it, writing `arnis_index.json` into the
//! world folder so a server plugin can answer "where is Yarkon" or "take me to
//! Barth 13" without re-querying OSM.
//!
//! The file holds two things:
//!
//! - **Places**: anything with a name, plus every mapped street address, each
//!   pinned to a Minecraft X/Y/Z.
//! - **A routing graph**: the road and footpath network as nodes and edges, so
//!   the plugin can compute a walking or driving route rather than pointing in a
//!   straight line through buildings.
//!
//! Coordinates are absolute Minecraft block positions, so the plugin can use
//! them directly without knowing anything about the source projection.

use crate::coordinate_system::cartesian::{XZBBox, XZPoint};
use crate::ground::Ground;
use crate::osm_parser::{ProcessedElement, ProcessedWay};
use colored::Colorize;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

/// Index format version, so the plugin can reject a file it doesn't understand.
const INDEX_VERSION: u32 = 1;

/// Above this many graph nodes the routing network is dropped rather than
/// written. A country-sized generation would otherwise produce a file too large
/// to be useful, and routing across it isn't meaningful anyway. Places are
/// always kept — search still works without turn-by-turn directions.
const MAX_GRAPH_NODES: usize = 400_000;

/// Highway values that a car cannot use.
const FOOT_ONLY_HIGHWAYS: &[&str] = &[
    "footway",
    "path",
    "steps",
    "pedestrian",
    "cycleway",
    "bridleway",
    "corridor",
    "track",
];

/// Highway values that are not routable at all.
const NON_ROUTABLE_HIGHWAYS: &[&str] = &["proposed", "construction", "raceway", "escape"];

#[derive(Serialize)]
pub struct WorldIndex {
    pub version: u32,
    pub generator: String,
    /// Absolute Minecraft bounds of the generated area.
    pub bounds: Bounds,
    pub places: Vec<Place>,
    pub graph: Graph,
}

#[derive(Serialize)]
pub struct Bounds {
    pub min_x: i32,
    pub max_x: i32,
    pub min_z: i32,
    pub max_z: i32,
}

#[derive(Serialize)]
pub struct Place {
    /// What the player types and what gets shown back to them.
    pub name: String,
    /// Coarse category, e.g. `park`, `restaurant`, `street`, `address`.
    pub kind: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// Road network as a flat node list plus edges, ready for A* on the plugin side.
#[derive(Serialize)]
pub struct Graph {
    /// Node positions, `[x, z]` pairs indexed by node id.
    pub nodes: Vec<[i32; 2]>,
    /// `[from, to, car]` — `car` is 1 when a vehicle may use the segment.
    /// Edges are undirected; one-ways aren't modelled.
    pub edges: Vec<[u32; 3]>,
}

/// Tag keys that name a feature, in the order we prefer them.
// `operator` and localized names are dropped at parse time, so they are not
// worth checking here; `name:en` is preserved specifically for this index.
const NAME_KEYS: &[&str] = &["name:en", "name", "int_name", "brand"];

fn display_name(tags: &HashMap<String, String>) -> Option<&str> {
    NAME_KEYS
        .iter()
        .find_map(|k| tags.get(*k))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
}

/// Coarse category for a feature, used for grouping and icons in the plugin.
fn classify(tags: &HashMap<String, String>) -> Option<String> {
    // Most specific first: a named restaurant inside a building should read as a
    // restaurant, not as "building".
    for key in [
        "amenity",
        "shop",
        "tourism",
        "leisure",
        "historic",
        "office",
        "healthcare",
        "railway",
        "aeroway",
        "man_made",
        "natural",
        "landuse",
        "place",
    ] {
        if let Some(v) = tags.get(key) {
            if v != "yes" {
                return Some(v.clone());
            }
        }
    }
    if tags.contains_key("highway") {
        return Some("street".to_string());
    }
    if tags.contains_key("building") {
        return Some("building".to_string());
    }
    None
}

/// Centre of a way, as the mean of its node positions.
fn way_center(way: &ProcessedWay) -> Option<(i32, i32)> {
    if way.nodes.is_empty() {
        return None;
    }
    let (sx, sz) = way
        .nodes
        .iter()
        .fold((0i64, 0i64), |(ax, az), n| (ax + n.x as i64, az + n.z as i64));
    let count = way.nodes.len() as i64;
    Some(((sx / count) as i32, (sz / count) as i32))
}

/// Builds the index for a generated area.
pub fn build(elements: &[ProcessedElement], xzbbox: &XZBBox, ground: &Ground) -> WorldIndex {
    let mut places: Vec<Place> = Vec::new();
    // Streets are split into many ways; collapse them so "Yarkon" is one result
    // rather than forty. Keyed on name, accumulating a centre.
    let mut streets: HashMap<String, (i64, i64, i64)> = HashMap::new();

    // Node ids in the routing graph, keyed on position so ways that share a
    // junction share the node and the graph is actually connected.
    let mut node_ids: HashMap<(i32, i32), u32> = HashMap::new();
    let mut nodes: Vec<[i32; 2]> = Vec::new();
    let mut edges: Vec<[u32; 3]> = Vec::new();
    let mut graph_overflow = false;

    // Ground level lookup expects coordinates relative to the bbox origin.
    let surface_y = |x: i32, z: i32| -> i32 {
        ground.level(XZPoint::new(x - xzbbox.min_x(), z - xzbbox.min_z())) + 1
    };

    let mut push_place = |places: &mut Vec<Place>, name: &str, kind: String, x: i32, z: i32| {
        places.push(Place {
            name: name.to_string(),
            kind,
            x,
            y: surface_y(x, z),
            z,
        });
    };

    for element in elements {
        let tags = element.tags();

        // Street addresses: "Barth 13" is how a person searches, so store it that way.
        if let (Some(street), Some(number)) =
            (tags.get("addr:street"), tags.get("addr:housenumber"))
        {
            let pos = match element {
                ProcessedElement::Node(n) => Some((n.x, n.z)),
                ProcessedElement::Way(w) => way_center(w),
                ProcessedElement::Relation(_) => None,
            };
            if let Some((x, z)) = pos {
                let label = format!("{} {}", street.trim(), number.trim());
                push_place(&mut places, &label, "address".to_string(), x, z);
            }
        }

        let name = display_name(tags).map(|s| s.to_string());
        let is_highway = tags.contains_key("highway");

        // Roads: fold into the street index and extend the routing graph.
        if let ProcessedElement::Way(way) = element {
            if let Some(highway) = tags.get("highway") {
                if !NON_ROUTABLE_HIGHWAYS.contains(&highway.as_str()) {
                    let car = !FOOT_ONLY_HIGHWAYS.contains(&highway.as_str());

                    if !graph_overflow {
                        let mut previous: Option<u32> = None;
                        for node in &way.nodes {
                            let key = (node.x, node.z);
                            let id = match node_ids.get(&key) {
                                Some(id) => *id,
                                None => {
                                    if nodes.len() >= MAX_GRAPH_NODES {
                                        graph_overflow = true;
                                        break;
                                    }
                                    let id = nodes.len() as u32;
                                    nodes.push([node.x, node.z]);
                                    node_ids.insert(key, id);
                                    id
                                }
                            };
                            if let Some(prev) = previous {
                                if prev != id {
                                    edges.push([prev, id, u32::from(car)]);
                                }
                            }
                            previous = Some(id);
                        }
                    }

                    if let Some(ref name) = name {
                        if let Some((cx, cz)) = way_center(way) {
                            let entry = streets.entry(name.clone()).or_insert((0, 0, 0));
                            entry.0 += cx as i64;
                            entry.1 += cz as i64;
                            entry.2 += 1;
                        }
                    }
                }
            }
        }

        // Everything else that carries a name becomes a searchable place.
        // Streets are handled above so they collapse to one entry each.
        if let Some(name) = name {
            if !is_highway {
                if let Some(kind) = classify(tags) {
                    let pos = match element {
                        ProcessedElement::Node(n) => Some((n.x, n.z)),
                        ProcessedElement::Way(w) => way_center(w),
                        ProcessedElement::Relation(_) => None,
                    };
                    if let Some((x, z)) = pos {
                        push_place(&mut places, &name, kind, x, z);
                    }
                }
            }
        }
    }

    for (name, (sx, sz, count)) in streets {
        if count > 0 {
            let (x, z) = ((sx / count) as i32, (sz / count) as i32);
            push_place(&mut places, &name, "street".to_string(), x, z);
        }
    }

    if graph_overflow {
        eprintln!(
            "{}",
            format!(
                "Warning: road network exceeds {MAX_GRAPH_NODES} nodes; \
                 navigation is disabled for this world but search still works."
            )
            .yellow()
            .bold()
        );
        nodes.clear();
        edges.clear();
    }

    WorldIndex {
        version: INDEX_VERSION,
        generator: format!("arnis {}", env!("CARGO_PKG_VERSION")),
        bounds: Bounds {
            min_x: xzbbox.min_x(),
            max_x: xzbbox.max_x(),
            min_z: xzbbox.min_z(),
            max_z: xzbbox.max_z(),
        },
        places,
        graph: Graph { nodes, edges },
    }
}

/// Writes the index into a world folder as `arnis_index.json`.
pub fn write(index: &WorldIndex, world_path: &Path) -> Result<(), String> {
    let path = world_path.join("arnis_index.json");
    let json =
        serde_json::to_vec(index).map_err(|e| format!("Failed to serialise world index: {e}"))?;
    std::fs::write(&path, json).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    println!(
        "World index written: {} places, {} road nodes",
        index.places.len(),
        index.graph.nodes.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm_parser::ProcessedNode;

    fn tags(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn prefers_english_names() {
        let t = tags(&[("name", "תל אביב"), ("name:en", "Tel Aviv")]);
        assert_eq!(display_name(&t), Some("Tel Aviv"));
        let t = tags(&[("name", "Yarkon")]);
        assert_eq!(display_name(&t), Some("Yarkon"));
        // Blank names are not names.
        let t = tags(&[("name", "   ")]);
        assert_eq!(display_name(&t), None);
    }

    #[test]
    fn classifies_by_most_specific_tag() {
        // A restaurant in a building reads as a restaurant.
        let t = tags(&[("building", "yes"), ("amenity", "restaurant")]);
        assert_eq!(classify(&t).as_deref(), Some("restaurant"));
        // building=yes alone is still a building.
        let t = tags(&[("building", "yes")]);
        assert_eq!(classify(&t).as_deref(), Some("building"));
        // A bare name with nothing to classify it is skipped.
        assert_eq!(classify(&tags(&[("name", "x")])), None);
    }

    #[test]
    fn way_center_is_the_mean_of_its_nodes() {
        let node = |x, z| ProcessedNode {
            id: 0,
            tags: HashMap::new(),
            x,
            z,
        };
        let way = ProcessedWay {
            id: 1,
            nodes: vec![node(0, 0), node(10, 0), node(10, 10), node(0, 10)],
            tags: HashMap::new(),
        };
        assert_eq!(way_center(&way), Some((5, 5)));

        let empty = ProcessedWay {
            id: 2,
            nodes: vec![],
            tags: HashMap::new(),
        };
        assert_eq!(way_center(&empty), None);
    }

    #[test]
    fn foot_only_ways_are_not_car_routable() {
        assert!(FOOT_ONLY_HIGHWAYS.contains(&"footway"));
        assert!(FOOT_ONLY_HIGHWAYS.contains(&"steps"));
        assert!(!FOOT_ONLY_HIGHWAYS.contains(&"residential"));
        assert!(NON_ROUTABLE_HIGHWAYS.contains(&"construction"));
    }
}
