//! Native source authoring and a render-only Cycles bridge. No acceptance harness.
use glam::Vec3;
use ignis::{botany, engine::Engine, model::Scene, render::Renderer};
use serde::Deserialize;
use std::{
    fs,
    io::{BufReader, BufWriter, Write},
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
fn floats(w: &mut impl Write, values: impl IntoIterator<Item = f32>) -> std::io::Result<()> {
    for v in values {
        w.write_all(&v.to_le_bytes())?;
    }
    Ok(())
}
fn export(scene: &Scene, out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let recipe = &scene.botany[0];
    let mut records = vec![];
    for (part, id) in recipe.parts().iter().enumerate() {
        let asset = scene
            .meshes
            .assets
            .iter()
            .find(|a| &a.id == id)
            .ok_or("Missing tree asset")?;
        let g = &asset.geometry;
        let stem = if part == 0 { "wood" } else { "leaves" };
        let mut p = BufWriter::new(fs::File::create(out.join(format!("{stem}.positions")))?);
        for point in &g.positions {
            floats(&mut p, point.iter().copied())?;
        }
        p.flush()?;
        let mut t = BufWriter::new(fs::File::create(out.join(format!("{stem}.triangles")))?);
        for tri in &g.triangles {
            for i in tri {
                t.write_all(&i.to_le_bytes())?;
            }
        }
        t.flush()?;
        records.push(serde_json::json!({"part":stem,"vertices":g.positions.len(),"triangles":g.triangles.len()}));
        if part != 0 {
            continue;
        }
        let material = asset.material.procedural.as_ref().ok_or("Missing bark")?;
        let domain = material
            .recipe
            .anatomy
            .as_ref()
            .ok_or("Missing anatomical charts")?;
        let fixed = material.fixed.as_ref().ok_or("Missing fixed field")?;
        let mut tex = BufWriter::new(fs::File::create(out.join("bark.rgba32f"))?);
        for s in fixed
            .samples
            .iter()
            .take(usize::from(fixed.resolution).pow(2))
        {
            floats(
                &mut tex,
                [
                    s.color_roughness[0],
                    s.color_roughness[1],
                    s.color_roughness[2],
                    s.response[1],
                ],
            )?;
        }
        tex.flush()?;
        let mut charts = BufWriter::new(fs::File::create(out.join("wood.charts"))?);
        for (face, tri) in g.triangles.iter().enumerate() {
            let points = tri.map(|i| Vec3::from(g.positions[i as usize]));
            let hits = domain.hits((points[0] + points[1] + points[2]) / 3.);
            for point in points {
                let mut data = [[0f32; 3]; 6];
                let mut sum = 0.;
                for (i, h) in hits.iter().enumerate() {
                    let s = &domain.segments[h.segment];
                    let a = Vec3::from(s.a);
                    let ab = Vec3::from(s.b) - a;
                    let t = ab.normalize();
                    let n = Vec3::from(s.normal);
                    let b = t.cross(n);
                    let delta = point - a;
                    let u = (delta.dot(ab) / ab.length_squared()).clamp(0., 1.);
                    let distance = (point - a - ab * u).length()
                        - (s.radii[0] + (s.radii[1] - s.radii[0]) * u);
                    let weight = (-(distance - hits[0].distance) / domain.blend_m)
                        .clamp(-60., 60.)
                        .exp();
                    sum += weight;
                    let x = delta.dot(n);
                    let z = delta.dot(b);
                    let projection = z.powi(4) / (x.powi(4) + z.powi(4)).max(1e-16);
                    let v = s.arc[0] + delta.dot(t) * (s.arc[1] - s.arc[0]) / ab.length();
                    let tile = material.recipe.tile_size;
                    data[i * 2] = [x / tile[0], v / tile[1], weight * projection];
                    data[i * 2 + 1] = [z / tile[0], v / tile[1], weight * (1. - projection)];
                }
                for mut d in data {
                    d[2] /= sum.max(1e-16);
                    floats(&mut charts, d)?;
                }
            }
            if face % 250_000 == 0 {
                println!("Exported charts {face}/{}", g.triangles.len());
            }
        }
        charts.flush()?;
        fs::write(
            out.join("bark.json"),
            serde_json::to_vec_pretty(
                &serde_json::json!({"resolution":fixed.resolution,"height_m":material.recipe.height_m,"roughness":0.93,"bridge":"native fixed base field; six anatomical projections evaluated from face-local frames; mature appearance approximation"}),
            )?,
        )?;
    }
    fs::write(
        out.join("bridge.json"),
        serde_json::to_vec_pretty(&records)?,
    )?;
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = Path::new("artifacts/ancestral-roots");
    fs::create_dir_all(out)?;
    if std::env::args().any(|a| a == "--export") {
        let scene: Scene = serde_json::from_reader(BufReader::new(fs::File::open(
            out.join("current.scene.json"),
        )?))?;
        return export(&scene, out);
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
    export(&scene, out)
}
