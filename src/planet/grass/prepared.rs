//! Offline grass representations. Canonical source and resident terrain remain separate.
use super::*;
use std::{
    fs,
    io::{Cursor, Read},
    path::{Component, Path},
};

const MAGIC: &[u8; 8] = b"IGGRSS1\0";
const MAX_BYTES: u64 = 96 * 1024 * 1024;

pub struct Publication {
    pub config: Config,
    pub sources: Vec<Source>,
    pub prepared: Option<Vec<u8>>,
}

fn read_bytes(root: &Path, relative: &str, limit: u64) -> Result<Vec<u8>> {
    let path = Path::new(relative);
    if relative.is_empty()
        || relative.len() > 512
        || !path.components().all(|p| matches!(p, Component::Normal(_)))
    {
        return Err(invalid("Grass resources require relative project paths"));
    }
    let path = root
        .join(path)
        .canonicalize()
        .map_err(|e| invalid(e.to_string()))?;
    if !path.starts_with(root) {
        return Err(invalid("Grass resource escapes project"));
    }
    let file = fs::File::open(path).map_err(|e| invalid(e.to_string()))?;
    let meta = file.metadata().map_err(|e| invalid(e.to_string()))?;
    if !meta.is_file() || meta.len() > limit {
        return Err(invalid("Grass resource exceeds input budget"));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| invalid(e.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(invalid("Grass resource grew beyond input budget"));
    }
    Ok(bytes)
}

/// Load the same source manifest for the native editor and the shipped game.
pub fn load_project(root: &Path, config: &str, manifest: &str) -> Result<Option<Publication>> {
    #[derive(Deserialize)]
    struct Entry {
        role: Role,
        path: String,
    }
    #[derive(Deserialize)]
    struct Manifest {
        version: u16,
        enabled: bool,
        components: Vec<Entry>,
        prepared_templates: Option<String>,
    }
    let root = root.canonicalize().map_err(|e| invalid(e.to_string()))?;
    let manifest: Manifest = serde_json::from_slice(&read_bytes(&root, manifest, 65536)?)
        .map_err(|e| invalid(e.to_string()))?;
    if manifest.version != 1 {
        return Err(invalid("Unsupported grass source manifest"));
    }
    if !manifest.enabled {
        return Ok(None);
    }
    if manifest.components.is_empty() || manifest.components.len() > 16 {
        return Err(invalid("Invalid grass component count"));
    }
    let config = serde_json::from_slice(&read_bytes(&root, config, 65536)?)
        .map_err(|e| invalid(e.to_string()))?;
    let sources = manifest
        .components
        .into_iter()
        .map(|entry| {
            Ok(Source {
                role: entry.role,
                recipe: Box::new(
                    serde_json::from_slice(&read_bytes(
                        &root,
                        &entry.path,
                        crate::botany::MAX_SOURCE_BYTES as u64,
                    )?)
                    .map_err(|e| invalid(e.to_string()))?,
                ),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let prepared = if let Some(path) = manifest.prepared_templates {
        if path.is_empty()
            || path.len() > 512
            || !Path::new(&path)
                .components()
                .all(|p| matches!(p, Component::Normal(_)))
        {
            return Err(invalid("Prepared grass requires a relative project path"));
        }
        // A missing generated cache is a cold build, not loss of the authored plant.
        // read_bytes performs containment checks before any existing file is read.
        if root
            .join(&path)
            .try_exists()
            .map_err(|e| invalid(e.to_string()))?
        {
            Some(read_bytes(&root, &path, MAX_BYTES)?)
        } else {
            None
        }
    } else {
        None
    };
    Ok(Some(Publication {
        config,
        sources,
        prepared,
    }))
}

fn key(config: Config, source: [u8; 32]) -> Result<[u8; 32]> {
    // Tufts only shade the field; templates stay valid across their edits.
    let config = Config {
        clumps: None,
        blade_light: None,
        geometry_fade_meters: None,
        shadow_meters: None,
        gust_waves: None,
        ..config
    };
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    digest.update(env!("IGNIS_BUILD_ID").as_bytes());
    digest.update(&source);
    digest.update(&serde_json::to_vec(&config).map_err(|e| invalid(e.to_string()))?);
    for (name, enabled) in [
        (
            "IGNIS_HORIZON_GRASS_RETRIANGULATE",
            config.rendering.retriangulate,
        ),
        (
            "IGNIS_HORIZON_GRASS_COARSE",
            config.rendering.sampled_support,
        ),
        (
            "IGNIS_HORIZON_GRASS_GENERATED",
            config.rendering.generated_levels,
        ),
    ] {
        digest.update(&[u8::from(
            enabled || std::env::var(name).is_ok_and(|v| v == "1"),
        )]);
    }
    digest.update(
        std::env::var("IGNIS_HORIZON_GRASS_DENSITY")
            .unwrap_or_default()
            .as_bytes(),
    );
    Ok(digest.finish().as_ref().try_into().unwrap())
}

pub fn prepare(config: Config, sources: &[Source]) -> Result<Vec<u8>> {
    config.validate()?;
    let templates = Templates::compile(sources, config)?;
    let identity = key(config, templates.source_hash)?;
    let pack = Pack {
        origin: [0.; 2],
        spacing: 1.,
        tiles: [1, 1],
        heights: vec![0.; 256],
        levels: templates.levels,
        color: config.color,
        continuous: Some(Continuous {
            plant_mask: None,
            thresholds: config.rendering.thresholds(),
            blend: 0.25,
            blade_width: config.blade_width_meters,
            blade_height: config.stalk_height_meters[1],
            vertices: templates.metadata,
        }),
    };
    let mut payload = Vec::new();
    pack.write(&mut payload)
        .map_err(|e| invalid(e.to_string()))?;
    if payload.len() as u64 + 72 > MAX_BYTES {
        return Err(invalid("Prepared grass exceeds96MiB"));
    }
    let mut bytes = Vec::with_capacity(payload.len() + 72);
    bytes.extend(MAGIC);
    bytes.extend(identity);
    bytes.extend(ring::digest::digest(&ring::digest::SHA256, &payload).as_ref());
    bytes.extend(payload);
    Ok(bytes)
}

pub(super) fn load(bytes: &[u8], config: Config, sources: &[Source]) -> Result<Option<Templates>> {
    if bytes.len() < 112 || bytes.len() as u64 > MAX_BYTES || &bytes[..8] != MAGIC {
        return Err(invalid("Invalid prepared grass header/size"));
    }
    let source_hash = Templates::source_hash(sources)?;
    if bytes[8..40] != key(config, source_hash)? {
        return Ok(None);
    }
    let payload = &bytes[72..];
    if &bytes[40..72] != ring::digest::digest(&ring::digest::SHA256, payload).as_ref()
        || payload[32..40] != [1, 0, 0, 0, 1, 0, 0, 0]
    {
        return Err(invalid(
            "Prepared grass checksum or template domain mismatch",
        ));
    }
    let mut input = Cursor::new(payload);
    let pack = Pack::read(&mut input).map_err(|e| invalid(e.to_string()))?;
    if input.position() != payload.len() as u64 {
        return Err(invalid("Prepared grass has trailing data"));
    }
    let metadata = pack
        .continuous
        .ok_or_else(|| invalid("Prepared grass requires botanical bindings"))?
        .vertices;
    Ok(Some(Templates {
        levels: pack.levels,
        metadata,
        source_hash,
    }))
}
