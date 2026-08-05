//! Processing of historic elements.
//!
//! This module handles historic OSM elements including:
//! - `historic=memorial` - Memorials, monuments, and commemorative structures

use crate::args::Args;
use crate::block_definitions::*;
use crate::deterministic_rng::element_rng;
use crate::floodfill_cache::FloodFillCache;
use crate::osm_parser::{ProcessedNode, ProcessedWay};
use crate::world_editor::WorldEditor;
use rand::Rng;

/// Generate historic structures from node elements
pub fn generate_historic(editor: &mut WorldEditor, node: &ProcessedNode) {
    // Skip if 'layer' or 'level' is negative in the tags
    if let Some(layer) = node.tags.get("layer") {
        if layer.parse::<i32>().unwrap_or(0) < 0 {
            return;
        }
    }

    if let Some(level) = node.tags.get("level") {
        if level.parse::<i32>().unwrap_or(0) < 0 {
            return;
        }
    }

    if let Some(historic_type) = node.tags.get("historic") {
        match historic_type.as_str() {
            "memorial" => generate_memorial(editor, node),
            "monument" => generate_monument(editor, node),
            "wayside_cross" => generate_wayside_cross(editor, node),
            _ => {}
        }
    }
}

/// Generate a memorial structure
///
/// Memorials come in many forms. We determine the type from the `memorial` tag:
/// - plaque: Simple wall-mounted or standing plaque
/// - statue: A statue on a pedestal
/// - sculpture: Artistic sculpture
/// - stone/stolperstein: Memorial stone
/// - bench: Memorial bench (already handled by amenity=bench typically)
/// - cross: Memorial cross
/// - obelisk: Tall pointed pillar
/// - stele: Upright stone slab
/// - bust: Bust on a pedestal
/// - Default: A general monument/pillar
fn generate_memorial(editor: &mut WorldEditor, node: &ProcessedNode) {
    let x = node.x;
    let z = node.z;

    // Use deterministic RNG for consistent results
    let mut rng = element_rng(node.id);

    // Get memorial subtype
    let memorial_type = node
        .tags
        .get("memorial")
        .map(|s| s.as_str())
        .unwrap_or("yes");

    match memorial_type {
        "plaque" => {
            // Simple plaque on a small stand
            editor.set_block(STONE_BRICKS, x, 1, z, None, None);
            editor.set_block(STONE_BRICK_SLAB, x, 2, z, None, None);
        }
        "statue" | "sculpture" | "bust" => {
            // Statue on a pedestal
            editor.set_block(STONE_BRICKS, x, 1, z, None, None);
            editor.set_block(CHISELED_STONE_BRICKS, x, 2, z, None, None);

            // Use polished andesite for bronze/metal statue appearance
            let statue_block = if rng.random_bool(0.5) {
                POLISHED_ANDESITE
            } else {
                POLISHED_DIORITE
            };
            editor.set_block(statue_block, x, 3, z, None, None);
            editor.set_block(statue_block, x, 4, z, None, None);
            editor.set_block(STONE_BRICK_WALL, x, 5, z, None, None);
        }
        "stone" | "stolperstein" => {
            // Simple memorial stone embedded in ground
            let stone_block = if memorial_type == "stolperstein" {
                GOLD_BLOCK // Stolpersteine are brass/gold colored
            } else {
                STONE
            };
            editor.set_block(stone_block, x, 0, z, None, None);
        }
        "cross" | "war_memorial" => {
            // Memorial cross
            generate_cross(editor, x, z, 5);
        }
        "obelisk" => {
            // Tall pointed pillar with fixed height
            // Base layer at Y=1
            for dx in -1..=1 {
                for dz in -1..=1 {
                    editor.set_block(STONE_BRICKS, x + dx, 1, z + dz, None, None);
                }
            }

            // Second base layer at Y=2
            for dx in -1..=1 {
                for dz in -1..=1 {
                    editor.set_block(STONE_BRICKS, x + dx, 2, z + dz, None, None);
                }
            }
            // Stone brick slabs on the 4 corners at Y=3 (on top of corner blocks)
            editor.set_block(STONE_BRICK_SLAB, x - 1, 3, z - 1, None, None);
            editor.set_block(STONE_BRICK_SLAB, x + 1, 3, z - 1, None, None);
            editor.set_block(STONE_BRICK_SLAB, x - 1, 3, z + 1, None, None);
            editor.set_block(STONE_BRICK_SLAB, x + 1, 3, z + 1, None, None);

            // Main shaft, fixed height of 4 blocks (Y=3 to Y=6)
            for y in 3..=6 {
                editor.set_block(SMOOTH_QUARTZ, x, y, z, None, None);
            }

            editor.set_block(STONE_BRICK_SLAB, x, 7, z, None, None);
        }
        "stele" => {
            // Upright stone slab
            // Base
            editor.set_block(STONE_BRICKS, x, 1, z, None, None);

            // Upright slab (using wall blocks for thin appearance)
            for y in 2..=4 {
                editor.set_block(STONE_BRICK_WALL, x, y, z, None, None);
            }
            editor.set_block(STONE_BRICK_SLAB, x, 5, z, None, None);
        }
        _ => {
            // Default: simple stone pillar monument
            editor.set_block(STONE_BRICKS, x, 1, z, None, None);
            editor.set_block(STONE_BRICKS, x, 2, z, None, None);
            editor.set_block(CHISELED_STONE_BRICKS, x, 3, z, None, None);
            editor.set_block(STONE_BRICK_SLAB, x, 4, z, None, None);
        }
    }
}

/// Generate a monument (larger than memorial)
fn generate_monument(editor: &mut WorldEditor, node: &ProcessedNode) {
    let x = node.x;
    let z = node.z;

    // Monuments are typically larger structures
    let height = node
        .tags
        .get("height")
        .and_then(|h| h.parse::<i32>().ok())
        .unwrap_or(10)
        .clamp(5, 20);

    // Large base platform
    for dx in -2..=2 {
        for dz in -2..=2 {
            editor.set_block(STONE_BRICKS, x + dx, 1, z + dz, None, None);
        }
    }
    for dx in -1..=1 {
        for dz in -1..=1 {
            editor.set_block(STONE_BRICKS, x + dx, 2, z + dz, None, None);
        }
    }

    // Main structure
    for y in 3..height {
        editor.set_block(POLISHED_ANDESITE, x, y, z, None, None);
    }

    // Decorative top
    editor.set_block(CHISELED_STONE_BRICKS, x, height, z, None, None);
}

/// Generate a wayside cross
fn generate_wayside_cross(editor: &mut WorldEditor, node: &ProcessedNode) {
    let x = node.x;
    let z = node.z;

    // Simple roadside cross
    generate_cross(editor, x, z, 4);
}

/// Helper function to generate a cross structure
fn generate_cross(editor: &mut WorldEditor, x: i32, z: i32, height: i32) {
    // Base
    editor.set_block(STONE_BRICKS, x, 1, z, None, None);

    // Vertical beam
    for y in 2..=height {
        editor.set_block(STONE_BRICK_WALL, x, y, z, None, None);
    }

    // Horizontal beam (cross arm) at approximately 2/3 height, but at least 2 and at most height-1
    let arm_y = ((height * 2 + 2) / 3).clamp(2, height - 1);
    // Only place horizontal arms if height allows for them (height >= 3)
    if height >= 3 {
        editor.set_block(STONE_BRICK_WALL, x - 1, arm_y, z, None, None);
        editor.set_block(STONE_BRICK_WALL, x + 1, arm_y, z, None, None);
    }
}

// ============================================================================
// Pyramid Generation (tomb=pyramid)
// ============================================================================

/// Generates a solid sandstone pyramid from a way outline.
///
/// The pyramid is built by flood-filling the footprint at ground level,
/// then shrinking the filled area inward by one block per layer until
/// only a single apex block (or nothing) remains.
/// Height in blocks for a `tomb=pyramid` structure.
///
/// Real pyramids are not all one shape. Giza's Great Pyramid stands 138.8 m on a
/// 230 m base — 1.21x its half-base, giving the famous ~52° faces — while a squat
/// mastaba-style tomb is far shallower. Deriving height from the footprint alone
/// forces every pyramid to the same 45° slope, which leaves the well-known ones
/// visibly too short, so the mapped `height` wins whenever it is usable.
///
/// `height` is metres above ground and scales with the world; `half_base` is
/// already in scaled block coordinates. Falls back to classic proportions
/// (height = half the shorter side) when the tag is missing or malformed.
fn pyramid_height_blocks(height_tag: Option<&String>, half_base: f64, scale: f64) -> i32 {
    height_tag
        .and_then(|h| h.trim_end_matches('m').trim().parse::<f64>().ok())
        .filter(|h| h.is_finite() && *h > 0.0)
        .map(|h| h * scale)
        .unwrap_or(half_base)
        .max(3.0) as i32
}

pub fn generate_pyramid(
    editor: &mut WorldEditor,
    element: &ProcessedWay,
    args: &Args,
    flood_fill_cache: &FloodFillCache,
) {
    if element.nodes.len() < 3 {
        return;
    }

    // Get the footprint via flood fill
    let footprint = flood_fill_cache.get_or_compute(element, args.timeout.as_ref());
    if footprint.is_empty() {
        return;
    }

    // Determine base Y from terrain or ground level
    // Use the MINIMUM ground level so the pyramid sits on the lowest point
    // and doesn't float in areas with elevation differences
    let base_y = if args.terrain() {
        footprint
            .iter()
            .map(|&(x, z)| editor.get_ground_level(x, z))
            .min()
            .unwrap_or(args.ground_level)
    } else {
        args.ground_level
    };

    // Bounding box of the footprint
    let min_x = footprint.iter().map(|&(x, _)| x).min().unwrap();
    let max_x = footprint.iter().map(|&(x, _)| x).max().unwrap();
    let min_z = footprint.iter().map(|&(_, z)| z).min().unwrap();
    let max_z = footprint.iter().map(|&(_, z)| z).max().unwrap();

    let center_x = (min_x + max_x) as f64 / 2.0;
    let center_z = (min_z + max_z) as f64 / 2.0;

    let width = (max_x - min_x + 1) as f64;
    let length = (max_z - min_z + 1) as f64;
    let half_base = width.min(length) / 2.0;

    let pyramid_height = pyramid_height_blocks(element.tags.get("height"), half_base, args.scale);

    // Build the pyramid layer by layer.
    // For each layer, only place blocks whose Chebyshev distance from the
    // footprint centre is within the shrinking radius AND that were in the
    // original footprint.
    let mut last_placed_layer: Option<i32> = None;
    for layer in 0..pyramid_height {
        // The allowed radius shrinks linearly from half_base at layer 0 to 0
        let radius = half_base * (1.0 - layer as f64 / pyramid_height as f64);
        if radius < 0.0 {
            break;
        }

        let y = base_y + 1 + layer;
        let mut placed = false;

        for &(x, z) in footprint.iter() {
            let dx = (x as f64 - center_x).abs();
            let dz = (z as f64 - center_z).abs();

            // Use Chebyshev distance (max of dx, dz) for a square-footprint pyramid
            if dx <= radius && dz <= radius {
                // Allow overwriting common terrain blocks so the pyramid is
                // solid even when it intersects higher ground.
                editor.set_block_absolute(
                    SANDSTONE,
                    x,
                    y,
                    z,
                    Some(&[
                        GRASS_BLOCK,
                        DIRT,
                        STONE,
                        SAND,
                        GRAVEL,
                        COARSE_DIRT,
                        PODZOL,
                        DIRT_PATH,
                        SANDSTONE,
                    ]),
                    None,
                );
                placed = true;
            }
        }

        if placed {
            last_placed_layer = Some(y);
        } else {
            break; // Nothing placed, we've reached the apex
        }
    }

    // Cap with smooth sandstone one block above the last placed layer
    if let Some(top_y) = last_placed_layer {
        editor.set_block_absolute(
            SMOOTH_SANDSTONE,
            center_x.round() as i32,
            top_y + 1,
            center_z.round() as i32,
            Some(&[
                GRASS_BLOCK,
                DIRT,
                STONE,
                SAND,
                GRAVEL,
                COARSE_DIRT,
                PODZOL,
                DIRT_PATH,
                SANDSTONE,
            ]),
            None,
        );
    }
}

// ============================================================================
// Amphitheatre Generation (building=amphitheatre)
// ============================================================================

/// Fraction of the ellipse radius where the arcaded outer wall begins.
const AMPHI_WALL_R: f64 = 0.84;
/// Fraction of the ellipse radius inside which the arena floor sits.
const AMPHI_ARENA_R: f64 = 0.52;
/// Target width of one arcade bay, in blocks. At real-world scale this puts
/// ~77 arches around the Colosseum's outer wall, against 80 in the original.
const AMPHI_BAY_WIDTH: f64 = 7.0;
/// Arcade levels carved into the outer wall. The Colosseum has three tiers of
/// arches under a solid attic storey, which the top quarter of the wall stands in for.
const AMPHI_ARCADE_TIERS: i32 = 3;

/// Height in blocks for an amphitheatre, from the mapped height when usable.
///
/// The Colosseum stands 48 m over a 156 m short axis — about 0.62 of its
/// semi-minor axis — which is the fallback when nothing is mapped.
fn amphitheatre_height_blocks(height_tag: Option<&String>, semi_minor: f64, scale: f64) -> i32 {
    height_tag
        .and_then(|h| h.trim_end_matches('m').trim().parse::<f64>().ok())
        .filter(|h| h.is_finite() && *h > 0.0)
        .map(|h| h * scale)
        .unwrap_or(semi_minor * 0.62)
        .max(6.0) as i32
}

/// Whether a cell on the outer wall falls inside an arch opening.
///
/// `bay_frac` is the cell's position across one arcade bay (0..1) and
/// `height_frac` its height within the tier (0..1). Arches are cut as a
/// half-ellipse: full width at the springing line, narrowing to nothing at the
/// crown, which is what gives the arcade its round-topped silhouette.
fn in_arch_opening(bay_frac: f64, height_frac: f64) -> bool {
    if !(0.0..1.0).contains(&height_frac) {
        return false;
    }
    // Distance from the bay centre, 0 at the middle of the arch, 1 at the pier.
    let from_centre = (bay_frac - 0.5).abs() * 2.0;
    // Half-width of the opening at this height; the piers keep the rest.
    let half_width = 0.62 * (1.0 - height_frac * height_frac).sqrt();
    from_centre < half_width
}

/// Generate a Roman amphitheatre (`building=amphitheatre`).
///
/// Extruding the footprint turns the Colosseum into a solid elliptical lump.
/// A real amphitheatre is concentric: an arcaded outer wall, banked seating
/// (the cavea) stepping down behind it, and a flat sand arena in the middle.
/// This rebuilds those three zones from the footprint's ellipse, so the shape
/// reads correctly both from the ground and from the air.
///
/// Zones are keyed off the normalised elliptical radius, so the result follows
/// whatever ellipse the footprint describes rather than assuming a circle —
/// amphitheatres are consistently oval, the Colosseum markedly so (189 x 156 m).
pub fn generate_amphitheatre(
    editor: &mut WorldEditor,
    element: &ProcessedWay,
    args: &Args,
    flood_fill_cache: &FloodFillCache,
) {
    if element.nodes.len() < 3 {
        return;
    }

    let footprint = flood_fill_cache.get_or_compute(element, args.timeout.as_ref());
    if footprint.is_empty() {
        return;
    }

    // Sit the whole structure on the lowest ground it covers so it never floats.
    let base_y = if args.terrain() {
        footprint
            .iter()
            .map(|&(x, z)| editor.get_ground_level(x, z))
            .min()
            .unwrap_or(args.ground_level)
    } else {
        args.ground_level
    };
    let floor_y = base_y + 1;

    let min_x = footprint.iter().map(|&(x, _)| x).min().unwrap();
    let max_x = footprint.iter().map(|&(x, _)| x).max().unwrap();
    let min_z = footprint.iter().map(|&(_, z)| z).min().unwrap();
    let max_z = footprint.iter().map(|&(_, z)| z).max().unwrap();

    let center_x = (min_x + max_x) as f64 / 2.0;
    let center_z = (min_z + max_z) as f64 / 2.0;
    let semi_x = ((max_x - min_x + 1) as f64 / 2.0).max(1.0);
    let semi_z = ((max_z - min_z + 1) as f64 / 2.0).max(1.0);

    let height = amphitheatre_height_blocks(
        element.tags.get("height"),
        semi_x.min(semi_z),
        args.scale,
    );

    // One bay per ~7 blocks of perimeter keeps the arches a sensible size at any
    // footprint. Clamped so tiny arenas still get a few, and huge ones stay sane.
    let perimeter = std::f64::consts::PI * (semi_x + semi_z);
    let bays = (perimeter / AMPHI_BAY_WIDTH).round().clamp(8.0, 120.0);
    let tier_height = (height / (AMPHI_ARCADE_TIERS + 1)).max(3);

    // The arena and the seating are driven by the ellipse rather than footprint
    // membership: a multipolygon amphitheatre carries the arena as an inner ring,
    // so those cells are absent from the footprint entirely.
    for x in min_x..=max_x {
        for z in min_z..=max_z {
            let dx = (x as f64 - center_x) / semi_x;
            let dz = (z as f64 - center_z) / semi_z;
            let radius = (dx * dx + dz * dz).sqrt();
            if radius > 1.0 {
                continue;
            }

            if radius >= AMPHI_WALL_R {
                // Outer arcade: solid travertine wall with tiers of arches cut out.
                let theta = (z as f64 - center_z).atan2(x as f64 - center_x);
                let bay_pos = (theta + std::f64::consts::PI) / (2.0 * std::f64::consts::PI) * bays;
                let bay_frac = bay_pos.fract();

                for dy in 0..height {
                    let tier = dy / tier_height;
                    let is_arcade = tier < AMPHI_ARCADE_TIERS;
                    if is_arcade {
                        let height_frac = (dy % tier_height) as f64 / tier_height as f64;
                        if in_arch_opening(bay_frac, height_frac) {
                            continue; // leave the arch open
                        }
                    }

                    // Band the storeys with a plain course so the tiers read from a distance.
                    let block = if dy > 0 && dy % tier_height == 0 {
                        SANDSTONE
                    } else {
                        SMOOTH_SANDSTONE
                    };
                    editor.set_block_absolute(block, x, floor_y + dy, z, None, None);
                }
            } else if radius >= AMPHI_ARENA_R {
                // Cavea: seating banked up from the arena rim towards the wall.
                let across = (radius - AMPHI_ARENA_R) / (AMPHI_WALL_R - AMPHI_ARENA_R);
                let seat_top = (height as f64 * 0.62 * across) as i32;
                // Quantise to two-block steps so the rows are visible as seating.
                let seat_top = (seat_top / 2) * 2;

                for dy in 0..=seat_top {
                    editor.set_block_absolute(SANDSTONE, x, floor_y + dy, z, None, None);
                }
                // Cap each row so the steps catch the light like worn stone benches.
                editor.set_block_absolute(SMOOTH_SANDSTONE, x, floor_y + seat_top, z, None, None);
            } else {
                // Arena floor: sand, as it was laid over the hypogeum.
                editor.set_block_absolute(SAND, x, floor_y, z, None, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pyramid_height_follows_the_mapped_height() {
        // Great Pyramid of Giza: 138.8 m tall on a ~230 m base. Deriving the
        // height from the footprint would give the 115-block half-base instead,
        // roughly 24 blocks short.
        let h = "138.8".to_string();
        assert_eq!(pyramid_height_blocks(Some(&h), 115.0, 1.0), 138);
    }

    #[test]
    fn pyramid_height_scales_with_the_world() {
        let h = "138.8".to_string();
        assert_eq!(pyramid_height_blocks(Some(&h), 57.5, 0.5), 69);
    }

    #[test]
    fn pyramid_height_accepts_a_metre_suffix() {
        let h = "66 m".to_string();
        assert_eq!(pyramid_height_blocks(Some(&h), 50.0, 1.0), 66);
    }

    #[test]
    fn pyramid_height_falls_back_to_classic_proportions() {
        // Untagged, malformed and nonsensical values all fall back to half-base.
        assert_eq!(pyramid_height_blocks(None, 40.0, 1.0), 40);
        let bad = "tall".to_string();
        assert_eq!(pyramid_height_blocks(Some(&bad), 40.0, 1.0), 40);
        let neg = "-12".to_string();
        assert_eq!(pyramid_height_blocks(Some(&neg), 40.0, 1.0), 40);
    }

    #[test]
    fn pyramid_height_has_a_visible_floor() {
        // A tiny or heavily downscaled tomb still gets a recognisable shape.
        let h = "2".to_string();
        assert_eq!(pyramid_height_blocks(Some(&h), 1.0, 1.0), 3);
    }

    #[test]
    fn amphitheatre_height_follows_the_mapped_height() {
        let h = "48".to_string();
        assert_eq!(amphitheatre_height_blocks(Some(&h), 78.0, 1.0), 48);
    }

    #[test]
    fn amphitheatre_height_falls_back_to_colosseum_proportions() {
        // No height tag: 0.62 of the semi-minor axis, the Colosseum's own ratio.
        assert_eq!(amphitheatre_height_blocks(None, 78.0, 1.0), 48);
        let bad = "huge".to_string();
        assert_eq!(amphitheatre_height_blocks(Some(&bad), 78.0, 1.0), 48);
    }

    #[test]
    fn amphitheatre_height_scales_and_has_a_floor() {
        let h = "48".to_string();
        assert_eq!(amphitheatre_height_blocks(Some(&h), 39.0, 0.5), 24);
        // A tiny arena still gets a wall worth walking through.
        assert_eq!(amphitheatre_height_blocks(None, 1.0, 1.0), 6);
    }

    #[test]
    fn arch_openings_are_widest_at_the_springing_and_close_at_the_crown() {
        // Middle of the bay, low down: open.
        assert!(in_arch_opening(0.5, 0.1));
        // Same height, but against the pier: solid.
        assert!(!in_arch_opening(0.02, 0.1));
        // Near the crown the opening has narrowed to a sliver: dead centre is
        // still open (that is the apex of the arch), but just off-centre is stone.
        assert!(in_arch_opening(0.5, 0.999));
        assert!(!in_arch_opening(0.6, 0.999));
        // The arch narrows monotonically as it rises.
        let low = (0..100).filter(|i| in_arch_opening(*i as f64 / 100.0, 0.1)).count();
        let high = (0..100).filter(|i| in_arch_opening(*i as f64 / 100.0, 0.9)).count();
        assert!(high < low, "arch should narrow toward the crown: {high} !< {low}");
    }

    #[test]
    fn arch_openings_reject_out_of_range_heights() {
        // Above the tier or below its base is wall, never an opening.
        assert!(!in_arch_opening(0.5, 1.0));
        assert!(!in_arch_opening(0.5, -0.1));
    }
}
