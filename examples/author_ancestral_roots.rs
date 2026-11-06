//! Native source authoring and a render-only Cycles bridge. No acceptance harness.
use ignis::{botany, engine::Engine, model::Scene, render::Renderer};
use serde::Deserialize;
use std::{
    fs,
    io::{BufReader, BufWriter},
    path::Path,
};

#[derive(Deserialize)]
struct Config {
    source: String,
    stage: String,
    stem: String,
    stem_strands: u8,
    surface_cell_m: f64,
    blade_samples: u8,
    root_curvature_per_m: f64,
    roots: botany::roots::Settings,
}

#[path = "support/botany_render_bridge.rs"]
mod bridge;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = Path::new("artifacts/ancestral-roots");
    fs::create_dir_all(out)?;
    if std::env::args().any(|a| a == "--export") {
        let scene: Scene = serde_json::from_reader(BufReader::new(fs::File::open(
            out.join("current.scene.json"),
        )?))?;
        return bridge::export(&scene, out);
    }
    let cfg: Config = serde_json::from_reader(BufReader::new(fs::File::open(
        "examples/ancestral-roots.recipe.json",
    )?))?;
    let mut recipe: botany::Recipe =
        serde_json::from_reader(BufReader::new(fs::File::open(cfg.source)?))?;
    let inherited = recipe
        .edits
        .get(&cfg.stem)
        .and_then(|e| e.wood_bundle.clone())
        .ok_or("Stem needs cable profile")?;
    recipe
        .edits
        .get_mut(&cfg.stem)
        .and_then(|e| e.wood_bundle.as_mut())
        .ok_or("Stem needs cable profile")?
        .strands = cfg.stem_strands;
    recipe = botany::roots::configure(&recipe, &cfg.stem, Some(cfg.roots))?;
    recipe.settings.blade_samples = cfg.blade_samples;
    // More basal continuations need more stem cables. Keep the existing
    // seven-cable crown and root profiles, rather than multiplying the whole
    // descendant field merely to give twelve roots distinct continuations.
    for organ in &recipe.source.organs {
        if organ
            .life
            .as_ref()
            .is_some_and(|life| life.role == botany::development::Role::Root)
        {
            let hash = organ.id.bytes().fold(recipe.source.seed, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(1099511628211)
            });
            let phase = (hash >> 11) as f64 / ((1u64 << 53) as f64) * std::f64::consts::TAU;
            let curvature = cfg.root_curvature_per_m * phase.sin();
            recipe
                .edits
                .entry(organ.id.clone())
                .or_default()
                .deformation = botany::deformation::Deformation {
                base: [0., curvature],
                tip: [0., -curvature],
                ..Default::default()
            };
        }
        if organ.parent.as_deref() == Some(&cfg.stem) {
            recipe
                .edits
                .entry(organ.id.clone())
                .or_default()
                .wood_bundle
                .get_or_insert_with(|| inherited.clone());
        }
    }
    for edit in recipe.edits.values_mut() {
        if let Some(profile) = &mut edit.wood_bundle {
            profile.surface_cell_m = cfg.surface_cell_m;
        }
    }
    recipe.validate()?;
    println!(
        "Compiling native source: {} organs",
        recipe.source.organs.len()
    );
    let compiled = botany::bake::compile(&recipe)?;
    let mut roots_reach = 0f32;
    let mut branches_reach = 0f32;
    for (point, vertex) in compiled.document.assets[0]
        .geometry
        .positions
        .iter()
        .zip(&compiled.vertices[0])
    {
        let organ = &recipe.source.organs[compiled.poses[vertex.organ].source];
        let radial = point[0].hypot(point[2]);
        if organ
            .life
            .as_ref()
            .is_some_and(|life| life.role == botany::development::Role::Root)
        {
            if point[1] >= 0. {
                roots_reach = roots_reach.max(radial);
            }
        } else {
            branches_reach = branches_reach.max(radial);
        }
    }
    fs::write(
        out.join("source-summary.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "root_axes": recipe.source.organs.iter().filter(|o|o.life.as_ref().is_some_and(|life|life.role==botany::development::Role::Root)).count(),
            "organs": recipe.source.organs.len(), "visible_root_vertex_reach_m": roots_reach,
            "branch_vertex_reach_m": branches_reach,
            "mesh_vertices": compiled.document.assets.iter().map(|a|a.geometry.positions.len()).sum::<usize>(),
            "mesh_triangles": compiled.document.assets.iter().map(|a|a.geometry.triangles.len()).sum::<usize>()
        }))?,
    )?;
    let mut scene: Scene = serde_json::from_reader(BufReader::new(fs::File::open(cfg.stage)?))?;
    scene.version = scene.version.max(124);
    scene.meshes.assets.extend(compiled.document.assets);
    scene.meshes.instances.extend(compiled.document.instances);
    scene.botany = vec![recipe.clone()];
    scene.camera.position = [48., 34., 82.];
    scene.camera.target = [0., 9., 0.];
    scene.camera.fov_degrees = 48.;
    scene.validate()?;
    serde_json::to_writer(
        BufWriter::new(fs::File::create(out.join("current.scene.json"))?),
        &scene,
    )?;
    fs::write(
        out.join("current.ignis-botany"),
        serde_json::to_vec(&recipe)?,
    )?;
    println!("Saved source and scene");
    let gpu = wgpu::Instance::default();
    let mut renderer = pollster::block_on(Renderer::new(&gpu, None))?;
    let mut frame = Engine::new(scene.clone())?.render_frame();
    frame.suppress_diagnostic_grid = true;
    fs::write(
        out.join("native.png"),
        renderer.capture(&frame, 2048, 1365)?,
    )?;
    drop(frame);
    drop(renderer);
    println!("Native capture complete");
    bridge::export(&scene, out)
}
