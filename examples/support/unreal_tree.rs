//! Snapshot bridge: source triangles and chart-local texture coordinates, not plant simulation.
use glam::Vec3;
use ignis::{materials::recipe::Procedural, meshes::Shading, model::Scene};
use serde_json::json;
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};
fn floats(dst: &mut Vec<u8>, v: impl IntoIterator<Item = f32>) {
    for x in v {
        dst.extend(x.to_le_bytes());
    }
}
fn png(path: &Path, size: u16, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut e = png::Encoder::new(
        BufWriter::new(fs::File::create(path)?),
        u32::from(size),
        u32::from(size),
    );
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()?.write_image_data(bytes)?;
    Ok(())
}
fn textures(p: &Procedural, out: &Path, id: &str) -> Result<(), Box<dyn std::error::Error>> {
    let fixed = p
        .fixed
        .as_ref()
        .ok_or("Portable appearance currently requires a fixed material tile")?;
    let mut color = Vec::new();
    let mut response = Vec::new();
    for s in fixed
        .samples
        .iter()
        .take(usize::from(fixed.resolution).pow(2))
    {
        for &c in &s.color_roughness[..3] {
            let c = c.clamp(0., 1.);
            let s = if c <= 0.0031308 {
                12.92 * c
            } else {
                1.055 * c.powf(1. / 2.4) - 0.055
            };
            color.push((s * 255.).round() as u8);
        }
        color.push(255);
        for c in [
            s.color_roughness[3],
            s.response[0],
            s.response[3],
            s.response[1],
        ] {
            response.push((c.clamp(0., 1.) * 255.).round() as u8);
        }
    }
    png(
        &out.join(format!("{id}_color.png")),
        fixed.resolution,
        &color,
    )?;
    png(
        &out.join(format!("{id}_response.png")),
        fixed.resolution,
        &response,
    )?;
    Ok(())
}
pub fn export(scene: &Scene, prefix: &str, out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let recipe = scene
        .botany
        .iter()
        .find(|r| r.prefix == prefix)
        .ok_or("Missing botanical recipe")?;
    fs::create_dir_all(out)?;
    let mut bin = Vec::new();
    let mut views = vec![];
    let mut acc = vec![];
    let mut meshes = vec![];
    let mut nodes = vec![];
    let mut mats = vec![];
    let mut records = vec![];
    for id in recipe.all_parts() {
        let a = scene.meshes.asset(&id)?;
        let instance = scene
            .meshes
            .instances
            .iter()
            .find(|i| i.id == id)
            .ok_or("Missing instance")?;
        if a.rig.is_some()
            || !a.clips.is_empty()
            || instance.playback.is_some()
            || instance.attachment.is_some()
            || a.shading != Shading::Smooth
        {
            return Err("Only static, standalone smooth botanical snapshots are supported".into());
        }
        let g = &a.geometry;
        let rest = g.material_coordinates.as_ref().unwrap_or(&g.positions);
        let mut normal = vec![Vec3::ZERO; g.positions.len()];
        for t in &g.triangles {
            let [a, b, c] = t.map(|i| Vec3::from(g.positions[i as usize]));
            let n = (b - a).cross(c - a);
            for &i in t {
                normal[i as usize] += n;
            }
        }
        for n in &mut normal {
            *n = n.normalize_or_zero();
        }
        if g.triangles
            .iter()
            .flatten()
            .any(|&i| normal[i as usize] == Vec3::ZERO)
        {
            return Err("Referenced zero-normal vertex requires face-corner fallback".into());
        }
        for n in &mut normal {
            if *n == Vec3::ZERO {
                *n = Vec3::Y;
            }
        }
        let p = a.material.procedural.as_ref();
        let anatomy = p.and_then(|p| p.recipe.anatomy.as_ref());
        if anatomy.is_some_and(|d| d.moss.as_ref().is_some_and(|m| m.coverage > 0.)) {
            return Err(
                "Legacy moss embedded in bark is not supported; use the separate moss layer".into(),
            );
        }
        let kind = if anatomy.is_some() {
            "anatomical"
        } else if p.is_some() {
            "triplanar"
        } else {
            "constant"
        };
        if let Some(p) = p {
            textures(p, out, &id)?;
        }
        let uv_count = if anatomy.is_some() {
            8
        } else if p.is_some() {
            3
        } else {
            0
        };
        let stride = 24 + uv_count * 8 + 16;
        let start = bin.len();
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let mut indices = Vec::<u32>::new();
        let mut count = 0usize;
        let mut hash = 14695981039346656037u64;
        let mut emit = |index: usize,
                        uv: &[[f32; 2]],
                        color: [f32; 4]|
         -> Result<(), Box<dyn std::error::Error>> {
            let n = normal[index];
            if n == Vec3::ZERO {
                return Err(
                    "Referenced vertex needs face-fallback normals, not supported in this bridge"
                        .into(),
                );
            }
            for j in 0..3 {
                min[j] = min[j].min(g.positions[index][j]);
                max[j] = max[j].max(g.positions[index][j]);
            }
            floats(&mut bin, g.positions[index]);
            floats(&mut bin, n.to_array());
            for v in uv {
                floats(&mut bin, *v);
            }
            floats(&mut bin, color);
            count += 1;
            Ok(())
        };
        println!(
            "Exporting {id}: {} source vertices / {} triangles / {kind}",
            g.positions.len(),
            g.triangles.len()
        );
        if let (Some(d), Some(p)) = (anatomy, p) {
            // Each face has a coherent chart set. Corner expansion changes indexing only,
            // never triangle positions, winding, smooth normals or silhouette.
            for (face, t) in g.triangles.iter().enumerate() {
                let points = t.map(|i| Vec3::from(rest[i as usize]));
                let hits = d.hits((points[0] + points[1] + points[2]) / 3.);
                for (&i, point) in t.iter().zip(points) {
                    let weights = d.blend_weights(point, &hits);
                    let mut uv = [[0.; 2]; 8];
                    let mut w = [0.; 6];
                    let mut maturity = 0.;
                    let mut gain = 0.;
                    for (j, h) in hits.iter().enumerate() {
                        let (q, v, _) = d.coordinates(h.segment, point);
                        let projection = q[1].powi(4) / (q[0].powi(4) + q[1].powi(4)).max(1e-16);
                        for k in 0..2 {
                            uv[2 * j + k] =
                                [q[k] / p.recipe.tile_size[0], v / p.recipe.tile_size[1]];
                        }
                        w[2 * j] = weights[j] * projection;
                        w[2 * j + 1] = weights[j] * (1. - projection);
                        let s = &d.segments[h.segment];
                        let ab = Vec3::from(s.b) - Vec3::from(s.a);
                        let at =
                            ((point - Vec3::from(s.a)).dot(ab) / ab.length_squared()).clamp(0., 1.);
                        let age = s.surface_age[0] + (s.surface_age[1] - s.surface_age[0]) * at;
                        let m = 1. - (-age.max(0.) / d.evolution.maturity_years).exp();
                        let growth = (s.growth[0] + (s.growth[1] - s.growth[0]) * at).max(0.);
                        maturity += weights[j] * m;
                        gain += weights[j]
                            * (d.evolution.young_height
                                + (d.evolution.mature_height - d.evolution.young_height) * m
                                + d.evolution.growth_response * growth / (1. + growth));
                    }
                    uv[6] = [w[0], w[1]];
                    uv[7] = [w[2], w[3]];
                    emit(i as usize, &uv, [w[4], w[5], maturity, gain / 4.])?;
                    indices.push(u32::try_from(indices.len())?);
                }
                if face % 250000 == 0 {
                    println!("  anatomical charts {face}/{}", g.triangles.len());
                }
            }
        } else {
            for i in 0..g.positions.len() {
                let r = rest[i];
                let n = normal[i];
                let uv = [[r[0], r[1]], [r[2], n.x], [n.y, n.z]];
                emit(
                    i,
                    &uv[..uv_count],
                    [1., 1., 1., g.material_edge.as_ref().map_or(1., |v| v[i])],
                )?;
            }
            indices.extend(g.triangles.iter().flatten().copied());
        }
        for t in &g.triangles {
            for &i in t {
                for f in g.positions[i as usize] {
                    for b in f.to_le_bytes() {
                        hash = (hash ^ u64::from(b)).wrapping_mul(1099511628211);
                    }
                }
            }
        }
        let index_at = bin.len();
        for i in &indices {
            bin.extend(i.to_le_bytes());
        }
        let vi = views.len();
        views.push(json!({"buffer":0,"byteOffset":start,"byteLength":count*stride,"byteStride":stride,"target":34962}));
        views.push(
            json!({"buffer":0,"byteOffset":index_at,"byteLength":indices.len()*4,"target":34963}),
        );
        let first = acc.len();
        acc.push(json!({"bufferView":vi,"componentType":5126,"count":count,"type":"VEC3","min":min,"max":max}));
        acc.push(json!({"bufferView":vi,"byteOffset":12,"componentType":5126,"count":count,"type":"VEC3"}));
        let mut attrs = serde_json::Map::new();
        attrs.insert("POSITION".into(), json!(first));
        attrs.insert("NORMAL".into(), json!(first + 1));
        for j in 0..uv_count {
            attrs.insert(format!("TEXCOORD_{j}"), json!(acc.len()));
            acc.push(json!({"bufferView":vi,"byteOffset":24+j*8,"componentType":5126,"count":count,"type":"VEC2"}));
        }
        attrs.insert("COLOR_0".into(), json!(acc.len()));
        acc.push(json!({"bufferView":vi,"byteOffset":24+uv_count*8,"componentType":5126,"count":count,"type":"VEC4"}));
        let ia = acc.len();
        acc.push(
            json!({"bufferView":vi+1,"componentType":5125,"count":indices.len(),"type":"SCALAR"}),
        );
        let part = meshes.len();
        mats.push(json!({"name":format!("{id}_bridge"),"doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":[instance.color[0],instance.color[1],instance.color[2],1.],"metallicFactor":0.,"roughnessFactor":0.95}}));
        meshes.push(json!({"name":id,"primitives":[{"attributes":attrs,"indices":ia,"material":part,"mode":4}]}));
        let pose = scene.meshes.pose(&id, 0)?;
        nodes.push(json!({"name":id,"mesh":part,"matrix":pose.world_transform.into_iter().flatten().collect::<Vec<_>>()}));
        records.push(json!({"id":id,"kind":kind,"source_vertices":g.positions.len(),"export_vertices":count,"triangles":g.triangles.len(),"ordered_triangle_positions_fnv1a64":format!("{hash:016x}"),"transform":pose.world_transform,"bounds":{"min":min,"max":max},"tint":instance.color,"reflectance":a.material.reflectance,"tile_size":p.map(|p|p.recipe.tile_size),"height_m":p.map(|p|p.recipe.height_m),"edge_darkening":p.map(|p|p.recipe.edge_darkening),"anti_tiling":p.and_then(|p|p.recipe.anti_tiling.as_ref()),"evolution":anatomy.map(|d|&d.evolution)}));
    }
    let desc = json!({"asset":{"version":"2.0","generator":"Ignis botanical Unreal appearance bridge"},"scene":0,"scenes":[{"nodes":(0..nodes.len()).collect::<Vec<_>>()}],"nodes":nodes,"meshes":meshes,"materials":mats,"buffers":[{"byteLength":bin.len()}],"bufferViews":views,"accessors":acc,"extras":{"appearance":"Requires import_unreal.py; glTF fallback materials are placeholders","triangles_reduced":false,"source_scene_version":scene.version}});
    let mut header = serde_json::to_vec(&desc)?;
    while !header.len().is_multiple_of(4) {
        header.push(b' ');
    }
    let size = u32::try_from(28 + header.len() + bin.len())?;
    let temp = out.join(".ancestral-tree.glb.tmp");
    let mut f = BufWriter::new(fs::File::create(&temp)?);
    f.write_all(b"glTF")?;
    f.write_all(&2u32.to_le_bytes())?;
    f.write_all(&size.to_le_bytes())?;
    f.write_all(&(header.len() as u32).to_le_bytes())?;
    f.write_all(b"JSON")?;
    f.write_all(&header)?;
    f.write_all(&(bin.len() as u32).to_le_bytes())?;
    f.write_all(b"BIN\0")?;
    f.write_all(&bin)?;
    f.flush()?;
    drop(f);
    fs::rename(temp, out.join("ancestral-tree.glb"))?;
    fs::write(
        out.join("export.json"),
        serde_json::to_vec_pretty(
            &json!({"parts":records,"prefix":prefix,"source_scene_version":scene.version,"source_recipe_version":recipe.version,"camera":scene.camera,"light":scene.light,"appearance":"Unreal custom materials from native fixed tiles and face-local anatomical charts","plant_simulation_transferred":false,"ignis_resolution":[2085,1474],"limitations":["Chart choice and weights interpolated from triangle corners rather than searched per pixel","Evolution gain averaged across charts","8-bit texture quantization and vertex-color quantization in Unreal","Unreal bump filtering and lighting differ; no pixel equality claim"]}),
        )?,
    )?;
    fs::write(
        out.join("README.md"),
        include_str!("../../docs/botany-unreal-export.md"),
    )?;
    fs::write(
        out.join("import_unreal.py"),
        include_str!("../../scripts/import_botany_unreal.py"),
    )?;
    fs::write(
        out.join("sampling.ush"),
        include_str!("../../scripts/botany_unreal_sampling.ush"),
    )?;
    println!("Wrote full tree: {size} bytes");
    Ok(())
}
