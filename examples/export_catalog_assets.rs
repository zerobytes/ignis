//! Export lossless, independently loadable native catalog parts from a saved scene.
//! Uses the saved mesh/material data, never a regenerated or reduced botanical recipe.
use ignis::{meshes, model::Scene};
use std::{fs, io::BufReader, path::PathBuf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("Usage: export_catalog_assets SCENE.json DIRECTORY".into());
    }
    let scene: Scene = serde_json::from_reader(BufReader::new(fs::File::open(&args[0])?))?;
    scene.validate()?;
    let dir = PathBuf::from(&args[1]);
    fs::create_dir_all(&dir)?;
    let environment = meshes::preview::inspection_environment();
    for (i, bytes) in environment.specular.iter().enumerate() {
        fs::write(dir.join(format!("environment-specular-{i}.bin")), bytes)?;
    }
    fs::write(dir.join("environment-diffuse.bin"), environment.diffuse)?;
    fs::write(dir.join("environment-lut.bin"), environment.lut)?;
    let mut parts = vec![];
    for (n, instance) in scene.meshes.instances.iter().enumerate() {
        let packet = meshes::preview::prepare_exact(&scene.meshes, &instance.id)?;
        fs::write(dir.join(format!("part-{n}.igmp")), packet.encode())?;
        parts.push(packet.metadata);
        println!("Exported {}", instance.id);
    }
    fs::write(dir.join("parts.json"), serde_json::to_vec_pretty(&parts)?)?;
    // Pin the complete shader to the same native build that packs the materials.
    fs::write(dir.join("ignis.wgsl"), ignis::materials::preview::SHADER)?;
    Ok(())
}
