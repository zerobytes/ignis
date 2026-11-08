//! Export full native botanical meshes, an editable scene, portable GLB and native capture.
use ignis::{
    botany, engine::Engine, materials::library, meshes, model::RoomRecipe, render::Renderer,
};
use std::{
    fs,
    io::{BufReader, BufWriter},
    path::PathBuf,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("Usage: export_web_meshes INPUT.json OUTPUT_DIRECTORY".into());
    }
    let inputs: serde_json::Value =
        serde_json::from_reader(BufReader::new(fs::File::open(&args[0])?))?;
    let output = PathBuf::from(&args[1]);
    fs::create_dir_all(&output)?;
    let gpu_instance = wgpu::Instance::default();
    let mut renderer = None;
    for input in inputs.as_array().ok_or("Expected records")? {
        let id = input["id"].as_str().ok_or("Missing id")?;
        if !id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.' || c == b'-')
        {
            return Err("Invalid ID".into());
        }
        println!("Compiling {id}");
        let recipe: botany::Recipe = serde_json::from_reader(BufReader::new(fs::File::open(
            input["path"].as_str().ok_or("Missing source")?,
        )?))?;
        recipe.validate()?;
        let document = if let Some(path) = input["prepared_scene"].as_str() {
            let scene: ignis::model::Scene =
                serde_json::from_reader(BufReader::new(fs::File::open(path)?))?;
            scene.validate()?;
            let bound = scene
                .botany
                .iter()
                .find(|r| r.prefix == recipe.prefix)
                .ok_or("Prepared scene source missing")?;
            let mut standalone = bound.clone();
            if let Some(w) = standalone
                .settings
                .moss_layer
                .as_mut()
                .and_then(|m| m.world.as_mut())
            {
                w.prepared.clear();
            }
            if standalone != recipe {
                return Err("Prepared scene and standalone botanical source differ".into());
            }
            if !botany::moss_world::inspect(&scene, &[recipe.prefix.clone()])?["ready"]
                .as_bool()
                .unwrap_or(false)
            {
                return Err("Prepare world moss before catalog export".into());
            }
            let ids = recipe.all_parts();
            let mut doc = scene.meshes;
            doc.instances.retain(|i| ids.contains(&i.id));
            doc.assets
                .retain(|a| doc.instances.iter().any(|i| i.asset == a.id));
            doc.validate()?;
            doc
        } else {
            compile(&recipe, input)?
        };
        let portable = input["portable_colors"].as_bool().unwrap_or(false);
        let packet_document = if portable {
            portable_document(&document)?
        } else {
            document.clone()
        };
        let packet = if portable {
            prepare_portable_full(&packet_document)?
        } else {
            meshes::preview::prepare(&packet_document)?
        };
        let directory = output.join(id);
        fs::create_dir_all(&directory)?;
        // Native catalog deliveries always carry generator-owned render data.
        let full=botany::bake::compile(&recipe)?;
        let render_package=botany::representations::compile(&recipe,&document,&full)?;
        let render_bytes=render_package.encode()?;
        fs::write(directory.join("tree.ignis-plant-render"),&render_bytes)?;
        let companions=directory.join("tree.scene.json.plant-render");
        fs::create_dir_all(&companions)?;
        fs::write(companions.join(format!("{}.ignis-plant-render",recipe.prefix)),&render_bytes)?;
        fs::write(directory.join("plant-render.json"),serde_json::to_vec_pretty(&render_package.inspect())?)?;
        if input["botanical_lods"].as_bool().unwrap_or(false) {
            let lods = botany::lod::compile(&recipe, &document, Default::default())?;
            let bytes = serde_json::to_vec(&lods.stored)?;
            if bytes.len() > botany::MAX_SOURCE_BYTES {
                return Err("Botanical LOD sidecar exceeds byte budget".into());
            }
            fs::write(directory.join("tree.ignis-botany-lods"), bytes)?;
            fs::write(
                directory.join("botanical-lods.json"),
                serde_json::to_vec_pretty(&lods.inspect(&document))?,
            )?;
        }

        let glb = packet.glb();
        if glb.len() > u32::MAX as usize {
            return Err("GLB exceeds its u32 container length".into());
        }
        fs::write(directory.join("mesh.glb"), glb)?;
        let metadata = packet.metadata.clone();
        drop(packet);
        let mut scene = RoomRecipe {
            obstacles: 0,
            ..Default::default()
        }
        .generate()?;
        for e in &mut scene.entities {
            e.visible = Some(false);
        }
        scene.meshes = document;
        scene.botany = if let Some(path) = input["prepared_scene"].as_str() {
            let original: ignis::model::Scene =
                serde_json::from_reader(BufReader::new(fs::File::open(path)?))?;
            original
                .botany
                .into_iter()
                .filter(|r| r.prefix == recipe.prefix)
                .collect()
        } else {
            vec![recipe.clone()]
        };
        let min: Vec<f32> = serde_json::from_value(metadata["bounds"]["min"].clone())?;
        let max: Vec<f32> = serde_json::from_value(metadata["bounds"]["max"].clone())?;
        let center = glam::Vec3::from_array(std::array::from_fn(|i| (min[i] + max[i]) * 0.5));
        let radius =
            glam::Vec3::from_array(std::array::from_fn(|i| (max[i] - min[i]) * 0.5)).length();
        scene.camera.target = center.to_array();
        scene.camera.position = (center + glam::Vec3::new(0.9, 0.3, 2.55) * radius).to_array();
        scene.camera.fov_degrees = 45.;
        scene.light.direction = [-0.57357645, -0.65, -0.81915206];
        scene.light.ambient = 0.3;
        scene.light.shadow = None;
        scene.validate()?;
        serde_json::to_writer(
            BufWriter::new(fs::File::create(directory.join("tree.scene.json"))?),
            &scene,
        )?;
        let mut engine=Engine::new(scene)?;
        engine.install_plant_render_package(&render_bytes)?;
        let mut frame=engine.render_frame();
        frame.suppress_diagnostic_grid = true;
        if let Some(path) = input["thumbnail"].as_str() {
            fs::copy(path, directory.join("thumbnail.png"))?;
        } else {
            fs::write(directory.join("thumbnail.png"), {
                if renderer.is_none() {
                    renderer = Some(pollster::block_on(Renderer::new(&gpu_instance, None))?);
                }
                renderer.as_mut().unwrap().capture(&frame, 640, 640)?
            })?;
        }
        fs::write(
            directory.join("mesh.json"),
            serde_json::to_vec_pretty(&metadata)?,
        )?;
        let mut preview_recipe = recipe;
        preview_recipe.version = preview_recipe.version.max(4);
        preview_recipe.settings.axis_samples = 8;
        preview_recipe.settings.sides = 6;
        preview_recipe.settings.blade_samples = 4;
        if portable {
            if let Some(layer) = &mut preview_recipe.settings.moss_layer {
                if let Some(relief) = &mut layer.relief {
                    relief.mesh_edge_m = relief.mesh_edge_m.max(0.25);
                }
            }
        }
        let mut preview_document = compile(&preview_recipe, input)?;
        if let Some(layer) = preview_recipe
            .settings
            .moss_layer
            .clone()
            .filter(|m| m.world.is_some())
        {
            let placement = botany::moss_world::Placement::of(&preview_document.instances[0]);
            let mut local = preview_recipe.clone();
            let mut layer = layer;
            layer.habitat = Some(
                layer
                    .world
                    .as_ref()
                    .unwrap()
                    .environment
                    .local_habitat(&layer.habitat.clone().unwrap_or_default(), &placement),
            );
            layer.world = None;
            local.settings.moss_layer = Some(layer);
            let wood = preview_document
                .asset(&preview_recipe.parts()[0])?
                .geometry
                .clone();
            let leaves = preview_document
                .asset(&preview_recipe.parts()[1])?
                .geometry
                .clone();
            let coating =
                botany::bake::compile_static_moss(&local, &wood, Some(&leaves), placement.scale)?;
            let slot = preview_document
                .assets
                .iter_mut()
                .find(|a| a.id == coating.id)
                .ok_or("Preview moss asset missing")?;
            *slot = coating;
            preview_document.validate()?;
        }
        if portable {
            preview_document = portable_document(&preview_document)?;
        }
        let mut preview = meshes::preview::prepare(&preview_document)?;
        if portable {
            preview.metadata["material_appearance"] =
                serde_json::json!("representative-pbr-colors");
        }
        preview.metadata["quality"] = serde_json::json!("reduced-tessellation");
        preview.metadata["tessellation"] = serde_json::json!({"axis_samples":8,"sides":6,"blade_samples":4,"moss_mesh_edge_m":if portable{Some(0.25)}else{None}});
        fs::write(directory.join("preview.igmp"), preview.encode())?;
        fs::write(
            directory.join("preview.json"),
            serde_json::to_vec_pretty(&preview.metadata)?,
        )?;
        println!(
            "Exported {id}: {} parts",
            metadata["parts"].as_array().unwrap().len()
        );
    }
    Ok(())
}

fn compile(
    recipe: &botany::Recipe,
    input: &serde_json::Value,
) -> Result<meshes::Document, Box<dyn std::error::Error>> {
    let mut document = botany::bake::compile(recipe)?.document;
    if let Some(overrides) = input["materials"].as_object() {
        for (asset, path) in overrides {
            let material =
                library::decode(&fs::read(path.as_str().ok_or("Invalid material path")?)?)?;
            document
                .assets
                .iter_mut()
                .find(|a| a.id == *asset)
                .ok_or("Material asset missing")?
                .material = material;
        }
    }
    Ok(document)
}

// Explicit portable presentation only. The native download keeps independent
// moss coordinates, border shading and full materials in its original document.
fn portable_document(
    document: &meshes::Document,
) -> Result<meshes::Document, Box<dyn std::error::Error>> {
    let mut out = document.clone();
    for asset in &mut out.assets {
        let geometry = std::sync::Arc::make_mut(&mut asset.geometry);
        let mut used = vec![false; geometry.positions.len()];
        for t in &geometry.triangles {
            for &i in t {
                used[i as usize] = true;
            }
        }
        let mut remap = vec![0u32; used.len()];
        let mut next = 0;
        for (i, keep) in used.iter().enumerate() {
            if *keep {
                remap[i] = next;
                next += 1;
            }
        }
        for t in &mut geometry.triangles {
            *t = t.map(|i| remap[i as usize]);
        }
        let mut index = 0;
        geometry.positions.retain(|_| {
            let keep = used[index];
            index += 1;
            keep
        });
        geometry.material_coordinates = None;
        geometry.material_edge = None;
        if let Some(procedural) = asset.material.procedural.take() {
            let mut mean = [0f32; 3];
            for y in 0..16 {
                for x in 0..16 {
                    let sample =
                        procedural.sample([(x as f32 + 0.5) / 16., (y as f32 + 0.5) / 16.], 0.);
                    for (v, c) in mean.iter_mut().zip(sample.color_roughness) {
                        *v += c / 256.;
                    }
                }
            }
            for instance in &mut out.instances {
                if instance.asset == asset.id {
                    for (v, c) in instance.color.iter_mut().zip(mean) {
                        *v *= c;
                    }
                }
            }
        }
        asset.material.pattern = None;
        asset.material.secondary_pattern = None;
        asset.material.detail = None;
    }
    out.validate()?;
    Ok(out)
}

// Full GLB delivery is independent of the browser packet's aggregate 192 MiB
// envelope. Each static part still passes native preparation/integrity checks.
fn prepare_portable_full(
    document: &meshes::Document,
) -> Result<meshes::preview::Packet, Box<dyn std::error::Error>> {
    let mut data = vec![];
    let mut parts = vec![];
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for instance in &document.instances {
        let one = meshes::Document {
            assets: vec![document.asset(&instance.asset)?.clone()],
            instances: vec![instance.clone()],
            ..Default::default()
        };
        let packet = meshes::preview::prepare(&one)?;
        let base = data.len();
        if base
            .checked_add(packet.data.len())
            .is_none_or(|n| n > u32::MAX as usize)
        {
            return Err("GLB exceeds its u32 container length".into());
        }
        for mut part in packet.metadata["parts"]
            .as_array()
            .ok_or("Full mesh parts missing")?
            .clone()
        {
            for key in ["vertex_offset", "index_offset", "instance_offset"] {
                part[key] = serde_json::json!(
                    part[key].as_u64().ok_or("Full mesh offset missing")? + base as u64
                );
            }
            parts.push(part);
        }
        for j in 0..3 {
            low[j] = low[j].min(
                packet.metadata["bounds"]["min"][j]
                    .as_f64()
                    .ok_or("Bounds missing")?,
            );
            high[j] = high[j].max(
                packet.metadata["bounds"]["max"][j]
                    .as_f64()
                    .ok_or("Bounds missing")?,
            );
        }
        data.extend(packet.data);
    }
    Ok(meshes::preview::Packet {
        metadata: serde_json::json!({"parts":parts,"bounds":{"min":low,"max":high}}),
        data,
    })
}
