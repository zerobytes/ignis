//! Author a structural network with native geometry, diagnostic views and an
//! optional offline render bridge. No expected-result/acceptance harness.
use ignis::{botany, engine::Engine, model::Scene, render::Renderer};
use serde::Deserialize;
use std::{
    fs,
    io::{BufReader, BufWriter, Write},
    path::Path,
};
#[path = "support/botany_render_bridge.rs"]
mod bridge;
#[derive(Deserialize)]
struct Config {
    source: String,
    stage: String,
    network: botany::cable_network::Network,
}
fn write(
    path: impl AsRef<Path>,
    value: &impl serde::Serialize,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut writer = BufWriter::new(fs::File::create(path)?);
    serde_json::to_writer(&mut writer, value)?;
    writer.flush()?;
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let structure = args.iter().any(|s| s == "--structure");
    let graph_only = args.iter().any(|s| s == "--graph");
    let default_out = if structure {
        "artifacts/cable-network/structure"
    } else {
        "artifacts/cable-network"
    };
    let out = args
        .windows(2)
        .find(|a| a[0] == "--directory")
        .map_or(Path::new(default_out), |a| Path::new(&a[1]));
    fs::create_dir_all(out)?;
    if args.iter().any(|s| s == "--export") {
        let scene: Scene = serde_json::from_reader(BufReader::new(fs::File::open(
            out.join("current.scene.json"),
        )?))?;
        return bridge::export(&scene, out);
    }
    let cfg: Config = serde_json::from_reader(BufReader::new(fs::File::open(
        "examples/cable-network.recipe.json",
    )?))?;
    let mut recipe: botany::Recipe =
        serde_json::from_reader(BufReader::new(fs::File::open(cfg.source)?))?;
    recipe.version = recipe.version.max(21);
    recipe.settings.cable_network = Some(cfg.network.clone());
    if structure {
        let stem = recipe
            .source
            .organs
            .iter()
            .find(|o| o.id == cfg.network.stem)
            .ok_or("Missing stem")?;
        let radius = match stem.shape {
            botany::Shape::Axis { radius, .. } => radius,
            _ => return Err("Stem must be woody".into()),
        };
        let mut keep: std::collections::BTreeSet<String> = recipe
            .source
            .organs
            .iter()
            .filter(|o| match o.shape {
                botany::Shape::Axis { radius: r, .. } => {
                    r >= radius * cfg.network.min_crown_radius
                        || o.life
                            .as_ref()
                            .is_some_and(|l| l.role == botany::development::Role::Root)
                }
                _ => false,
            })
            .map(|o| o.id.clone())
            .collect();
        for o in recipe.source.organs.iter().rev() {
            if keep.contains(&o.id)
                && let Some(parent) = &o.parent
            {
                keep.insert(parent.clone());
            }
        }
        let source = std::sync::Arc::make_mut(&mut recipe.source);
        source.organs.retain(|o| keep.contains(&o.id));
        recipe.edits.retain(|id, _| keep.contains(id));
        recipe.pruned.retain(|id| keep.contains(id));
        recipe.settings.surface = None;
        recipe.settings.bark_color = [0.60, 0.58, 0.53];
    }
    recipe.validate()?;
    println!(
        "Preparing structural graph · {} source organs",
        recipe.source.organs.len()
    );
    let report = botany::cable_network::inspect(&recipe, true)?;
    write(out.join("network.json"), &report)?;
    println!("{}", report["summary"]);
    println!(
        "Positive-space samples {}",
        report["sampled_positive_space"]
    );
    if graph_only {
        return Ok(());
    }
    println!("Extracting native skin");
    let compiled = botany::bake::compile(&recipe)?;
    let mut scene: Scene = serde_json::from_reader(BufReader::new(fs::File::open(cfg.stage)?))?;
    scene.version = ignis::model::SCENE_VERSION;
    scene.meshes.assets.extend(compiled.document.assets);
    scene.meshes.instances.extend(compiled.document.instances);
    scene.botany = vec![recipe.clone()];
    scene.camera.position = [38., 31., 100.];
    scene.camera.target = [0., 13., 0.];
    scene.camera.fov_degrees = 48.;
    scene.validate()?;
    write(out.join("current.ignis-botany"), &recipe)?;
    write(out.join("current.scene.json"), &scene)?;
    let counts = serde_json::json!({"organs":recipe.source.organs.len(),"vertices":scene.meshes.assets.iter().filter(|a|a.id.starts_with(&recipe.prefix)).map(|a|a.geometry.positions.len()).sum::<usize>(),"triangles":scene.meshes.assets.iter().filter(|a|a.id.starts_with(&recipe.prefix)).map(|a|a.geometry.triangles.len()).sum::<usize>()});
    write(out.join("source-summary.json"), &counts)?;
    println!("Native scene saved: {counts}");
    let gpu = wgpu::Instance::default();
    let mut renderer = pollster::block_on(Renderer::new(&gpu, None))?;
    for (name, eye, target, fov) in [
        ("whole", [38., 31., 100.], [0., 13., 0.], 48.),
        ("front", [0., 11., 29.], [0., 10., 0.], 48.),
        ("side", [29., 11., 0.], [0., 10., 0.], 48.),
        ("roots", [24., 13., 30.], [0., 3., 0.], 60.),
        ("back", [0., 11., -29.], [0., 10., 0.], 48.),
    ] {
        let mut view = scene.clone();
        view.camera.position = eye;
        view.camera.target = target;
        view.camera.fov_degrees = fov;
        if name != "whole" {
            view.meshes
                .assets
                .iter_mut()
                .filter(|a| a.id == recipe.parts()[0])
                .for_each(|a| a.material = Default::default());
            for i in &mut view.meshes.instances {
                if i.asset == recipe.parts()[1] {
                    i.position[1] -= 10000.;
                } else if i.asset == recipe.parts()[0] {
                    i.color = [0.60, 0.58, 0.53];
                }
            }
        }
        let mut frame = Engine::new(view)?.render_frame();
        frame.suppress_diagnostic_grid = true;
        fs::write(
            out.join(format!("{name}.png")),
            renderer.capture(&frame, 1800, 1200)?,
        )?;
        println!("Rendered {name}");
    }
    drop(renderer);
    if !structure {
        bridge::export(&scene, out)?;
    }
    Ok(())
}
