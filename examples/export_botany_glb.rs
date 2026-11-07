//! Full static botanical geometry and Unreal appearance bridge for local inspection.
#[path = "support/unreal_tree.rs"]
mod unreal_tree;
use ignis::model::Scene;
use std::{fs, io::BufReader, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        return Err("Usage: export_botany_glb SCENE.json PREFIX OUTPUT_DIRECTORY".into());
    }
    let scene: Scene = serde_json::from_reader(BufReader::new(fs::File::open(&args[0])?))?;
    scene.validate()?;
    unreal_tree::export(&scene, &args[1], Path::new(&args[2]))
}
