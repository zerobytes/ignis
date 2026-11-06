//! Offline dictionary/LOD compiler. Input is the experimental census seed.
use anyhow::{Context, Result, ensure};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    ensure!(
        args.len() == 4,
        "usage: compile_microgeometry scene.json asset seed.bin output.hzm"
    );
    let scene: serde_json::Value =
        serde_json::from_reader(std::io::BufReader::new(std::fs::File::open(&args[0])?))?;
    let source = scene["meshes"]["assets"]
        .as_array()
        .context("Missing assets")?
        .iter()
        .find(|a| a["id"] == args[1])
        .context("Asset missing")?;
    let geometry: ignis::meshes::Geometry = serde_json::from_value(source["geometry"].clone())?;
    let pack = ignis::microgeometry::Pack::compile(&std::fs::read(&args[2])?, &geometry)?;
    let bytes = pack.encode();
    std::fs::write(&args[3], &bytes)?;
    println!(
        "{}",
        serde_json::json!({"bytes":bytes.len(),"models":pack.templates.len(),"occurrences":pack.occurrences.len(),"source_triangles":pack.source_triangles,"levels":pack.templates.iter().map(|t|t.levels.iter().map(|l|serde_json::json!({"triangles":l.indices.len()/3,"surface_error_bound":l.error})).collect::<Vec<_>>()).collect::<Vec<_>>()})
    );
    Ok(())
}
