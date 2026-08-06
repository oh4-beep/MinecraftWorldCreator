use crate::coordinate_system::geographic::LLBBox;
use crate::osm_parser::OsmData;
use crate::progress::{emit_gui_error, emit_gui_progress_update, is_running_with_gui};
#[cfg(feature = "gui")]
use crate::telemetry::{send_log, LogLevel};
use colored::Colorize;
use rayon::prelude::*;
use rand::prelude::SliceRandom;
use rand::Rng;
use reqwest::blocking::Client;
use reqwest::blocking::ClientBuilder;
use serde::Deserialize;
use serde_json::Value;
use std::fs::File;
use std::io::{self, BufReader, Cursor, Write};
use std::process::Command;
use std::time::Duration;

/// Extract the host portion of a URL for telemetry
fn url_host(url: &str) -> String {
    let after_scheme = url.split("://").nth(1).unwrap_or(url);
    after_scheme
        .split(['/', '?'])
        .next()
        .unwrap_or(after_scheme)
        .to_string()
}

/// Function to download data using reqwest
fn download_with_reqwest(
    url: &str,
    query: &str,
    timeout_secs: u64,
) -> Result<String, Box<dyn std::error::Error>> {
    let client: Client = ClientBuilder::new()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(concat!(
            "Arnis/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/louis-e/arnis)"
        ))
        .build()?;

    let response: Result<reqwest::blocking::Response, reqwest::Error> =
        client.get(url).query(&[("data", query)]).send();

    match response {
        Ok(resp) => {
            emit_gui_progress_update(3.0, "");
            if resp.status().is_success() {
                let text = resp.text()?;
                if text.is_empty() {
                    return Err("Received invalid data from server".into());
                }
                Ok(text)
            } else {
                let status = resp.status();
                let user_msg = match status.as_u16() {
                    429 => "Rate limited. Try again later.".to_string(),
                    403 => "Server overloaded. Try again.".to_string(),
                    500 | 502 | 503 | 504 => "Server unavailable. Try again.".to_string(),
                    _ => format!("Response code: {}", status.as_u16()),
                };
                eprintln!("{}", format!("Error! {user_msg}").red().bold());
                Err(user_msg.into())
            }
        }
        Err(e) => {
            if e.is_timeout() {
                let msg = "Request timed out. Try again!";
                eprintln!("{}", format!("Error! {msg}").red().bold());
                Err(msg.into())
            } else if e.is_connect() {
                let msg = "No internet connection.";
                eprintln!("{}", format!("Error! {msg}").red().bold());
                Err(msg.into())
            } else {
                let short: String = e.to_string().chars().take(52).collect();
                eprintln!("{}", format!("Error! {short}").red().bold());
                Err(short.into())
            }
        }
    }
}

/// Function to download data using `curl`
fn download_with_curl(url: &str, query: &str) -> io::Result<String> {
    let output: std::process::Output = Command::new("curl")
        .arg("-s") // Add silent mode to suppress output
        .arg(format!("{url}?data={query}"))
        .output()?;

    if !output.status.success() {
        Err(io::Error::other("Curl command failed"))
    } else {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }
}

/// Function to download data using `wget`
fn download_with_wget(url: &str, query: &str) -> io::Result<String> {
    let output: std::process::Output = Command::new("wget")
        .arg("-qO-") // Use `-qO-` to output the result directly to stdout
        .arg(format!("{url}?data={query}"))
        .output()?;

    if !output.status.success() {
        Err(io::Error::other("Wget command failed"))
    } else {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }
}

pub fn fetch_data_from_file(file: &str) -> Result<OsmData, Box<dyn std::error::Error>> {
    println!("{} Loading data from file...", "[1/7]".bold());
    emit_gui_progress_update(1.0, "Loading data from file...");

    let file: File = File::open(file)?;
    let reader: BufReader<File> = BufReader::new(file);
    let mut deserializer = serde_json::Deserializer::from_reader(reader);
    let data: OsmData = OsmData::deserialize(&mut deserializer)?;
    Ok(data)
}

/// Main function to fetch data
/// Largest span, in degrees, sent to Overpass in a single query.
///
/// The query selects every way in the box, not only tagged ones, and Overpass
/// builds the whole result in memory. Past roughly this span the server aborts
/// with an out-of-memory remark and the run fails outright — which is what a
/// city-region selection used to hit. Anything larger is fetched as a grid.
/// 0.1 deg is about 11 km of latitude, comfortably inside what the public
/// instances serve.
const MAX_QUERY_SPAN_DEG: f64 = 0.1;

/// Concurrent Overpass queries when an area is split into a grid.
///
/// Deliberately small. The public instances allow only a couple of slots per
/// client, and a wider pool just converts the old out-of-memory failure into
/// rate-limit rejections.
const OVERPASS_TILE_CONCURRENCY: usize = 3;

/// Splits a bbox into a grid of query-sized tiles, or returns it unchanged when
/// it already fits. Tiles are equal-sized so no single query is near the limit.
fn split_bbox_for_overpass(bbox: &LLBBox) -> Vec<LLBBox> {
    let lat_span = bbox.max().lat() - bbox.min().lat();
    let lng_span = bbox.max().lng() - bbox.min().lng();

    // Nudge before rounding up: a span that is an exact multiple of the limit
    // lands a hair above it in binary floating point, which would otherwise add
    // a whole extra row or column of queries (0.2 deg asking for 3 rows, not 2).
    const EPS: f64 = 1e-9;
    let rows = (lat_span / MAX_QUERY_SPAN_DEG - EPS).ceil().max(1.0) as usize;
    let cols = (lng_span / MAX_QUERY_SPAN_DEG - EPS).ceil().max(1.0) as usize;
    if rows <= 1 && cols <= 1 {
        return vec![*bbox];
    }

    let lat_step = lat_span / rows as f64;
    let lng_step = lng_span / cols as f64;
    let mut tiles = Vec::with_capacity(rows * cols);
    for row in 0..rows {
        for col in 0..cols {
            let min_lat = bbox.min().lat() + lat_step * row as f64;
            let min_lng = bbox.min().lng() + lng_step * col as f64;
            // Pin the far edges to the original bounds so rounding can't leave a seam.
            let max_lat = if row + 1 == rows {
                bbox.max().lat()
            } else {
                min_lat + lat_step
            };
            let max_lng = if col + 1 == cols {
                bbox.max().lng()
            } else {
                min_lng + lng_step
            };
            if let Ok(tile) = LLBBox::new(min_lat, min_lng, max_lat, max_lng) {
                tiles.push(tile);
            }
        }
    }

    if tiles.is_empty() {
        vec![*bbox]
    } else {
        tiles
    }
}

/// Fetch OSM data for an area, splitting oversized areas across several queries.
pub fn fetch_data_from_overpass(
    bbox: LLBBox,
    debug: bool,
    download_method: &str,
    save_file: Option<&str>,
) -> Result<OsmData, Box<dyn std::error::Error>> {
    let tiles = split_bbox_for_overpass(&bbox);
    if tiles.len() == 1 {
        return fetch_bbox_from_overpass(bbox, debug, download_method, save_file);
    }

    println!("{} Fetching data...", "[1/7]".bold());
    println!(
        "  Area is larger than one Overpass query allows; splitting into {} queries...",
        tiles.len()
    );
    emit_gui_progress_update(1.0, "Downloading data...");

    if save_file.is_some() {
        eprintln!(
            "Warning: --save-json-file captures a single query; skipping it for this tiled fetch."
        );
    }

    // A few at a time, not the whole grid: Overpass instances allow very few
    // concurrent slots per client, and each query already picks from a rotating
    // set of servers, so a narrow pool spreads the load without trading the
    // out-of-memory failure for rate-limit rejections.
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(OVERPASS_TILE_CONCURRENCY.min(tiles.len()))
        .build()
        .map_err(|e| format!("Failed to create Overpass fetch pool: {e}"))?;

    let done = std::sync::atomic::AtomicUsize::new(0);
    let total = tiles.len();
    let results: Vec<Result<OsmData, String>> = pool.install(|| {
        tiles
            .par_iter()
            .map(|tile| {
                let outcome = fetch_bbox_from_overpass(*tile, debug, download_method, None)
                    .map_err(|e| e.to_string());
                let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                println!("  Query {n}/{total} done");
                emit_gui_progress_update(
                    1.0 + 7.0 * (n as f64 / total as f64),
                    "Downloading data...",
                );
                outcome
            })
            .collect()
    });

    let mut parts: Vec<OsmData> = Vec::with_capacity(tiles.len());
    let mut failures: Vec<String> = Vec::new();
    for result in results {
        match result {
            Ok(data) => parts.push(data),
            Err(e) => failures.push(e),
        }
    }

    if parts.is_empty() {
        let detail = failures.first().cloned().unwrap_or_default();
        return Err(format!("All {} area queries failed: {detail}", tiles.len()).into());
    }
    if !failures.is_empty() {
        // Partial data leaves visible gaps, so say so rather than failing silently.
        eprintln!(
            "{}",
            format!(
                "Warning: {} of {} area queries failed; parts of the map will be missing.",
                failures.len(),
                tiles.len()
            )
            .yellow()
            .bold()
        );
    }

    Ok(OsmData::merged(parts))
}

fn fetch_bbox_from_overpass(
    bbox: LLBBox,
    debug: bool,
    download_method: &str,
    save_file: Option<&str>,
) -> Result<OsmData, Box<dyn std::error::Error>> {
    println!("{} Fetching data...", "[1/7]".bold());
    emit_gui_progress_update(1.0, "Downloading data...");

    // List of Overpass API servers
    let arnis_api_server = "https://api.arnismc.com/overpass/api/interpreter";
    let api_servers: Vec<&str> = vec![
        "https://overpass-api.de/api/interpreter",
        "https://lz4.overpass-api.de/api/interpreter",
        "https://z.overpass-api.de/api/interpreter",
    ];
    let fallback_api_servers: Vec<&str> = vec![
        "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
        "https://overpass.private.coffee/api/interpreter",
    ];

    // Generate Overpass API query for bounding box.
    // Ocean/coastal elements are excluded because ESA WorldCover satellite data
    // handles ocean detection more reliably at 10m resolution (LC_WATER class).
    // Inland water (lakes, rivers, ponds) is still fetched from OSM.
    let query: String = format!(
        r#"[out:json][timeout:360][bbox:{},{},{},{}];
    (
        nwr["building"];
        nwr["building:part"];
        relation["type"="building"];
        nwr["highway"];
        nwr["landuse"]["landuse"!="salt_pond"];
        nwr["natural"]["natural"!="coastline"]["natural"!="bay"]["natural"!="strait"];
        nwr["leisure"];
        nwr["water"]["water"!="bay"]["water"!="ocean"]["water"!="sea"]["tidal"!="yes"];
        nwr["waterway"]["waterway"!="tidal_channel"];
        nwr["amenity"];
        nwr["tourism"];
        nwr["bridge"];
        nwr["railway"];
        nwr["roller_coaster"];
        nwr["barrier"];
        nwr["entrance"];
        nwr["door"];
        nwr["power"];
        nwr["historic"];
        nwr["emergency"];
        nwr["advertising"];
        nwr["man_made"];
        nwr["aeroway"];
        nwr["3dmr"];
        way["place"]["place"!~"^(ocean|sea|bay|strait|sound|fjord)$"];
        way;
    )->.relsinbbox;
    (
        way(r.relsinbbox);
    )->.waysinbbox;
    (
        node(w.waysinbbox);
        node(w.relsinbbox);
    )->.nodesinbbox;
    .relsinbbox out body;
    .waysinbbox out body;
    .nodesinbbox out skel qt;"#,
        bbox.min().lat(),
        bbox.min().lng(),
        bbox.max().lat(),
        bbox.max().lng(),
    );

    {
        // Fetch data from Overpass API.
        // Strategy:
        // 1) 50% chance: probe one random official server first.
        // 2) If the probe does not succeed, run the normal path: arnis API once,
        //    then shuffled official, then shuffled fallback servers.
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum ServerKind {
            Primary,
            Fallback,
        }

        let mut rng = rand::rng();
        let mut request_plan: Vec<(&str, ServerKind)> = Vec::new();
        let mut probed_server: Option<&str> = None;

        if rng.random_bool(0.5) {
            let probe_idx = rng.random_range(0..api_servers.len());
            let probe_server = api_servers[probe_idx];
            request_plan.push((probe_server, ServerKind::Primary));
            probed_server = Some(probe_server);
        }

        request_plan.push((arnis_api_server, ServerKind::Primary));

        let mut shuffled_primary_servers = api_servers.clone();
        shuffled_primary_servers.shuffle(&mut rng);
        if let Some(probed_server) = probed_server {
            shuffled_primary_servers.retain(|&url| url != probed_server);
        }
        request_plan.extend(
            shuffled_primary_servers
                .into_iter()
                .map(|url| (url, ServerKind::Primary)),
        );

        let mut shuffled_fallback_servers = fallback_api_servers.clone();
        shuffled_fallback_servers.shuffle(&mut rng);
        request_plan.extend(
            shuffled_fallback_servers
                .into_iter()
                .map(|url| (url, ServerKind::Fallback)),
        );

        let first_fallback_index = request_plan
            .iter()
            .position(|(_, kind)| *kind == ServerKind::Fallback)
            .unwrap_or(request_plan.len());

        let total = request_plan.len();
        let mut last_error: Option<Box<dyn std::error::Error>> = None;
        let mut attempted_hosts: Vec<String> = Vec::new();
        let response: String = 'server_loop: {
            for (i, (url, kind)) in request_plan.iter().enumerate() {
                let timeout_secs = if url.contains("private.coffee") {
                    120
                } else {
                    360
                };
                println!("Downloading from {url} with method {download_method}...");
                let result = match download_method {
                    "requests" => download_with_reqwest(url, &query, timeout_secs),
                    "curl" => download_with_curl(url, &query).map_err(|e| e.into()),
                    "wget" => download_with_wget(url, &query).map_err(|e| e.into()),
                    _ => download_with_reqwest(url, &query, timeout_secs), // Default to requests
                };

                match result {
                    Ok(response) => break 'server_loop response,
                    Err(error) => {
                        if download_method != "requests" {
                            eprintln!("Request failed: {error}");
                        }
                        attempted_hosts.push(url_host(url));
                        last_error = Some(error);

                        if i + 1 < total {
                            let delay_secs = if *kind == ServerKind::Fallback { 5 } else { 3 };
                            println!("Retrying in {delay_secs}s (attempt {}/{total})...", i + 1);
                            std::thread::sleep(Duration::from_secs(delay_secs));
                            if i + 1 == first_fallback_index {
                                println!("Primary servers exhausted, trying fallback servers...");
                            }
                        }
                    }
                }
            }
            // All servers exhausted
            #[cfg(feature = "gui")]
            {
                let err_summary = last_error
                    .as_ref()
                    .map(|e| e.to_string().chars().take(120).collect::<String>())
                    .unwrap_or_else(|| "unknown".to_string());
                send_log(
                    LogLevel::Error,
                    &format!(
                        "Overpass fetch failed on all {} providers ({}); last error: {}",
                        attempted_hosts.len(),
                        attempted_hosts.join(", "),
                        err_summary,
                    ),
                );
            }
            return Err(last_error.unwrap_or_else(|| "All servers failed".into()));
        };

        if let Some(save_file) = save_file {
            let mut file: File = File::create(save_file)?;
            file.write_all(response.as_bytes())?;
            println!("API response saved to: {save_file}");
        }

        let mut deserializer =
            serde_json::Deserializer::from_reader(Cursor::new(response.as_bytes()));
        let data: OsmData = OsmData::deserialize(&mut deserializer)?;

        if data.is_empty() {
            // Distinguish a real server error (memory/runtime) from a benign
            // "this bbox has no mapped objects" response. The former still
            // aborts; the latter is allowed because Arnis can generate
            // nature/terrain on its own from elevation + land-cover data,
            // and unmapped natural areas are common on OSM.
            if let Some(remark) = data.remark.as_deref() {
                if remark.contains("runtime error") && remark.contains("out of memory") {
                    eprintln!("{}", "Error! The query ran out of memory on the Overpass API server. Try using a smaller area.".red().bold());
                    emit_gui_error("Try using a smaller area.");

                    if debug {
                        println!("Additional debug information: {data:?}");
                    }

                    if !is_running_with_gui() {
                        std::process::exit(1);
                    } else {
                        return Err("Data fetch failed".into());
                    }
                } else {
                    // Non-fatal upstream remark (e.g. timeout that still returned an empty body).
                    eprintln!(
                        "{}",
                        format!("Warning: API returned: {remark}. Continuing without OSM data.")
                            .yellow()
                            .bold()
                    );
                }
            } else {
                eprintln!(
                    "{}",
                    "Warning: OSM API returned no data for this area. Continuing with terrain/nature only."
                        .yellow()
                        .bold()
                );
            }

            if debug {
                println!("Additional debug information: {data:?}");
            }
        }

        emit_gui_progress_update(5.0, "");

        Ok(data)
    }
}

/// Fetches a short area name using Nominatim for the given lat/lon
pub fn fetch_area_name(lat: f64, lon: f64) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!(
            "Arnis/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/louis-e/arnis)"
        ))
        .build()?;

    let url = format!("https://nominatim.openstreetmap.org/reverse?format=jsonv2&lat={lat}&lon={lon}&addressdetails=1");

    let resp = client.get(&url).send()?;

    if !resp.status().is_success() {
        return Ok(None);
    }

    let json: Value = resp.json()?;

    if let Some(address) = json.get("address") {
        let fields = ["city", "town", "village", "county", "borough", "suburb"];
        for field in fields.iter() {
            if let Some(name) = address.get(*field).and_then(|v| v.as_str()) {
                let mut name_str = name.to_string();

                // Remove "City of " prefix
                if name_str.to_lowercase().starts_with("city of ") {
                    name_str = name_str[name_str.find(" of ").unwrap() + 4..].to_string();
                }

                return Ok(Some(name_str));
            }
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bbox(min_lat: f64, min_lng: f64, max_lat: f64, max_lng: f64) -> LLBBox {
        LLBBox::new(min_lat, min_lng, max_lat, max_lng).unwrap()
    }

    #[test]
    fn a_city_sized_area_stays_a_single_query() {
        // Roughly the Eiffel Tower and the Champ de Mars.
        let tiles = split_bbox_for_overpass(&bbox(48.851, 2.288, 48.862, 2.303));
        assert_eq!(tiles.len(), 1);
    }

    #[test]
    fn an_exact_multiple_of_the_limit_does_not_over_split() {
        // 0.2 deg is exactly two spans; in binary floating point the division
        // lands just above 2.0, which used to round up to a third row.
        let tiles = split_bbox_for_overpass(&bbox(48.8, 2.25, 49.0, 2.45));
        assert_eq!(tiles.len(), 4, "expected 2x2, got {}", tiles.len());
    }

    #[test]
    fn a_large_area_splits_and_covers_the_whole_bbox() {
        let area = bbox(48.7, 2.1, 49.0, 2.6);
        let tiles = split_bbox_for_overpass(&area);
        assert_eq!(tiles.len(), 3 * 5);

        // The union of the tiles must reach every edge of the original area,
        // or the seams would silently drop map data.
        let min_lat = tiles.iter().map(|t| t.min().lat()).fold(f64::MAX, f64::min);
        let max_lat = tiles.iter().map(|t| t.max().lat()).fold(f64::MIN, f64::max);
        let min_lng = tiles.iter().map(|t| t.min().lng()).fold(f64::MAX, f64::min);
        let max_lng = tiles.iter().map(|t| t.max().lng()).fold(f64::MIN, f64::max);
        assert!((min_lat - area.min().lat()).abs() < 1e-9);
        assert!((max_lat - area.max().lat()).abs() < 1e-9);
        assert!((min_lng - area.min().lng()).abs() < 1e-9);
        assert!((max_lng - area.max().lng()).abs() < 1e-9);

        // No tile may exceed the query limit in either direction.
        for t in &tiles {
            assert!(t.max().lat() - t.min().lat() <= MAX_QUERY_SPAN_DEG + 1e-9);
            assert!(t.max().lng() - t.min().lng() <= MAX_QUERY_SPAN_DEG + 1e-9);
        }
    }

    #[test]
    fn tiles_tile_without_gaps_along_a_row() {
        let tiles = split_bbox_for_overpass(&bbox(48.7, 2.1, 49.0, 2.6));
        // Within the first row, each tile's east edge is the next one's west edge.
        let mut row: Vec<&LLBBox> = tiles
            .iter()
            .filter(|t| (t.min().lat() - 48.7).abs() < 1e-9)
            .collect();
        row.sort_by(|a, b| a.min().lng().partial_cmp(&b.min().lng()).unwrap());
        for pair in row.windows(2) {
            assert!((pair[0].max().lng() - pair[1].min().lng()).abs() < 1e-9);
        }
    }
}
