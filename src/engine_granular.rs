use super::*;
use crate::granular::document::{self as g, Operation as Op};
impl Engine {
    pub(crate) fn rocks_command(&mut self, operation: &crate::rocks::Operation) -> Result<Value> {
        use crate::rocks::Operation as R;
        match operation {
            R::Generate { recipe } => {
                let rock = crate::rocks::generate(recipe)?;
                Ok(crate::rocks::summary(recipe, &rock))
            }
            R::Place {
                id,
                recipe,
                position,
                yaw_degrees,
                scale,
                color,
                collision,
                material,
            } => {
                if self.playing || self.planet_active() {
                    return Err(invalid("Pause the ordinary scene before placing rocks"));
                }
                if id.is_empty() || id.len() > 59 {
                    return Err(invalid(
                        "Rock ID must be 1..59 ASCII letters, digits, _ or -",
                    ));
                }
                if !position
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 100_000.)
                    || !yaw_degrees.is_finite()
                    || !scale.is_finite()
                    || !(0.01..=100.).contains(scale)
                    || !color
                        .iter()
                        .all(|c| c.is_finite() && (0. ..=1.).contains(c))
                {
                    return Err(invalid(
                        "Rock placement needs a finite position, yaw, scale 0.01..100 and color 0..1",
                    ));
                }
                let rock = crate::rocks::generate(recipe)?;
                let summary = crate::rocks::summary(recipe, &rock);
                let asset = crate::meshes::Asset {
                    id: format!("rock-{id}"),
                    geometry: std::sync::Arc::new(rock.geometry),
                    shading: if recipe.smooth() {
                        crate::meshes::Shading::Smooth
                    } else {
                        crate::meshes::Shading::Flat
                    },
                    material: material.as_deref().cloned().unwrap_or_default(),
                    rig: None,
                    clips: Vec::new(),
                };
                let instance = crate::meshes::Instance {
                    id: id.clone(),
                    asset: asset.id.clone(),
                    position: *position,
                    rotation: glam::Quat::from_rotation_y(yaw_degrees.to_radians()).to_array(),
                    scale: *scale,
                    color: *color,
                    playback: None,
                    attachment: None,
                };
                self.apply_edits(
                    [
                        SceneEdit::Mesh {
                            edit: crate::meshes::Edit::PutAsset { asset },
                        },
                        SceneEdit::Mesh {
                            edit: crate::meshes::Edit::PutInstance { instance },
                        },
                        SceneEdit::SetMeshCollision {
                            instance: id.clone(),
                            enabled: *collision,
                        },
                    ]
                    .into_iter(),
                )?;
                Ok(json!({"placed": id, "rock": summary}))
            }
            R::Scatter { scatter } => self.scatter_rocks(scatter),
            R::Massif { massif } => self.build_massif(massif),
            R::BreakMassif { request } => self.break_massif(request),
            R::RemoveMassif { id } => {
                if self.playing || self.planet_active() {
                    return Err(invalid("Pause the ordinary scene before editing massifs"));
                }
                let mut scene = self.scene.clone();
                let meshes = crate::massif::remove_outputs(&mut scene, id);
                let before = scene.massifs.len();
                scene.massifs.retain(|m| &m.id != id);
                let recipe = before != scene.massifs.len();
                if !meshes && !recipe {
                    return Err(invalid(format!("No massif {id} in the scene")));
                }
                let stones = drop_break_stones(&mut scene, id);
                self.replace(scene)?;
                Ok(
                    json!({"removed_massif": id, "recipe_removed": recipe, "break_stones_removed": stones}),
                )
            }
        }
    }

    fn build_massif(&mut self, massif: &crate::massif::Massif) -> Result<Value> {
        if self.playing || self.planet_active() {
            return Err(invalid("Pause the ordinary scene before building a massif"));
        }
        massif.validate()?;
        let mut scene = self.scene.clone();
        // Stones broken out under a cut history this recipe no longer has
        // would sit inside restored rock.
        let rewritten = scene
            .massifs
            .iter()
            .find(|m| m.id == massif.id)
            .is_some_and(|old| {
                old.cuts.len() > massif.cuts.len() || massif.cuts[..old.cuts.len()] != old.cuts[..]
            });
        let stones = if rewritten {
            drop_break_stones(&mut scene, &massif.id)
        } else {
            0
        };
        let mut report = crate::massif::install(&mut scene, massif)?;
        report["break_stones_removed"] = json!(stones);
        // The recipe is stored so files keep it instead of the meshes.
        match scene.massifs.iter_mut().find(|m| m.id == massif.id) {
            Some(m) => *m = massif.clone(),
            None => scene.massifs.push(massif.clone()),
        }
        scene.version = scene.version.max(crate::massif::SCENE_VERSION);
        self.replace(scene)?;
        report["recipe_stored"] = json!(true);
        let owner = format!("massif:{}", massif.id);
        report["lod"] = self
            .mesh_lods
            .generated
            .iter()
            .find(|p| p.owner == owner)
            .map_or(Value::Null, |p| p.inspect());
        Ok(report)
    }

    /// Cut a region out of a massif and turn the rock that filled it, and
    /// the rock the cut leaves hanging, into loose granular stones. Broken
    /// pieces use a few outlines of this massif's own fragments (hull
    /// templates, the largest that fits); sawn blocks use box templates of
    /// their exact size. Each rock type (palette colour or body) has its own
    /// granular material. Fixed rocks the cut takes away go; stones anchored
    /// there are freed.
    fn break_massif(&mut self, request: &crate::massif::Break) -> Result<Value> {
        use crate::granular::document as g;
        use crate::massif::Tool;
        if self.playing || self.planet_active() {
            return Err(invalid("Pause the ordinary scene before breaking a massif"));
        }
        let started = std::time::Instant::now();
        request.validate()?;
        let Some(massif) = self
            .scene
            .massifs
            .iter()
            .find(|m| m.id == request.massif)
            .cloned()
        else {
            return Err(invalid(format!(
                "No massif {} in the scene",
                request.massif
            )));
        };
        if massif.cuts.len() >= crate::massif::MAX_CUTS {
            return Err(invalid("This massif already has the most cuts it takes"));
        }
        let (centre, struck) = match (&request.centre, &request.aim) {
            (Some(c), _) => (*c, None),
            (None, Some(a)) => {
                let origin = glam::Vec3::from(a.origin);
                let direction = glam::Vec3::from(a.direction).normalize();
                let Some((hit, normal)) =
                    self.simulation
                        .surface_ray(origin, direction, a.max_distance)
                else {
                    return Err(invalid("The aim meets no fixed surface"));
                };
                (
                    (hit + direction * a.depth).to_array(),
                    Some(json!({"point": hit.to_array(), "normal": normal.to_array()})),
                )
            }
            (None, None) => unreachable!("validated"),
        };
        let cut = request.cut(&massif, centre);
        let size = f64::from(request.fragment_size);
        let extraction = crate::massif::extract(&massif, &cut, &request.tool, size)?;
        let fragments = &extraction.fragments;
        if fragments.is_empty() {
            return Err(invalid("The region holds no rock of this massif"));
        }
        let mut granular = (*self.scene.granular).clone();
        let free =
            |granular: &g::Document| g::MAX_TEMPLATES.saturating_sub(granular.templates.len());
        // Sawn blocks: one box template per block size.
        let mut new_templates = 0;
        let mut block_template = std::collections::BTreeMap::<[i64; 3], String>::new();
        for f in fragments {
            let Some(b) = f.block else { continue };
            let cm = b.to_array().map(|v| (v * 100.).round() as i64);
            if block_template.contains_key(&cm) {
                continue;
            }
            let id = format!("massif-{}-block-{}x{}x{}", massif.id, cm[0], cm[1], cm[2]);
            if granular.template(&id).is_none() {
                if free(&granular) == 0 {
                    return Err(invalid(
                        "The granular document has no room for another stone shape",
                    ));
                }
                let extents = b.as_vec3().to_array();
                granular.templates.push(g::Template {
                    id: id.clone(),
                    shape: g::Shape::ChamferedBox {
                        extents,
                        bevel: extents.iter().copied().fold(f32::MAX, f32::min) * 0.03,
                    },
                    linear: None,
                    size: b.max_element() as f32,
                });
                new_templates += 1;
            }
            block_template.insert(cm, id);
        }
        // Irregular pieces: reuse this massif's outlines, else keep some.
        let prefix = format!("massif-{}-shard-", massif.id);
        let mut shapes: Vec<(String, f32)> = granular
            .templates
            .iter()
            .filter(|t| t.id.starts_with(&prefix))
            .map(|t| (t.id.clone(), t.size))
            .collect();
        let irregular: Vec<&crate::massif::Fragment> =
            fragments.iter().filter(|f| f.block.is_none()).collect();
        if shapes.is_empty() && !irregular.is_empty() {
            let mut order: Vec<usize> = (0..irregular.len()).collect();
            order.sort_by(|a, b| irregular[*a].extent.total_cmp(&irregular[*b].extent));
            let count = usize::from(request.variants).min(order.len());
            if count > free(&granular) {
                return Err(invalid(format!(
                    "The granular document has room for {} more stone shapes; lower variants",
                    free(&granular)
                )));
            }
            for k in 0..count {
                let f = irregular[order[(k * 2 + 1) * order.len() / (count * 2)]];
                let id = format!("{prefix}{k}");
                let size = (f.extent as f32).clamp(0.05, 20.);
                granular.templates.push(g::Template {
                    id: id.clone(),
                    shape: g::Shape::Hull {
                        points: f.points.iter().map(|p| p.as_vec3().to_array()).collect(),
                    },
                    linear: None,
                    size,
                });
                shapes.push((id, size));
                new_templates += 1;
            }
        }
        // Materials: per palette colour (or the requested one), then per body.
        let mut materials = Vec::new();
        for (c, colour) in massif.palette.iter().enumerate() {
            materials.push(match &request.material {
                Some(id) => {
                    if granular.material(id).is_none() {
                        return Err(invalid(format!("No granular material {id}")));
                    }
                    id.clone()
                }
                None => {
                    let id = format!("massif-{}-rock-{c}", massif.id);
                    if granular.material(&id).is_none() {
                        granular.materials.push(
                            serde_json::from_value(json!({
                                "id": id, "tags": ["rock", "massif"], "color": colour,
                            }))
                            .expect("default rock material"),
                        );
                    }
                    id
                }
            });
        }
        for body in &massif.bodies {
            let id = format!("massif-{}-{}", massif.id, body.id);
            let mut tags = vec!["rock".to_string(), "massif".into(), body.id.clone()];
            tags.extend(
                body.tags
                    .iter()
                    .filter(|t| !tags.contains(t))
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            tags.truncate(16);
            let material: g::Material = serde_json::from_value(json!({
                "id": id, "tags": tags, "color": body.color, "density": body.density,
            }))
            .expect("body material");
            match granular.materials.iter_mut().find(|m| m.id == id) {
                Some(m) => {
                    m.tags = material.tags;
                    m.color = material.color;
                    m.density = material.density;
                }
                None => granular.materials.push(material),
            }
            materials.push(id);
        }
        let turn = crate::massif::rotation(&massif);
        let origin = glam::DVec3::from_array(massif.position.map(f64::from));
        let local =
            |p: [f32; 3]| turn.inverse() * (glam::DVec3::from_array(p.map(f64::from)) - origin);
        let group = format!("massif-{}-break", massif.id);
        let mut by_material = std::collections::BTreeMap::<String, (usize, f64)>::new();
        let (mut blocks, mut loose) = (0, 0);
        for f in fragments {
            let template = match f.block {
                Some(b) => {
                    blocks += 1;
                    block_template[&b.to_array().map(|v| (v * 100.).round() as i64)].clone()
                }
                None => {
                    // The largest shape that fits, so neighbours start apart
                    // rather than overlapping; else the smallest.
                    let extent = f.extent as f32 * 1.05;
                    shapes
                        .iter()
                        .filter(|s| s.1 <= extent)
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .or_else(|| shapes.iter().min_by(|a, b| a.1.total_cmp(&b.1)))
                        .expect("at least one shape")
                        .0
                        .clone()
                }
            };
            loose += usize::from(f.loose);
            let material = materials[f.colour.min(materials.len() - 1)].clone();
            let entry = by_material.entry(material.clone()).or_default();
            entry.0 += 1;
            entry.1 += f.volume;
            granular.placements.push(g::Placement {
                group: group.clone(),
                template,
                material,
                position: (origin + turn * f.centre).as_vec3().to_array(),
                rotation: (turn * f.turn).as_quat().to_array(),
                anchored: request.anchored,
            });
        }
        // Stones fixed where rock went now fall.
        let mut freed = 0;
        for p in &mut granular.placements {
            if p.anchored && p.group != group {
                let reach = granular_size(&granular.templates, &p.template);
                if crate::massif::cut_distance(&massif, &cut, local(p.position)) < f64::from(reach)
                {
                    p.anchored = false;
                    freed += 1;
                }
            }
        }
        let needed = granular.placements.len() as u32
            + granular
                .generators
                .iter()
                .filter(|g| g.on_start)
                .map(|g| g.count)
                .sum::<u32>();
        granular.capacity = granular.capacity.max(needed).min(g::MAX_CAPACITY);
        let mut scene = self.scene.clone();
        scene.version = scene
            .version
            .max(crate::massif::SCENE_VERSION)
            .max(g::SCENE_VERSION);
        granular.validate(scene.version)?;
        // Fixed rocks (rocks.place, rocks.scatter) on rock that went.
        let gone: std::collections::BTreeSet<String> = scene
            .meshes
            .instances
            .iter()
            .filter(|i| i.asset.starts_with("rock-"))
            .filter(|i| {
                let q = local(i.position);
                let margin = f64::from(i.scale) * 0.5 + 0.5;
                crate::massif::cut_distance(&massif, &cut, q) < margin
                    || fragments
                        .iter()
                        .any(|f| f.loose && f.centre.distance(q) < f.extent * 0.5 + margin)
            })
            .map(|i| i.id.clone())
            .collect();
        scene.meshes.instances.retain(|i| !gone.contains(&i.id));
        scene.collision_meshes.retain(|c| !gone.contains(c));
        let mut recipe = massif.clone();
        recipe.cuts.push(cut);
        recipe.validate()?;
        let report = crate::massif::install(&mut scene, &recipe)?;
        if let Some(m) = scene.massifs.iter_mut().find(|m| m.id == recipe.id) {
            *m = recipe.clone();
        }
        scene.granular = std::sync::Arc::new(granular);
        self.replace(scene)?;
        Ok(json!({
            "massif": recipe.id,
            "centre": centre,
            "struck": struck,
            "tool": match request.tool { Tool::Break => "break", Tool::Saw { .. } => "saw" },
            "cuts": recipe.cuts.len(),
            "stones": fragments.len(),
            "whole_blocks": blocks,
            "came_loose": loose,
            "by_material": by_material.into_iter().map(|(m, (n, v))| json!({
                "material": m, "stones": n, "volume_m3": (v * 10.).round() / 10.,
            })).collect::<Vec<_>>(),
            "new_stone_shapes": new_templates,
            "sampling_m": extraction.step,
            "anchored_stones_freed": freed,
            "fixed_rocks_removed": gone.len(),
            "group": group,
            "seconds": started.elapsed().as_secs_f64(),
            "rebuild": report,
        }))
    }

    /// Rise and drop of the surroundings of each hit that passes the rule's
    /// slope and height filters, probed at `context_radius` in 8 directions.
    fn surface_context(
        &self,
        scatter: &crate::rocks::Scatter,
        rule: &crate::rocks::Rule,
        hits: &[Option<(glam::Vec3, glam::Vec3)>],
    ) -> std::collections::HashMap<usize, (f32, f32)> {
        let mut out = std::collections::HashMap::new();
        if rule.context_radius <= 0. {
            return out;
        }
        let mut which = Vec::new();
        let mut probes = Vec::new();
        for (index, hit) in hits.iter().enumerate() {
            let Some((surface, normal)) = hit else {
                continue;
            };
            let slope = normal.y.clamp(-1., 1.).acos().to_degrees();
            if slope < rule.slope_degrees[0]
                || slope > rule.slope_degrees[1]
                || surface.y < rule.height[0]
                || surface.y > rule.height[1]
            {
                continue;
            }
            which.push((index, surface.y));
            for d in 0..8 {
                let a = d as f32 * std::f32::consts::FRAC_PI_4;
                probes.push([
                    surface.x + rule.context_radius * a.cos(),
                    surface.z + rule.context_radius * a.sin(),
                ]);
            }
        }
        let around = self
            .simulation
            .surface_hits(&probes, scatter.top, scatter.bottom);
        for ((index, y), ring) in which.into_iter().zip(around.chunks(8)) {
            let heights = ring.iter().map(|h| h.map_or(scatter.bottom, |(p, _)| p.y));
            let (low, high) = heights.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), v| {
                (l.min(v), h.max(v))
            });
            out.insert(index, (high - y, y - low));
        }
        out
    }

    fn scatter_rocks(&mut self, scatter: &crate::rocks::Scatter) -> Result<Value> {
        use crate::rocks::Output;
        use glam::{Quat, Vec3};
        if self.playing || self.planet_active() {
            return Err(invalid("Pause the ordinary scene before scattering rocks"));
        }
        scatter.validate()?;
        // Loose stones need the granular templates and materials they name.
        for r in &scatter.rules {
            if let Output::Stones {
                template,
                materials,
                ..
            } = &r.output
            {
                let doc = &self.scene.granular;
                if doc.template(template).is_none()
                    || materials.is_empty()
                    || materials.iter().any(|w| {
                        doc.material(&w.material).is_none()
                            || !w.weight.is_finite()
                            || w.weight < 0.
                    })
                    || materials.iter().map(|w| w.weight).sum::<f32>() <= 0.
                {
                    return Err(invalid(format!(
                        "Scatter rule {}: the scene's granular document must define template {template} and the weighted materials",
                        r.id
                    )));
                }
            }
        }
        // Remove this scatter's earlier output so rays see the bare surface.
        let instance_prefix = format!("{}-", scatter.id);
        let asset_prefix = format!("rock-{}-", scatter.id);
        let old_instances: Vec<String> = self
            .scene
            .meshes
            .instances
            .iter()
            .filter(|i| i.id.starts_with(&instance_prefix) && i.asset.starts_with(&asset_prefix))
            .map(|i| i.id.clone())
            .collect();
        let old_assets: Vec<String> = self
            .scene
            .meshes
            .assets
            .iter()
            .filter(|a| a.id.starts_with(&asset_prefix))
            .map(|a| a.id.clone())
            .collect();
        let mut granular = (*self.scene.granular).clone();
        let old_placements = granular.placements.len();
        granular.placements.retain(|p| p.group != scatter.id);
        let removed_placements = old_placements - granular.placements.len();
        if !old_instances.is_empty() || !old_assets.is_empty() || removed_placements > 0 {
            let mut edits = Vec::new();
            for id in &old_instances {
                edits.push(SceneEdit::SetMeshCollision {
                    instance: id.clone(),
                    enabled: false,
                });
                edits.push(SceneEdit::Mesh {
                    edit: crate::meshes::Edit::RemoveInstance { id: id.clone() },
                });
            }
            for id in &old_assets {
                edits.push(SceneEdit::Mesh {
                    edit: crate::meshes::Edit::RemoveAsset { id: id.clone() },
                });
            }
            if removed_placements > 0 {
                edits.push(SceneEdit::SetGranular {
                    document: std::sync::Arc::new(granular.clone()),
                });
            }
            self.apply_edit_batches(edits)?;
        }
        let mut edits = Vec::new();
        let mut report = Vec::new();
        let mut fixed_total = 0;
        for (k, rule) in scatter.rules.iter().enumerate() {
            let candidates = scatter.candidates(k);
            let hits = self
                .simulation
                .surface_hits(&candidates, scatter.top, scatter.bottom);
            let mut random = scatter.randoms(k);
            let (mut missed, mut slope_rejected, mut height_rejected, mut placed) = (0, 0, 0, 0);
            let mut context_rejected = 0;
            let context = self.surface_context(scatter, rule, &hits);
            // Fixed rocks share a few generated variants.
            let variants: Vec<(String, f32)> = match &rule.output {
                Output::Fixed {
                    recipe,
                    variants,
                    material,
                    ..
                } => {
                    let mut out = Vec::new();
                    for v in 0..*variants {
                        let mut r = recipe.clone();
                        r.seed = recipe.seed.wrapping_add(u64::from(v) * 7919);
                        let rock = crate::rocks::generate(&r)?;
                        let height = rock.extents()[1];
                        let id = format!("{asset_prefix}{}-{v}", rule.id);
                        edits.push(SceneEdit::Mesh {
                            edit: crate::meshes::Edit::PutAsset {
                                asset: crate::meshes::Asset {
                                    id: id.clone(),
                                    geometry: std::sync::Arc::new(rock.geometry),
                                    shading: if r.smooth() {
                                        crate::meshes::Shading::Smooth
                                    } else {
                                        crate::meshes::Shading::Flat
                                    },
                                    material: material.as_deref().cloned().unwrap_or_default(),
                                    rig: None,
                                    clips: Vec::new(),
                                },
                            },
                        });
                        out.push((id, height));
                    }
                    out
                }
                Output::Stones { template, .. } => {
                    let t = &self.scene.granular.templates
                        [self.scene.granular.template(template).expect("checked")];
                    vec![(t.id.clone(), t.size * 0.6)]
                }
            };
            for (index, hit) in hits.into_iter().enumerate() {
                let [yaw, scale, variant, color, pick] = random();
                let Some((surface, normal)) = hit else {
                    missed += 1;
                    continue;
                };
                let slope = normal.y.clamp(-1., 1.).acos().to_degrees();
                if slope < rule.slope_degrees[0] || slope > rule.slope_degrees[1] {
                    slope_rejected += 1;
                    continue;
                }
                if surface.y < rule.height[0] || surface.y > rule.height[1] {
                    height_rejected += 1;
                    continue;
                }
                if let Some(&(rise, drop)) = context.get(&index)
                    && (rise < rule.rise[0]
                        || rise > rule.rise[1]
                        || drop < rule.drop[0]
                        || drop > rule.drop[1])
                {
                    context_rejected += 1;
                    continue;
                }
                let scale = rule.scale[0] + (rule.scale[1] - rule.scale[0]) * scale;
                let (asset, height) =
                    &variants[((variant * variants.len() as f32) as usize).min(variants.len() - 1)];
                let tilt =
                    Quat::IDENTITY.slerp(Quat::from_rotation_arc(Vec3::Y, normal), rule.align);
                let rotation = tilt * Quat::from_rotation_y(yaw * std::f32::consts::TAU);
                let up = rotation * Vec3::Y;
                let centre = surface + up * (height * scale) * (0.5 - rule.sink);
                match &rule.output {
                    Output::Fixed {
                        color: base,
                        color_jitter,
                        collision,
                        ..
                    } => {
                        if fixed_total >= crate::rocks::MAX_FIXED_ROCKS {
                            return Err(invalid(format!(
                                "Scatter places more than {} fixed rocks; lower densities",
                                crate::rocks::MAX_FIXED_ROCKS
                            )));
                        }
                        let id = format!("{instance_prefix}{}-{placed}", rule.id);
                        let shade = 1. + (color * 2. - 1.) * color_jitter;
                        edits.push(SceneEdit::Mesh {
                            edit: crate::meshes::Edit::PutInstance {
                                instance: crate::meshes::Instance {
                                    id: id.clone(),
                                    asset: asset.clone(),
                                    position: centre.to_array(),
                                    rotation: rotation.to_array(),
                                    scale,
                                    color: base.map(|c| (c * shade).clamp(0., 1.)),
                                    playback: None,
                                    attachment: None,
                                },
                            },
                        });
                        if *collision {
                            edits.push(SceneEdit::SetMeshCollision {
                                instance: id,
                                enabled: true,
                            });
                        }
                        fixed_total += 1;
                    }
                    Output::Stones {
                        template,
                        materials,
                        anchored,
                    } => {
                        let total: f32 = materials.iter().map(|w| w.weight).sum();
                        let mut edge = 0.;
                        let material = materials
                            .iter()
                            .find(|w| {
                                edge += w.weight / total;
                                pick <= edge
                            })
                            .unwrap_or(materials.last().expect("checked"));
                        granular
                            .placements
                            .push(crate::granular::document::Placement {
                                group: scatter.id.clone(),
                                template: template.clone(),
                                material: material.material.clone(),
                                position: centre.to_array(),
                                rotation: rotation.to_array(),
                                anchored: *anchored,
                            });
                    }
                }
                placed += 1;
            }
            report.push(json!({"rule": rule.id, "candidates": candidates.len(), "placed": placed,
                "missed_surface": missed, "slope_rejected": slope_rejected, "height_rejected": height_rejected,
                "context_rejected": context_rejected}));
        }
        if granular.placements.iter().any(|p| p.group == scatter.id) {
            granular.validate(
                self.scene
                    .version
                    .max(crate::granular::document::SCENE_VERSION),
            )?;
            edits.push(SceneEdit::SetGranular {
                document: std::sync::Arc::new(granular),
            });
        }
        if !edits.is_empty() {
            self.apply_edit_batches(edits)?;
        }
        Ok(
            json!({"scatter": scatter.id, "rules": report, "fixed_rocks": fixed_total,
            "removed_previous": {"instances": old_instances.len(), "placements": removed_placements}}),
        )
    }

    pub(crate) fn granular_command(&mut self, operation: &Op) -> Result<Value> {
        match operation {
            Op::Inspect {
                stones,
                region,
                limit,
            } => {
                if let Some(r) = region {
                    r.validate()?;
                }
                if *limit > g::MAX_INSPECT_STONES {
                    return Err(invalid("Granular inspect limit is at most2000 stones"));
                }
                let mut out = self
                    .simulation
                    .inspect_granular(*stones, region.as_ref(), *limit);
                if !self.scene.granular.is_empty() {
                    out["document"] = json!(self.scene.granular);
                }
                Ok(out)
            }
            Op::Replace { document } => {
                if self.playing || self.planet_active() {
                    return Err(invalid(
                        "Pause the ordinary scene before authoring a granular world",
                    ));
                }
                document.validate(self.scene.version.max(g::SCENE_VERSION))?;
                self.apply_edits(std::iter::once(SceneEdit::SetGranular {
                    document: document.clone(),
                }))?;
                Ok(self.simulation.inspect_granular(false, None, 0))
            }
            Op::Act { actions } => {
                if self.planet_active() || !self.simulation.granular.is_active() {
                    return Err(invalid(
                        "Granular actions require an ordinary scene with a granular document",
                    ));
                }
                if let Some(error) = &self.simulation.granular.halted {
                    return Err(invalid(format!(
                        "Granular world halted ({error}); reset the scene"
                    )));
                }
                if actions.is_empty() || actions.len() > g::MAX_ACTIONS_PER_TICK {
                    return Err(invalid("Granular act requires1..64 actions"));
                }
                let document = self.simulation.granular.document.clone();
                for action in actions {
                    action.validate(&document)?;
                }
                // All validated before any is queued.
                self.simulation.queue_granular(actions)?;
                Ok(
                    json!({"queued":actions.len(),"apply_tick":self.simulation.tick + 1,
                    "last_event":self.simulation.mechanics.sequence}),
                )
            }
            Op::Pick { origin, direction } => {
                if !origin.iter().chain(direction).all(|v| v.is_finite())
                    || direction.iter().all(|v| *v == 0.)
                {
                    return Err(invalid("Pick needs a finite origin and nonzero direction"));
                }
                Ok(self.simulation.pick_granular(*origin, *direction))
            }
            Op::Events { after, filter } => {
                let mut filter = filter.clone().unwrap_or_default();
                if filter.subject_tags.is_empty() && filter.subject.is_none() {
                    filter.subject_tags.push("granular".into());
                }
                let events = self
                    .simulation
                    .mechanics
                    .events_after(*after, Some(&filter));
                Ok(
                    json!({"events":events,"last":self.simulation.mechanics.sequence,
                    "dropped":self.simulation.mechanics.dropped,"tick":self.simulation.tick}),
                )
            }
        }
    }
}

/// Largest extent of a granular template (metres), 1 when unknown.
fn granular_size(templates: &[crate::granular::document::Template], id: &str) -> f32 {
    templates.iter().find(|t| t.id == id).map_or(1., |t| t.size)
}

/// Removes the stones broken out of massif `id`; returns how many.
fn drop_break_stones(scene: &mut crate::model::Scene, id: &str) -> usize {
    let group = format!("massif-{id}-break");
    if !scene.granular.placements.iter().any(|p| p.group == group) {
        return 0;
    }
    let granular = std::sync::Arc::make_mut(&mut scene.granular);
    let before = granular.placements.len();
    granular.placements.retain(|p| p.group != group);
    before - granular.placements.len()
}
