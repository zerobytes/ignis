//! glTF 2.0 import of a skinned character: mesh, rig, weights and clips.
//!
//! Reads `.glb` or `.gltf` (embedded base64 or sibling `.bin` buffers given
//! by the caller). The skin's bind pose becomes the rig rest pose; scale in
//! the joint hierarchy is removed (bones are rigid) and animations are
//! resampled at the engine tick and reduced to the keys that matter.
use crate::meshes::{
    Asset, Bone, Clip, Geometry, Keyframe, MAX_BONES, Rig, Shading, Track, Weight,
};
use crate::model::{Result, invalid};
use base64::Engine as _;
use glam::{Mat4, Quat, Vec3};
use serde_json::Value;
use std::sync::Arc;

pub const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
/// Engine ticks per second used to resample clips.
const RATE: f32 = 60.;

pub struct Imported {
    pub asset: Asset,
    pub report: Value,
}

/// Splits a `.glb` into its JSON and binary chunk, or reads `.gltf` JSON.
fn container(bytes: &[u8]) -> Result<(Value, Option<Vec<u8>>)> {
    if bytes.len() >= 12 && &bytes[..4] == b"glTF" {
        let u32_at = |i: usize| -> Result<u32> {
            Ok(u32::from_le_bytes(
                bytes
                    .get(i..i + 4)
                    .ok_or_else(|| invalid("Truncated glb"))?
                    .try_into()
                    .unwrap(),
            ))
        };
        let mut at = 12;
        let (mut json, mut bin) = (None, None);
        while at + 8 <= bytes.len() {
            let len = u32_at(at)? as usize;
            let kind = u32_at(at + 4)?;
            let body = bytes
                .get(at + 8..at + 8 + len)
                .ok_or_else(|| invalid("Truncated glb chunk"))?;
            match kind {
                0x4E4F534A => json = Some(body),
                0x004E4942 => bin = Some(body.to_vec()),
                _ => {}
            }
            at += 8 + len;
        }
        let json = json.ok_or_else(|| invalid("glb has no JSON chunk"))?;
        let value = serde_json::from_slice(json).map_err(|e| invalid(format!("glTF JSON: {e}")))?;
        Ok((value, bin))
    } else {
        let value =
            serde_json::from_slice(bytes).map_err(|e| invalid(format!("glTF JSON: {e}")))?;
        Ok((value, None))
    }
}

struct Doc {
    json: Value,
    buffers: Vec<Vec<u8>>,
}
impl Doc {
    fn get(&self, kind: &str, i: usize) -> Result<&Value> {
        self.json[kind]
            .get(i)
            .ok_or_else(|| invalid(format!("glTF {kind}[{i}] missing")))
    }
    /// Reads an accessor as rows of f32 (normalized integers mapped to 0..1).
    fn read(&self, accessor: usize) -> Result<Vec<Vec<f32>>> {
        let a = self.get("accessors", accessor)?;
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        let width = match a["type"].as_str().unwrap_or("") {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            t => return Err(invalid(format!("glTF accessor type {t} unsupported"))),
        };
        let component = a["componentType"].as_u64().unwrap_or(0);
        let size = match component {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            c => return Err(invalid(format!("glTF component type {c} unsupported"))),
        };
        let normalized = a["normalized"].as_bool().unwrap_or(false);
        if a.get("sparse").is_some() {
            return Err(invalid("Sparse glTF accessors are not supported"));
        }
        let Some(view) = a["bufferView"].as_u64() else {
            return Ok(vec![vec![0.; width]; count]);
        };
        let v = self.get("bufferViews", view as usize)?;
        let buffer = self
            .buffers
            .get(v["buffer"].as_u64().unwrap_or(0) as usize)
            .ok_or_else(|| invalid("glTF buffer missing"))?;
        let start = v["byteOffset"].as_u64().unwrap_or(0) as usize
            + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = v["byteStride"]
            .as_u64()
            .map_or(width * size, |s| s as usize);
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let mut row = Vec::with_capacity(width);
            for c in 0..width {
                let at = start + i * stride + c * size;
                let b = buffer
                    .get(at..at + size)
                    .ok_or_else(|| invalid("glTF accessor out of buffer"))?;
                let x = match component {
                    5126 => f32::from_le_bytes(b.try_into().unwrap()),
                    5125 => u32::from_le_bytes(b.try_into().unwrap()) as f32,
                    5123 => {
                        let x = u16::from_le_bytes(b.try_into().unwrap()) as f32;
                        if normalized { x / 65535. } else { x }
                    }
                    5122 => {
                        let x = i16::from_le_bytes(b.try_into().unwrap()) as f32;
                        if normalized { (x / 32767.).max(-1.) } else { x }
                    }
                    5121 => {
                        let x = b[0] as f32;
                        if normalized { x / 255. } else { x }
                    }
                    _ => {
                        let x = b[0] as i8 as f32;
                        if normalized { (x / 127.).max(-1.) } else { x }
                    }
                };
                row.push(x);
            }
            out.push(row);
        }
        Ok(out)
    }
}

fn node_trs(n: &Value) -> (Vec3, Quat, Vec3) {
    if let Some(m) = n["matrix"].as_array() {
        let m: Vec<f32> = m.iter().map(|x| x.as_f64().unwrap_or(0.) as f32).collect();
        if m.len() == 16 {
            let (s, r, t) = Mat4::from_cols_slice(&m).to_scale_rotation_translation();
            return (t, r, s);
        }
    }
    let v = |key: &str, d: &[f32]| -> Vec<f32> {
        n[key]
            .as_array()
            .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.) as f32).collect())
            .unwrap_or_else(|| d.to_vec())
    };
    let t = v("translation", &[0., 0., 0.]);
    let r = v("rotation", &[0., 0., 0., 1.]);
    let s = v("scale", &[1., 1., 1.]);
    (
        Vec3::new(t[0], t[1], t[2]),
        Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize(),
        Vec3::new(s[0], s[1], s[2]),
    )
}
fn rigid(m: Mat4) -> Mat4 {
    let (_, r, t) = m.to_scale_rotation_translation();
    Mat4::from_rotation_translation(r.normalize(), t)
}
fn name(
    raw: Option<&str>,
    fallback: String,
    taken: &mut std::collections::BTreeSet<String>,
) -> String {
    let mut base: String = raw
        .unwrap_or("")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if base.is_empty() {
        base = fallback;
    }
    let mut out = base.clone();
    let mut k = 2;
    while !taken.insert(out.clone()) {
        out = format!("{base}_{k}");
        k += 1;
    }
    out
}

/// Imports the first skin of a glTF file and every animation that drives it.
/// `external` resolves a relative buffer URI to its bytes (`.gltf` + `.bin`).
pub fn import(
    bytes: &[u8],
    id: &str,
    external: &mut dyn FnMut(&str) -> Result<Vec<u8>>,
    tolerance_degrees: f32,
) -> Result<Imported> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(invalid("glTF exceeds 64 MiB"));
    }
    let (json, bin) = container(bytes)?;
    let mut buffers = Vec::new();
    for (i, b) in json["buffers"].as_array().into_iter().flatten().enumerate() {
        match b["uri"].as_str() {
            None => buffers.push(
                bin.clone()
                    .ok_or_else(|| invalid("glb binary chunk missing"))?,
            ),
            Some(uri) if uri.starts_with("data:") => {
                let data = uri.split_once(',').map(|x| x.1).unwrap_or("");
                buffers.push(
                    base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .map_err(|_| invalid(format!("glTF buffer {i}: bad base64")))?,
                );
            }
            Some(uri) => buffers.push(external(uri)?),
        }
    }
    let doc = Doc { json, buffers };
    let nodes = doc.json["nodes"].as_array().cloned().unwrap_or_default();
    let mut parent = vec![None; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        for c in n["children"].as_array().into_iter().flatten() {
            if let Some(c) = c.as_u64().map(|c| c as usize).filter(|c| *c < nodes.len()) {
                parent[c] = Some(i);
            }
        }
    }
    let skin = doc
        .get("skins", 0)
        .map_err(|_| invalid("glTF has no skin"))?;
    let joints: Vec<usize> = skin["joints"]
        .as_array()
        .ok_or_else(|| invalid("glTF skin has no joints"))?
        .iter()
        .filter_map(|j| j.as_u64().map(|j| j as usize))
        .collect();
    if joints.is_empty() || joints.len() > MAX_BONES || joints.iter().any(|j| *j >= nodes.len()) {
        return Err(invalid("glTF skin needs 1..256 valid joints"));
    }
    // Rest (node) transforms and globals, with scale.
    let rest: Vec<(Vec3, Quat, Vec3)> = nodes.iter().map(node_trs).collect();
    let globals = |trs: &[(Vec3, Quat, Vec3)]| -> Vec<Mat4> {
        let mut out = vec![Mat4::IDENTITY; nodes.len()];
        let mut done = vec![false; nodes.len()];
        fn visit(
            i: usize,
            parent: &[Option<usize>],
            trs: &[(Vec3, Quat, Vec3)],
            out: &mut [Mat4],
            done: &mut [bool],
        ) {
            if done[i] {
                return;
            }
            let local = Mat4::from_scale_rotation_translation(trs[i].2, trs[i].1, trs[i].0);
            out[i] = match parent[i] {
                Some(p) => {
                    visit(p, parent, trs, out, done);
                    out[p] * local
                }
                None => local,
            };
            done[i] = true;
        }
        for i in 0..nodes.len() {
            visit(i, &parent, trs, &mut out, &mut done);
        }
        out
    };
    let rest_globals = globals(&rest);
    // Bind globals from inverse bind matrices (else the rest pose).
    let bind: Vec<Mat4> = match skin["inverseBindMatrices"].as_u64() {
        Some(a) => doc
            .read(a as usize)?
            .iter()
            .map(|m| Mat4::from_cols_slice(m).inverse())
            .collect(),
        None => joints.iter().map(|j| rest_globals[*j]).collect(),
    };
    if bind.len() != joints.len() {
        return Err(invalid("glTF inverse bind matrices do not match joints"));
    }
    // Bones in parent-first order; a bone's parent is its nearest joint ancestor.
    let joint_of = |node: usize| joints.iter().position(|j| *j == node);
    let joint_parent = |k: usize| -> Option<usize> {
        let mut cursor = parent[joints[k]];
        while let Some(p) = cursor {
            if let Some(j) = joint_of(p) {
                return Some(j);
            }
            cursor = parent[p];
        }
        None
    };
    let mut order: Vec<usize> = Vec::with_capacity(joints.len());
    let mut placed = vec![false; joints.len()];
    while order.len() < joints.len() {
        let before = order.len();
        for k in 0..joints.len() {
            if !placed[k] && joint_parent(k).is_none_or(|p| placed[p]) {
                placed[k] = true;
                order.push(k);
            }
        }
        if order.len() == before {
            return Err(invalid("glTF joint hierarchy has a cycle"));
        }
    }
    let bone_of: Vec<usize> = {
        let mut v = vec![0; joints.len()];
        for (b, k) in order.iter().enumerate() {
            v[*k] = b;
        }
        v
    };
    let rigid_bind: Vec<Mat4> = bind.iter().map(|m| rigid(*m)).collect();
    let mut taken = std::collections::BTreeSet::new();
    let bones: Vec<Bone> = order
        .iter()
        .map(|&k| {
            let local = match joint_parent(k) {
                Some(p) => rigid_bind[p].inverse() * rigid_bind[k],
                None => rigid_bind[k],
            };
            let (_, r, t) = local.to_scale_rotation_translation();
            Bone {
                name: name(
                    nodes[joints[k]]["name"].as_str(),
                    format!("bone{}", bone_of[k]),
                    &mut taken,
                ),
                parent: joint_parent(k).map(|p| bone_of[p] as u8),
                translation: t.to_array(),
                rotation: r.normalize().to_array(),
            }
        })
        .collect();

    // Geometry: every triangle primitive of every node skinned by skin 0.
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    let mut weights = Vec::new();
    for n in &nodes {
        if n["skin"].as_u64() != Some(0) {
            continue;
        }
        let Some(mesh) = n["mesh"].as_u64() else {
            continue;
        };
        let mesh = doc.get("meshes", mesh as usize)?;
        for p in mesh["primitives"].as_array().into_iter().flatten() {
            if p["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let attr = &p["attributes"];
            let (Some(pos), Some(j), Some(w)) = (
                attr["POSITION"].as_u64(),
                attr["JOINTS_0"].as_u64(),
                attr["WEIGHTS_0"].as_u64(),
            ) else {
                continue;
            };
            let base = positions.len() as u32;
            let pos = doc.read(pos as usize)?;
            let j = doc.read(j as usize)?;
            let w = doc.read(w as usize)?;
            if j.len() != pos.len() || w.len() != pos.len() {
                return Err(invalid("glTF skin attributes do not match positions"));
            }
            for ((p, j), w) in pos.iter().zip(&j).zip(&w) {
                positions.push([p[0], p[1], p[2]]);
                let mut pairs: Vec<(u8, f32)> = (0..4)
                    .filter(|&c| w[c] > 0.)
                    .map(|c| {
                        let k = (j[c] as usize).min(joints.len() - 1);
                        (bone_of[k] as u8, w[c])
                    })
                    .collect();
                if pairs.is_empty() {
                    pairs.push((0, 1.));
                }
                let sum: f32 = pairs.iter().map(|p| p.1).sum();
                let mut out = Weight {
                    joints: [0; 4],
                    weights: [0.; 4],
                    extra: None,
                };
                for (c, (jj, ww)) in pairs.iter().enumerate() {
                    out.joints[c] = *jj;
                    out.weights[c] = ww / sum;
                }
                weights.push(out);
            }
            let count = (positions.len() as u32) - base;
            match p["indices"].as_u64() {
                Some(i) => {
                    let idx = doc.read(i as usize)?;
                    for t in idx.chunks_exact(3) {
                        triangles.push([
                            base + t[0][0] as u32,
                            base + t[1][0] as u32,
                            base + t[2][0] as u32,
                        ]);
                    }
                }
                None => {
                    for t in 0..count / 3 {
                        triangles.push([base + 3 * t, base + 3 * t + 1, base + 3 * t + 2]);
                    }
                }
            }
        }
    }
    if positions.is_empty() {
        return Err(invalid("glTF skin drives no triangle mesh"));
    }
    // Skinned glTF vertices are in the bind space of the skin: the engine
    // rest pose. Move the floor to y = 0.
    let floor = positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    for p in &mut positions {
        p[1] -= floor;
    }
    let lift = Mat4::from_translation(Vec3::new(0., -floor, 0.));
    let mut bones = bones;
    for (b, k) in order.iter().enumerate() {
        if joint_parent(*k).is_none() {
            let m = lift
                * Mat4::from_rotation_translation(
                    Quat::from_array(bones[b].rotation),
                    Vec3::from(bones[b].translation),
                );
            let (_, r, t) = m.to_scale_rotation_translation();
            bones[b].translation = t.to_array();
            bones[b].rotation = r.normalize().to_array();
        }
    }

    // Clips: sample node TRS at the engine rate, rebuild rigid locals.
    let mut clips = Vec::new();
    let mut clip_report = Vec::new();
    let mut clip_names = std::collections::BTreeSet::new();
    for (ai, anim) in doc.json["animations"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let samplers = anim["samplers"].as_array().cloned().unwrap_or_default();
        let mut channels = Vec::new();
        let mut end = 0f32;
        for ch in anim["channels"].as_array().into_iter().flatten() {
            let Some(node) = ch["target"]["node"].as_u64().map(|n| n as usize) else {
                continue;
            };
            let path = ch["target"]["path"].as_str().unwrap_or("");
            let Some(s) = ch["sampler"]
                .as_u64()
                .and_then(|s| samplers.get(s as usize))
            else {
                continue;
            };
            let times: Vec<f32> = doc
                .read(s["input"].as_u64().unwrap_or(0) as usize)?
                .into_iter()
                .map(|r| r[0])
                .collect();
            let values = doc.read(s["output"].as_u64().unwrap_or(0) as usize)?;
            let cubic = s["interpolation"].as_str() == Some("CUBICSPLINE");
            let step = s["interpolation"].as_str() == Some("STEP");
            // Cubic spline rows come as (in-tangent, value, out-tangent).
            let values: Vec<Vec<f32>> = if cubic {
                values.chunks(3).filter_map(|c| c.get(1).cloned()).collect()
            } else {
                values
            };
            if times.is_empty() || times.len() != values.len() {
                continue;
            }
            end = end.max(*times.last().unwrap());
            channels.push((node, path.to_string(), times, values, step));
        }
        if channels.is_empty() || end <= 0. {
            continue;
        }
        let ticks = ((end * RATE).round() as u32).clamp(1, crate::meshes::MAX_TICK);
        let mut per_bone: Vec<Vec<(u32, Vec3, Quat)>> = vec![Vec::new(); joints.len()];
        for tick in 0..=ticks {
            let t = tick as f32 / RATE;
            let mut trs = rest.clone();
            for (node, path, times, values, step) in &channels {
                let i = times.partition_point(|x| *x <= t);
                let (a, b, f) = if i == 0 {
                    (0, 0, 0.)
                } else if i >= times.len() {
                    (times.len() - 1, times.len() - 1, 0.)
                } else {
                    let f = (t - times[i - 1]) / (times[i] - times[i - 1]).max(1e-6);
                    (i - 1, i, if *step { 0. } else { f.clamp(0., 1.) })
                };
                let (va, vb) = (&values[a], &values[b]);
                match path.as_str() {
                    "translation" if va.len() >= 3 => {
                        trs[*node].0 =
                            Vec3::new(va[0], va[1], va[2]).lerp(Vec3::new(vb[0], vb[1], vb[2]), f)
                    }
                    "rotation" if va.len() >= 4 => {
                        let qa = Quat::from_xyzw(va[0], va[1], va[2], va[3]).normalize();
                        let qb = Quat::from_xyzw(vb[0], vb[1], vb[2], vb[3]).normalize();
                        trs[*node].1 = qa.slerp(qb, f).normalize();
                    }
                    "scale" if va.len() >= 3 => {
                        trs[*node].2 =
                            Vec3::new(va[0], va[1], va[2]).lerp(Vec3::new(vb[0], vb[1], vb[2]), f)
                    }
                    _ => {}
                }
            }
            let g = globals(&trs);
            for (b, &k) in order.iter().enumerate() {
                let own = rigid(g[joints[k]]);
                let local = match joint_parent(k) {
                    Some(p) => rigid(g[joints[p]]).inverse() * own,
                    None => lift * own,
                };
                let (_, r, tr) = local.to_scale_rotation_translation();
                per_bone[b].push((tick, tr, r.normalize()));
            }
        }
        // Keep a key only where linear interpolation between kept keys
        // would miss it by more than the tolerance.
        let angle = tolerance_degrees.to_radians();
        let mut tracks = Vec::new();
        let mut keys = 0;
        for (b, samples) in per_bone.iter().enumerate() {
            let rest_t = Vec3::from(bones[b].translation);
            let rest_r = Quat::from_array(bones[b].rotation);
            let still = samples
                .iter()
                .all(|(_, t, r)| t.distance(rest_t) < 0.001 && r.angle_between(rest_r) < angle);
            if still {
                continue;
            }
            let mut kept = vec![0usize];
            let mut anchor = 0;
            for i in 1..samples.len() {
                if i == samples.len() - 1 {
                    kept.push(i);
                    break;
                }
                // Can anchor..=i+1 be one segment?
                let (a, c) = (&samples[anchor], &samples[i + 1]);
                let span = (c.0 - a.0) as f32;
                let fits = (anchor + 1..=i).all(|m| {
                    let f = (samples[m].0 - a.0) as f32 / span;
                    a.1.lerp(c.1, f).distance(samples[m].1) < 0.002
                        && a.2.slerp(c.2, f).angle_between(samples[m].2) < angle
                });
                if !fits {
                    kept.push(i);
                    anchor = i;
                }
            }
            keys += kept.len();
            tracks.push(Track {
                bone: b as u8,
                keys: kept
                    .into_iter()
                    .map(|i| Keyframe {
                        tick: samples[i].0,
                        translation: samples[i].1.to_array(),
                        rotation: samples[i].2.to_array(),
                    })
                    .collect(),
            });
        }
        if tracks.is_empty() {
            continue;
        }
        let clip_id = name(anim["name"].as_str(), format!("clip{ai}"), &mut clip_names);
        clip_report.push(serde_json::json!({
            "id": clip_id, "duration_ticks": ticks, "seconds": end, "tracks": tracks.len(), "keys": keys,
        }));
        clips.push(Arc::new(Clip {
            id: clip_id,
            duration_ticks: ticks,
            tracks,
        }));
    }
    let height = positions.iter().map(|p| p[1]).fold(0f32, f32::max);
    let asset = Asset {
        id: id.to_string(),
        geometry: Arc::new(Geometry {
            positions,
            triangles,
            material_coordinates: None,
            material_edge: None,
        }),
        shading: Shading::Smooth,
        material: Default::default(),
        rig: Some(Arc::new(Rig { bones, weights })),
        clips,
    };
    asset.validate()?;
    let report = serde_json::json!({
        "asset": id,
        "vertices": asset.geometry.positions.len(),
        "triangles": asset.geometry.triangles.len(),
        "bones": asset.rig.as_ref().map_or(0, |r| r.bones.len()),
        "height": height,
        "clips": clip_report,
        "note": "Units are the file's (glTF metres). Bind pose is the rest pose; floor moved to y=0. Next: creature rig_summary on this asset.",
    });
    Ok(Imported { asset, report })
}
