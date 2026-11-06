//! Render-only bridge of native meshes and the fixed anatomical bark field.
use glam::Vec3;
use ignis::model::Scene;
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

fn floats(w: &mut impl Write, values: impl IntoIterator<Item = f32>) -> std::io::Result<()> {
    for v in values {
        w.write_all(&v.to_le_bytes())?;
    }
    Ok(())
}
pub fn export(scene: &Scene, out: &Path) -> Result<(), Box<dyn std::error::Error>> {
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
        let mut pbr = BufWriter::new(fs::File::create(out.join("bark.pbr32f"))?);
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
            floats(
                &mut pbr,
                [s.color_roughness[3], s.response[3], s.response[0], 1.],
            )?;
        }
        tex.flush()?;
        pbr.flush()?;
        let rest = g.material_coordinates.as_ref().unwrap_or(&g.positions);
        if let Some(moss) = &domain.moss {
            let mut file = BufWriter::new(fs::File::create(out.join("wood.moss"))?);
            for p in rest {
                let field = moss.sample(Vec3::from(*p), 0.);
                floats(&mut file, [field.mask, field.variation, field.micro])?;
            }
            file.flush()?;
        } else if out.join("wood.moss").exists() {
            fs::remove_file(out.join("wood.moss"))?;
        }
        let mut charts = BufWriter::new(fs::File::create(out.join("wood.charts"))?);
        for (face, tri) in g.triangles.iter().enumerate() {
            let points = tri.map(|i| Vec3::from(rest[i as usize]));
            let hits = domain.hits((points[0] + points[1] + points[2]) / 3.);
            for point in points {
                let mut data = [[0f32; 3]; 6];
                let mut sum = 0.;
                let weights = domain.blend_weights(point, &hits);
                for (i, h) in hits.iter().enumerate() {
                    let weight = weights[i];
                    sum += weight;
                    let (q, v, _) = domain.coordinates(h.segment, point);
                    let [x, z] = q;
                    let projection = z.powi(4) / (x.powi(4) + z.powi(4)).max(1e-16);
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
                &serde_json::json!({"resolution":fixed.resolution,"height_m":material.height_m(),"bark_height_m":material.recipe.height_m,"moss":domain.moss,"roughness":0.93,"pbr_map":"bark.pbr32f","bridge":"native fixed base field; six anatomical projections evaluated from face-local frames; mature appearance approximation"}),
            )?,
        )?;
    }
    fs::write(
        out.join("bridge.json"),
        serde_json::to_vec_pretty(&records)?,
    )?;
    Ok(())
}
