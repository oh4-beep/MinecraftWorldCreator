use crate::coordinate_system::geographic::LLBBox;
use crate::retrieve_data;
use fastnbt::Value;
use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::{fs, io::Write};

/// Returns the Desktop directory for Bedrock .mcworld file output.
/// Falls back to home directory, then current directory.
pub fn get_bedrock_output_directory() -> PathBuf {
    dirs::desktop_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Returns Luanti's worlds directory for the current OS.
/// Windows: %APPDATA%\Minetest\worlds
/// macOS:   ~/Library/Application Support/minetest/worlds
/// Linux:   ~/.minetest/worlds
/// Falls back to Desktop/Arnis Luanti Worlds if no path can be resolved.
pub fn get_luanti_worlds_directory() -> PathBuf {
    let base = if cfg!(target_os = "windows") {
        dirs::data_dir().map(|p| p.join("Minetest"))
    } else if cfg!(target_os = "macos") {
        dirs::data_dir().map(|p| p.join("minetest"))
    } else {
        dirs::home_dir().map(|p| p.join(".minetest"))
    };

    base.map(|p| p.join("worlds")).unwrap_or_else(|| {
        dirs::desktop_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Arnis Luanti Worlds")
    })
}

/// Gets the area name for a given bounding box using the center point.
pub fn get_area_name_for_bedrock(bbox: &LLBBox) -> String {
    let center_lat = (bbox.min().lat() + bbox.max().lat()) / 2.0;
    let center_lon = (bbox.min().lng() + bbox.max().lng()) / 2.0;

    match retrieve_data::fetch_area_name(center_lat, center_lon) {
        Ok(Some(name)) => name,
        _ => "Unknown Location".to_string(),
    }
}

/// Sanitizes an area name for safe use in filesystem paths.
/// Replaces characters that are invalid on Windows/macOS/Linux, trims whitespace,
/// and limits length to prevent excessively long filenames.
pub fn sanitize_for_filename(name: &str) -> String {
    let invalid_chars = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut sanitized: String = name
        .chars()
        .map(|c| {
            if c.is_control() || invalid_chars.contains(&c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    sanitized = sanitized.trim().to_string();

    // Limit length to avoid excessively long filenames
    const MAX_LEN: usize = 64;
    if sanitized.len() > MAX_LEN {
        // Find a valid UTF-8 char boundary at or before MAX_LEN bytes
        let cutoff = sanitized
            .char_indices()
            .take_while(|(idx, _)| *idx < MAX_LEN)
            .last()
            .map(|(idx, ch)| idx + ch.len_utf8())
            .unwrap_or(0);
        sanitized.truncate(cutoff);
        sanitized = sanitized.trim_end().to_string();
    }

    if sanitized.is_empty() {
        "Unknown Location".to_string()
    } else {
        sanitized
    }
}

/// Builds the Bedrock output path and level name for a given bounding box.
/// Combines area name lookup, sanitization, and path construction.
pub fn build_bedrock_output(bbox: &LLBBox, output_dir: PathBuf) -> (PathBuf, String) {
    let area_name = get_area_name_for_bedrock(bbox);
    let safe_name = sanitize_for_filename(&area_name);
    let filename = format!("Arnis {safe_name}.mcworld");
    let lvl_name = format!("Arnis World: {safe_name}");
    (output_dir.join(&filename), lvl_name)
}

/// Creates a new Java Edition world in the given base directory.
///
/// Generates a unique "Arnis World N" name, creates the directory structure
/// (with a `region/` subdirectory), writes the region template, level.dat
/// (with updated name, timestamp, and spawn position), and icon.png.
///
/// Returns the full path to the newly created world directory.
pub fn create_new_world(base_path: &Path) -> Result<String, String> {
    // Generate a unique world name with proper counter
    // Check for both "Arnis World X" and "Arnis World X: Location" patterns
    let mut counter: i32 = 1;
    let unique_name: String = loop {
        let candidate_name: String = format!("Arnis World {counter}");
        let candidate_path: PathBuf = base_path.join(&candidate_name);

        // Check for exact match (no location suffix)
        let exact_match_exists = candidate_path.exists();

        // Check for worlds with location suffix (Arnis World X: Location)
        let location_pattern = format!("Arnis World {counter}: ");
        let location_match_exists = fs::read_dir(base_path)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .any(|name| name.starts_with(&location_pattern))
            })
            .unwrap_or(false);

        if !exact_match_exists && !location_match_exists {
            break candidate_name;
        }
        counter += 1;
    };

    let new_world_path: PathBuf = base_path.join(&unique_name);

    // Create the new world directory structure
    fs::create_dir_all(new_world_path.join("region"))
        .map_err(|e| format!("Failed to create world directory: {e}"))?;

    // Copy the region template file
    const REGION_TEMPLATE: &[u8] = include_bytes!("../assets/minecraft/region.template");
    let region_path = new_world_path.join("region").join("r.0.0.mca");
    fs::write(&region_path, REGION_TEMPLATE)
        .map_err(|e| format!("Failed to create region file: {e}"))?;

    // Add the level.dat file
    const LEVEL_TEMPLATE: &[u8] = include_bytes!("../assets/minecraft/level.dat");

    // Decompress the gzipped level.template
    let mut decoder = GzDecoder::new(LEVEL_TEMPLATE);
    let mut decompressed_data = Vec::new();
    decoder
        .read_to_end(&mut decompressed_data)
        .map_err(|e| format!("Failed to decompress level.template: {e}"))?;

    // Parse the decompressed NBT data
    let mut level_data: Value = fastnbt::from_bytes(&decompressed_data)
        .map_err(|e| format!("Failed to parse level.dat template: {e}"))?;

    // Modify the LevelName, LastPlayed and player position fields
    if let Value::Compound(ref mut root) = level_data {
        if let Some(Value::Compound(ref mut data)) = root.get_mut("Data") {
            // Update LevelName
            data.insert("LevelName".to_string(), Value::String(unique_name.clone()));

            // Update LastPlayed to the current Unix time in milliseconds
            let current_time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| format!("Failed to get current time: {e}"))?;
            let current_time_millis = current_time.as_millis() as i64;
            data.insert("LastPlayed".to_string(), Value::Long(current_time_millis));

            // Update player position and rotation
            if let Some(Value::Compound(ref mut player)) = data.get_mut("Player") {
                if let Some(Value::List(ref mut pos)) = player.get_mut("Pos") {
                    if pos.len() < 3 {
                        return Err(
                            "Invalid level.dat template: Player Pos list has fewer than 3 elements"
                                .to_string(),
                        );
                    }
                    if let Value::Double(ref mut x) = pos[0] {
                        *x = -5.0;
                    }
                    if let Value::Double(ref mut y) = pos[1] {
                        *y = -61.0;
                    }
                    if let Value::Double(ref mut z) = pos[2] {
                        *z = -5.0;
                    }
                }

                if let Some(Value::List(ref mut rot)) = player.get_mut("Rotation") {
                    if rot.is_empty() {
                        return Err(
                            "Invalid level.dat template: Player Rotation list is empty".to_string()
                        );
                    }
                    if let Value::Float(ref mut x) = rot[0] {
                        *x = -45.0;
                    }
                }
            }
        }
    }

    // Serialize the updated NBT data back to bytes
    let serialized_level_data: Vec<u8> = fastnbt::to_bytes(&level_data)
        .map_err(|e| format!("Failed to serialize updated level.dat: {e}"))?;

    // Compress the serialized data back to gzip
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(&serialized_level_data)
        .map_err(|e| format!("Failed to compress updated level.dat: {e}"))?;
    let compressed_level_data = encoder
        .finish()
        .map_err(|e| format!("Failed to finalize compression for level.dat: {e}"))?;

    // Write the level.dat file
    fs::write(new_world_path.join("level.dat"), compressed_level_data)
        .map_err(|e| format!("Failed to create level.dat file: {e}"))?;

    // Add the icon.png file
    const ICON_TEMPLATE: &[u8] = include_bytes!("../assets/minecraft/icon.png");
    fs::write(new_world_path.join("icon.png"), ICON_TEMPLATE)
        .map_err(|e| format!("Failed to create icon.png file: {e}"))?;

    Ok(new_world_path.display().to_string())
}

/// Name of the bundled Java datapack that extends the Overworld build height.
pub const TALL_DATAPACK_NAME: &str = "arnis_tall";

/// Install the bundled tall-world datapack into a Java world and register it
/// in `level.dat`'s `Data.DataPacks.Enabled` so it auto-activates on first
/// load. The base `data/` tree uses the legacy flat dimension_type schema
/// (formats 61-88, i.e. 1.21.4-1.21.10); overlays carry the attributes schema
/// for 1.21.11-era (formats 90-100) and 26.1.x (format 101.x), since the
/// schema is mutually incompatible across those eras.
pub fn install_tall_datapack(world_path: &Path) -> Result<(), String> {
    const PACK_MCMETA: &[u8] = include_bytes!("../assets/minecraft/datapack_tall/pack.mcmeta");
    const OVERWORLD_JSON: &[u8] = include_bytes!(
        "../assets/minecraft/datapack_tall/data/minecraft/dimension_type/overworld.json"
    );
    const OVERLAY_ATTRIBUTES_JSON: &[u8] = include_bytes!(
        "../assets/minecraft/datapack_tall/overlay_attributes/data/minecraft/dimension_type/overworld.json"
    );
    const OVERLAY_2601_JSON: &[u8] = include_bytes!(
        "../assets/minecraft/datapack_tall/overlay_2601/data/minecraft/dimension_type/overworld.json"
    );

    let dp_root = world_path.join("datapacks").join(TALL_DATAPACK_NAME);

    // (overlay directory, embedded bytes); empty directory = base data/ tree.
    let dim_files: [(&str, &[u8]); 3] = [
        ("", OVERWORLD_JSON),
        ("overlay_attributes", OVERLAY_ATTRIBUTES_JSON),
        ("overlay_2601", OVERLAY_2601_JSON),
    ];
    for (overlay, bytes) in dim_files {
        let mut dim_dir = dp_root.clone();
        if !overlay.is_empty() {
            dim_dir.push(overlay);
        }
        let dim_dir = dim_dir
            .join("data")
            .join("minecraft")
            .join("dimension_type");
        fs::create_dir_all(&dim_dir)
            .map_err(|e| format!("Failed to create datapack directories: {e}"))?;
        fs::write(dim_dir.join("overworld.json"), bytes)
            .map_err(|e| format!("Failed to write overworld.json: {e}"))?;
    }

    fs::write(dp_root.join("pack.mcmeta"), PACK_MCMETA)
        .map_err(|e| format!("Failed to write pack.mcmeta: {e}"))?;

    register_tall_datapack_in_level_dat(world_path)?;

    Ok(())
}

/// Appends the pack entry if missing. Expected to run on a fresh level.dat
/// template whose Enabled list starts with `["vanilla"]`, so the appended
/// entry naturally lands after vanilla and our dimension_type override wins.
fn register_tall_datapack_in_level_dat(world_path: &Path) -> Result<(), String> {
    let level_path = world_path.join("level.dat");
    if !level_path.exists() {
        return Err(format!("level.dat not found at {level_path:?}"));
    }

    let raw = fs::read(&level_path).map_err(|e| format!("Failed to read level.dat: {e}"))?;
    let mut decoder = GzDecoder::new(raw.as_slice());
    let mut decompressed = Vec::new();
    decoder
        .read_to_end(&mut decompressed)
        .map_err(|e| format!("Failed to decompress level.dat: {e}"))?;

    let mut root: Value = fastnbt::from_bytes(&decompressed)
        .map_err(|e| format!("Failed to parse level.dat NBT: {e}"))?;

    let entry = format!("file/{TALL_DATAPACK_NAME}");

    {
        let data = match root {
            Value::Compound(ref mut r) => match r.get_mut("Data") {
                Some(Value::Compound(ref mut d)) => d,
                _ => return Err("level.dat missing Data compound".to_string()),
            },
            _ => return Err("level.dat root is not a compound".to_string()),
        };

        let data_packs = data
            .entry("DataPacks".to_string())
            .or_insert_with(|| Value::Compound(Default::default()));
        let Value::Compound(ref mut dp) = data_packs else {
            return Err("level.dat Data.DataPacks is not a compound".to_string());
        };

        let enabled = dp
            .entry("Enabled".to_string())
            .or_insert_with(|| Value::List(Vec::new()));
        let Value::List(ref mut list) = enabled else {
            return Err("level.dat Data.DataPacks.Enabled is not a list".to_string());
        };

        let already_enabled = list
            .iter()
            .any(|v| matches!(v, Value::String(s) if s == &entry));
        if !already_enabled {
            list.push(Value::String(entry));
        }
    }

    let serialized =
        fastnbt::to_bytes(&root).map_err(|e| format!("Failed to serialize level.dat: {e}"))?;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(&serialized)
        .map_err(|e| format!("Failed to compress level.dat: {e}"))?;
    let compressed = encoder
        .finish()
        .map_err(|e| format!("Failed to finalize level.dat compression: {e}"))?;
    fs::write(&level_path, compressed).map_err(|e| format!("Failed to write level.dat: {e}"))?;

    Ok(())
}

// Writes GameType, DayTime and the player's game mode into an existing level.dat.
pub fn apply_java_world_settings(
    world_path: &Path,
    game_mode: crate::args::GameMode,
    world_time: i64,
) -> Result<(), String> {
    let level_path = world_path.join("level.dat");
    if !level_path.exists() {
        return Err(format!("level.dat not found at {level_path:?}"));
    }

    let raw = fs::read(&level_path).map_err(|e| format!("Failed to read level.dat: {e}"))?;
    let mut decoder = GzDecoder::new(raw.as_slice());
    let mut decompressed = Vec::new();
    decoder
        .read_to_end(&mut decompressed)
        .map_err(|e| format!("Failed to decompress level.dat: {e}"))?;

    let mut root: Value = fastnbt::from_bytes(&decompressed)
        .map_err(|e| format!("Failed to parse level.dat NBT: {e}"))?;

    {
        let data = match root {
            Value::Compound(ref mut r) => match r.get_mut("Data") {
                Some(Value::Compound(ref mut d)) => d,
                _ => return Err("level.dat missing Data compound".to_string()),
            },
            _ => return Err("level.dat root is not a compound".to_string()),
        };

        let game_type = game_mode.java_game_type();
        data.insert("GameType".to_string(), Value::Int(game_type));
        data.insert("DayTime".to_string(), Value::Long(world_time));
        if let Some(Value::Compound(ref mut player)) = data.get_mut("Player") {
            player.insert("playerGameType".to_string(), Value::Int(game_type));
        }
    }

    let serialized =
        fastnbt::to_bytes(&root).map_err(|e| format!("Failed to serialize level.dat: {e}"))?;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(&serialized)
        .map_err(|e| format!("Failed to compress level.dat: {e}"))?;
    let compressed = encoder
        .finish()
        .map_err(|e| format!("Failed to finalize level.dat compression: {e}"))?;
    fs::write(&level_path, compressed).map_err(|e| format!("Failed to write level.dat: {e}"))?;

    Ok(())
}

/// How far inside the world border the spawn point is kept, in blocks.
/// Spawning flush against the border pushes the player straight into the
/// warning overlay and, with any spawn scatter, occasionally past it.
const SPAWN_BORDER_MARGIN: f64 = 8.0;

/// Makes the generated region the entire playable world.
///
/// Arnis writes the chunks covering the selected area; Minecraft generates
/// everything else on demand. Two `level.dat` edits turn that into a
/// self-contained island:
///
/// 1. **Void generator.** The Overworld generator is swapped from the bundled
///    superflat preset (2 layers of dirt + grass, extending forever) to a flat
///    generator that lays down a single layer of air on the void biome. Chunks
///    Arnis already wrote are untouched — they keep their terrain, biomes and
///    blocks — but every chunk beyond them now generates as empty space instead
///    of an endless plain.
/// 2. **World border.** The vanilla border is clamped to the generated region,
///    so the player is fenced in well before reaching that void.
///
/// Minecraft's border is always square, so for a non-square region it is
/// *inscribed* — sized to the shorter side. Sizing it to the longer side would
/// leave void inside the border, which is an unfenced drop to the death plane.
///
/// The world spawn is clamped into the border as part of the same pass: the
/// default spawn sits at a corner of the region, which lands on or outside an
/// inscribed border.
///
/// Returns the border edge length in blocks.
pub fn confine_world_to_generated_region(
    world_path: &Path,
    min_x: i32,
    max_x: i32,
    min_z: i32,
    max_z: i32,
) -> Result<f64, String> {
    let level_path = world_path.join("level.dat");
    if !level_path.exists() {
        return Err(format!("level.dat not found at {level_path:?}"));
    }

    let raw = fs::read(&level_path).map_err(|e| format!("Failed to read level.dat: {e}"))?;
    let mut decoder = GzDecoder::new(raw.as_slice());
    let mut decompressed = Vec::new();
    decoder
        .read_to_end(&mut decompressed)
        .map_err(|e| format!("Failed to decompress level.dat: {e}"))?;

    let mut root: Value = fastnbt::from_bytes(&decompressed)
        .map_err(|e| format!("Failed to parse level.dat NBT: {e}"))?;

    // Block column [min..=max] covers the continuous span [min, max + 1).
    let center_x = (min_x as f64 + max_x as f64 + 1.0) / 2.0;
    let center_z = (min_z as f64 + max_z as f64 + 1.0) / 2.0;
    let width = (max_x - min_x + 1) as f64;
    let depth = (max_z - min_z + 1) as f64;
    let size = width.min(depth).max(1.0);

    {
        let data = match root {
            Value::Compound(ref mut r) => match r.get_mut("Data") {
                Some(Value::Compound(ref mut d)) => d,
                _ => return Err("level.dat missing Data compound".to_string()),
            },
            _ => return Err("level.dat root is not a compound".to_string()),
        };

        data.insert("BorderCenterX".to_string(), Value::Double(center_x));
        data.insert("BorderCenterZ".to_string(), Value::Double(center_z));
        data.insert("BorderSize".to_string(), Value::Double(size));
        // The lerp target has to track the size, or the border animates itself
        // back out to the template's 59,999,968-block default on world load.
        data.insert("BorderSizeLerpTarget".to_string(), Value::Double(size));
        data.insert("BorderSizeLerpTime".to_string(), Value::Long(0));

        set_overworld_generator_to_void(data)?;
        clamp_spawn_to_border(data, center_x, center_z, size);
    }

    let serialized =
        fastnbt::to_bytes(&root).map_err(|e| format!("Failed to serialize level.dat: {e}"))?;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(&serialized)
        .map_err(|e| format!("Failed to compress level.dat: {e}"))?;
    let compressed = encoder
        .finish()
        .map_err(|e| format!("Failed to finalize level.dat compression: {e}"))?;
    fs::write(&level_path, compressed).map_err(|e| format!("Failed to write level.dat: {e}"))?;

    Ok(size)
}

/// Replaces the Overworld generator with one that produces nothing, matching
/// vanilla's "The Void" superflat preset.
fn set_overworld_generator_to_void(data: &mut HashMap<String, Value>) -> Result<(), String> {
    let dimensions = match data.get_mut("WorldGenSettings") {
        Some(Value::Compound(ref mut wgs)) => match wgs.get_mut("dimensions") {
            Some(Value::Compound(ref mut dims)) => dims,
            _ => return Err("level.dat WorldGenSettings has no dimensions compound".to_string()),
        },
        _ => return Err("level.dat has no WorldGenSettings compound".to_string()),
    };

    let overworld = match dimensions.get_mut("minecraft:overworld") {
        Some(Value::Compound(ref mut ow)) => ow,
        _ => return Err("level.dat has no minecraft:overworld dimension".to_string()),
    };

    // One layer of air: the generator still runs, and lays down nothing.
    let mut layer: HashMap<String, Value> = HashMap::new();
    layer.insert(
        "block".to_string(),
        Value::String("minecraft:air".to_string()),
    );
    layer.insert("height".to_string(), Value::Int(1));

    let mut settings: HashMap<String, Value> = HashMap::new();
    settings.insert(
        "biome".to_string(),
        Value::String("minecraft:the_void".to_string()),
    );
    settings.insert(
        "layers".to_string(),
        Value::List(vec![Value::Compound(layer)]),
    );
    // No strongholds, villages, lakes or decoration outside the generated area.
    settings.insert("structure_overrides".to_string(), Value::List(Vec::new()));
    settings.insert("features".to_string(), Value::Byte(0));
    settings.insert("lakes".to_string(), Value::Byte(0));

    let mut generator: HashMap<String, Value> = HashMap::new();
    generator.insert(
        "type".to_string(),
        Value::String("minecraft:flat".to_string()),
    );
    generator.insert("settings".to_string(), Value::Compound(settings));

    overworld.insert("generator".to_string(), Value::Compound(generator));
    Ok(())
}

/// Pulls the world spawn (and the player, if the template carries one) inside
/// the border. Y is left alone — terrain height is applied in a later pass.
fn clamp_spawn_to_border(
    data: &mut HashMap<String, Value>,
    center_x: f64,
    center_z: f64,
    size: f64,
) {
    // Keep a margin, but never invert the range on a tiny generation.
    let reach = (size / 2.0 - SPAWN_BORDER_MARGIN).max(0.0);
    let clamp = |v: f64, center: f64| v.clamp(center - reach, center + reach);

    let spawn_x = match data.get("SpawnX") {
        Some(Value::Int(v)) => clamp(*v as f64, center_x),
        _ => center_x,
    };
    let spawn_z = match data.get("SpawnZ") {
        Some(Value::Int(v)) => clamp(*v as f64, center_z),
        _ => center_z,
    };

    data.insert("SpawnX".to_string(), Value::Int(spawn_x.floor() as i32));
    data.insert("SpawnZ".to_string(), Value::Int(spawn_z.floor() as i32));

    if let Some(Value::Compound(ref mut player)) = data.get_mut("Player") {
        if let Some(Value::List(ref mut pos)) = player.get_mut("Pos") {
            if pos.len() >= 3 {
                if let Some(Value::Double(ref mut px)) = pos.get_mut(0) {
                    *px = spawn_x;
                }
                if let Some(Value::Double(ref mut pz)) = pos.get_mut(2) {
                    *pz = spawn_z;
                }
            }
        }
    }
}

/// Sets the player spawn point in an existing Java Edition level.dat file.
///
/// Updates both the world spawn point (SpawnX/SpawnY/SpawnZ) and the player
/// position if a Player compound exists. Callers derive `spawn_y` from the
/// generated terrain so the player spawns above ground even in extended-height
/// worlds where terrain may reach Y≈2000.
pub fn set_spawn_in_level_dat(
    world_path: &Path,
    spawn_x: i32,
    spawn_y: i32,
    spawn_z: i32,
) -> Result<(), String> {
    let level_path = world_path.join("level.dat");
    if !level_path.exists() {
        return Err(format!("level.dat not found at {level_path:?}"));
    }

    // Read and decompress
    let level_data = fs::read(&level_path).map_err(|e| format!("Failed to read level.dat: {e}"))?;

    let mut decoder = GzDecoder::new(level_data.as_slice());
    let mut decompressed_data = Vec::new();
    decoder
        .read_to_end(&mut decompressed_data)
        .map_err(|e| format!("Failed to decompress level.dat: {e}"))?;

    let mut nbt_data: Value = fastnbt::from_bytes(&decompressed_data)
        .map_err(|e| format!("Failed to parse level.dat NBT data: {e}"))?;

    // Update spawn point
    let data = match nbt_data {
        Value::Compound(ref mut root) => match root.get_mut("Data") {
            Some(Value::Compound(ref mut data)) => data,
            _ => {
                return Err(
                    "Invalid level.dat structure: missing or non-compound \"Data\" section"
                        .to_string(),
                );
            }
        },
        _ => {
            return Err(
                "Invalid level.dat structure: root NBT value is not a compound".to_string(),
            );
        }
    };

    data.insert("SpawnX".to_string(), Value::Int(spawn_x));
    data.insert("SpawnY".to_string(), Value::Int(spawn_y));
    data.insert("SpawnZ".to_string(), Value::Int(spawn_z));

    // Update player position if Player compound exists
    if let Some(Value::Compound(ref mut player)) = data.get_mut("Player") {
        if let Some(Value::List(ref mut pos)) = player.get_mut("Pos") {
            if pos.len() >= 3 {
                if let Some(Value::Double(ref mut pos_x)) = pos.get_mut(0) {
                    *pos_x = spawn_x as f64;
                }
                if let Some(Value::Double(ref mut pos_y)) = pos.get_mut(1) {
                    *pos_y = spawn_y as f64;
                }
                if let Some(Value::Double(ref mut pos_z)) = pos.get_mut(2) {
                    *pos_z = spawn_z as f64;
                }
            }
        }
    }

    // Serialize, compress, and write back
    let serialized_data = fastnbt::to_bytes(&nbt_data)
        .map_err(|e| format!("Failed to serialize updated level.dat: {e}"))?;

    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(&serialized_data)
        .map_err(|e| format!("Failed to compress updated level.dat: {e}"))?;
    let compressed_data = encoder
        .finish()
        .map_err(|e| format!("Failed to finalize compression for level.dat: {e}"))?;

    fs::write(&level_path, compressed_data)
        .map_err(|e| format!("Failed to write updated level.dat: {e}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_java_world_settings_writes_gametype_and_daytime() {
        let tmp = tempfile::tempdir().unwrap();
        let world = PathBuf::from(create_new_world(tmp.path()).unwrap());
        apply_java_world_settings(&world, crate::args::GameMode::Survival, 13000).unwrap();

        let raw = fs::read(world.join("level.dat")).unwrap();
        let mut decompressed = Vec::new();
        GzDecoder::new(raw.as_slice())
            .read_to_end(&mut decompressed)
            .unwrap();
        let root: Value = fastnbt::from_bytes(&decompressed).unwrap();
        let Value::Compound(root) = root else {
            panic!("root not a compound");
        };
        let Some(Value::Compound(data)) = root.get("Data") else {
            panic!("missing Data");
        };
        assert_eq!(data.get("GameType"), Some(&Value::Int(0)));
        assert_eq!(data.get("DayTime"), Some(&Value::Long(13000)));
        if let Some(Value::Compound(player)) = data.get("Player") {
            assert_eq!(player.get("playerGameType"), Some(&Value::Int(0)));
        }
    }

    /// Reads back the `Data` compound of a world's level.dat.
    fn read_level_data(world: &Path) -> HashMap<String, Value> {
        let raw = fs::read(world.join("level.dat")).unwrap();
        let mut decompressed = Vec::new();
        GzDecoder::new(raw.as_slice())
            .read_to_end(&mut decompressed)
            .unwrap();
        let root: Value = fastnbt::from_bytes(&decompressed).unwrap();
        let Value::Compound(root) = root else {
            panic!("root not a compound");
        };
        let Some(Value::Compound(data)) = root.get("Data") else {
            panic!("missing Data");
        };
        data.clone()
    }

    #[test]
    fn confine_world_sets_border_around_the_generated_region() {
        let tmp = tempfile::tempdir().unwrap();
        let world = PathBuf::from(create_new_world(tmp.path()).unwrap());

        // 400 x 600 region: the border inscribes to the shorter side.
        let size = confine_world_to_generated_region(&world, 0, 399, 0, 599).unwrap();
        assert_eq!(size, 400.0);

        let data = read_level_data(&world);
        assert_eq!(data.get("BorderSize"), Some(&Value::Double(400.0)));
        // Without a matching lerp target the border animates back to the default.
        assert_eq!(data.get("BorderSizeLerpTarget"), Some(&Value::Double(400.0)));
        assert_eq!(data.get("BorderCenterX"), Some(&Value::Double(200.0)));
        assert_eq!(data.get("BorderCenterZ"), Some(&Value::Double(300.0)));
    }

    #[test]
    fn confine_world_replaces_the_superflat_generator_with_void() {
        let tmp = tempfile::tempdir().unwrap();
        let world = PathBuf::from(create_new_world(tmp.path()).unwrap());

        // The bundled template ships the dirt + grass superflat preset.
        let before = read_level_data(&world);
        let Some(Value::Compound(wgs)) = before.get("WorldGenSettings") else {
            panic!("missing WorldGenSettings");
        };
        let Some(Value::Compound(dims)) = wgs.get("dimensions") else {
            panic!("missing dimensions");
        };
        let Some(Value::Compound(ow)) = dims.get("minecraft:overworld") else {
            panic!("missing overworld");
        };
        let Some(Value::Compound(gen)) = ow.get("generator") else {
            panic!("missing generator");
        };
        let Some(Value::Compound(settings)) = gen.get("settings") else {
            panic!("missing generator settings");
        };
        let Some(Value::List(layers)) = settings.get("layers") else {
            panic!("missing layers");
        };
        assert_eq!(layers.len(), 2, "template should start as a 2-layer flat world");

        confine_world_to_generated_region(&world, 0, 255, 0, 255).unwrap();

        let after = read_level_data(&world);
        let Some(Value::Compound(wgs)) = after.get("WorldGenSettings") else {
            panic!("missing WorldGenSettings");
        };
        let Some(Value::Compound(dims)) = wgs.get("dimensions") else {
            panic!("missing dimensions");
        };
        let Some(Value::Compound(ow)) = dims.get("minecraft:overworld") else {
            panic!("missing overworld");
        };
        let Some(Value::Compound(gen)) = ow.get("generator") else {
            panic!("missing generator");
        };
        // Still a flat generator, but one that lays down nothing.
        assert_eq!(
            gen.get("type"),
            Some(&Value::String("minecraft:flat".to_string()))
        );
        let Some(Value::Compound(settings)) = gen.get("settings") else {
            panic!("missing generator settings");
        };
        assert_eq!(
            settings.get("biome"),
            Some(&Value::String("minecraft:the_void".to_string()))
        );
        assert_eq!(settings.get("features"), Some(&Value::Byte(0)));
        assert_eq!(settings.get("lakes"), Some(&Value::Byte(0)));
        assert_eq!(settings.get("structure_overrides"), Some(&Value::List(vec![])));
        let Some(Value::List(layers)) = settings.get("layers") else {
            panic!("missing layers");
        };
        assert_eq!(layers.len(), 1);
        let Value::Compound(layer) = &layers[0] else {
            panic!("layer not a compound");
        };
        assert_eq!(
            layer.get("block"),
            Some(&Value::String("minecraft:air".to_string()))
        );

        // The Nether and End are left on their vanilla generators.
        let Some(Value::Compound(nether)) = dims.get("minecraft:the_nether") else {
            panic!("missing nether");
        };
        let Some(Value::Compound(nether_gen)) = nether.get("generator") else {
            panic!("missing nether generator");
        };
        assert_eq!(
            nether_gen.get("type"),
            Some(&Value::String("minecraft:noise".to_string()))
        );
    }

    #[test]
    fn confine_world_pulls_the_corner_spawn_inside_the_border() {
        let tmp = tempfile::tempdir().unwrap();
        let world = PathBuf::from(create_new_world(tmp.path()).unwrap());

        // Arnis spawns the player one block in from the region's corner, which
        // sits on the border once the world is fenced in.
        set_spawn_in_level_dat(&world, 1, 100, 1).unwrap();
        confine_world_to_generated_region(&world, 0, 999, 0, 999).unwrap();

        let data = read_level_data(&world);
        let Some(Value::Int(spawn_x)) = data.get("SpawnX") else {
            panic!("missing SpawnX");
        };
        let Some(Value::Int(spawn_z)) = data.get("SpawnZ") else {
            panic!("missing SpawnZ");
        };
        // Border spans [0, 1000); the spawn is pulled to the margin.
        assert_eq!(*spawn_x, SPAWN_BORDER_MARGIN as i32);
        assert_eq!(*spawn_z, SPAWN_BORDER_MARGIN as i32);
        // Y is owned by the later terrain-height pass.
        assert_eq!(data.get("SpawnY"), Some(&Value::Int(100)));
    }

    #[test]
    fn confine_world_leaves_an_already_central_spawn_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let world = PathBuf::from(create_new_world(tmp.path()).unwrap());

        set_spawn_in_level_dat(&world, 500, 80, 500).unwrap();
        confine_world_to_generated_region(&world, 0, 999, 0, 999).unwrap();

        let data = read_level_data(&world);
        assert_eq!(data.get("SpawnX"), Some(&Value::Int(500)));
        assert_eq!(data.get("SpawnZ"), Some(&Value::Int(500)));
    }
}
