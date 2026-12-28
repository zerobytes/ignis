//! The same received public state feeds native rendering and MCP captures.
use super::client::State;
use crate::{
    model::{Camera, Light, Result, invalid},
    render::{RenderBox, RenderFrame},
};
pub fn empty(camera: Camera, light: Light) -> RenderFrame {
    RenderFrame {
        clip: None,
        planet_air: None,
        suppress_diagnostic_grid: false,
        meshes: Default::default(),
        particles: Default::default(),
        earthwork: Vec::new(),
        distant_meshes: Default::default(),
        mesh_lods: Default::default(),
        mesh_lod_settings: Default::default(),
        camera,
        light,
        boxes: Vec::new(),
        player_primitives: Vec::new(),
        vision_guides: Vec::new(),
        hearing_guides: Vec::new(),
        noise_guides: Vec::new(),
        route_guides: Vec::new(),
        truncated_navigation_paths: 0,
        selection: None,
        selection_mesh: None,
    }
}
pub fn update(
    state: &State,
    frame: &mut RenderFrame,
    camera: Option<&Camera>,
) -> Result<()> {
    let predicted = state.predicted_offset();
    let drawn = state.interpolation.render_tick(std::time::Instant::now());
    let place = |id: u64, p: [f32; 3]| match predicted {
        Some((owner, d)) if owner == id => [p[0] + d[0], p[1] + d[1], p[2] + d[2]],
        _ => state.interpolation.position(id, drawn, p),
    };
    let content = state
        .content
        .as_ref()
        .ok_or_else(|| invalid("Remote visual content is not ready"))?;
    let tick = state
        .replica
        .tick()
        .ok_or_else(|| invalid("Remote baseline is not ready"))?;
    frame.camera = camera.unwrap_or(&content.camera).clone();
    frame.light = content.light.clone();
    // The host's world wind and local emitters share the replica clock.
    let emitters = state.replica.emitters();
    let wind = state.wind.clone().filter(|f| !f.is_calm() || !emitters.is_empty()).map(|field| {
        let field = if emitters.is_empty() {
            field
        } else {
            std::sync::Arc::new(field.with_emitters(emitters.as_ref().clone()))
        };
        crate::wind::grid::Source::local(
            field,
            tick as f64 / 60.,
        )
    });
    frame.particles.update(
        state.cue_particles.as_ref().unwrap_or(&content.particles),
        tick,
        wind.as_ref(),
    );
    frame.distant_meshes = content.distant_meshes.clone();
    match &state.ground {
        Some(ground) => ground.draw(glam::Vec3::from(frame.camera.position), &mut frame.earthwork),
        None => frame.earthwork.clear(),
    }
    frame.meshes.wind = wind;
    frame.meshes.mist.update(
        &content.mist, tick, content.world,
        state.ground.as_ref().map_or(&[], |g| g.grids.as_slice()), &content.meshes, &[], &[], frame.camera.position,
        (glam::Vec3::from(frame.camera.target) - glam::Vec3::from(frame.camera.position)).normalize_or_zero(), None,
    );
    // Protocol 13: free aerodynamic bodies at the host's rigid poses.
    let poses: Vec<_> = state
        .replica
        .wind()
        .values()
        .filter_map(|w| {
            let i = content.meshes.instances.get(w.instance as usize)?;
            let (position, rotation) =
                state
                    .interpolation
                    .pose(w.instance, drawn, (w.position(), w.rotation()));
            Some(crate::meshes::RigidPose {
                id: &i.id,
                instance: w.instance as usize,
                position,
                rotation,
            })
        })
        .collect();
    frame.meshes.update_posed(
        &content.meshes,
        tick,
        content.consumed.iter().map(String::as_str),
        &poses,
    );
    frame
        .meshes
        .append_avatars(&content.meshes, state.replica.avatars(), |id| {
            state
                .replica
                .actors()
                .get(&id)
                .map(|a| (place(a.id, a.position()), a.appearance.color))
        })?;
    frame.meshes.plant_wind = frame.meshes.wind.as_ref().and_then(|w| {
        state.plant_air.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
            .step(w, frame.camera.position.into())
    });
    frame.boxes.clear();
    frame.player_primitives.clear();
    frame
        .boxes
        .reserve(state.replica.actors().len() + state.replica.projectiles().len());
    frame.boxes.extend(
        state
            .replica
            .actors()
            .values()
            .filter(|a| {
                !state.replica.avatars().iter().any(|p| {
                    p.actor == a.id && p.hide_body && frame.meshes.drawn_avatars.contains(&a.id)
                })
            })
            .enumerate()
            .map(|(box_index, a)| {
                if a.appearance.kind == super::replica::Kind::Player {
                    frame
                        .player_primitives
                        .push(crate::render::PlayerPrimitive {
                            actor: a.id,
                            life: a.life,
                            box_index,
                        });
                }
                RenderBox {
                    geometry: a.appearance.geometry,
                    position: place(a.id, a.position()),
                    size: a.appearance.size,
                    color: if a.health.is_some_and(|h| h.units == 0) {
                        [0.22, 0.22, 0.24]
                    } else {
                        a.appearance.color
                    },
                }
            }),
    );
    frame
        .boxes
        .extend(state.replica.projectiles().iter().map(|p| RenderBox {
            geometry: Default::default(),
            position: p.millimeters.map(|v| v as f32 / 1000.),
            size: [p.half_extent * 2.; 3],
            color: [1., 0.72, 0.12],
        }));
    // Protocol 14: loose earthwork grains, drawn as small boxes in their
    // material's colour (wet soil darker) or the water's.
    if let Some(ground) = &state.ground {
        let document = ground.document();
        let size = 1.8 * document.loose.map_or(0.08, |l| l.radius);
        let water = document
            .water
            .as_ref()
            .map_or([0.12, 0.3, 0.45], |w| w.shallow_color);
        frame
            .boxes
            .extend(state.replica.grains().0.iter().map(|g| RenderBox {
                geometry: Default::default(),
                position: g.centimeters.map(|v| v as f32 / 100.),
                size: [size; 3],
                color: if g.kind == super::replica::GRAIN_WATER {
                    water
                } else {
                    let wet = 1. - 0.45 * f32::from(g.moisture) / 255.;
                    document
                        .materials
                        .get(g.kind as usize)
                        .map_or([0.4, 0.3, 0.2], |m| m.color.map(|c| c * wet))
                },
            }));
    }
    frame.vision_guides.clear();
    frame.hearing_guides.clear();
    frame.noise_guides.clear();
    frame.route_guides.clear();
    frame.truncated_navigation_paths = 0;
    frame.selection = None;
    Ok(())
}

pub fn pick(
    state: &State,
    camera: &Camera,
    x: f32,
    y: f32,
    width: u32,
    height: u32,
) -> Result<Option<super::protocol::Target>> {
    let (start, delta) = crate::picking::ray(camera, x, y, width, height)?;
    let mut best = None;
    for actor in state.replica.actors().values() {
        let volume = crate::geometry::Volume {
            geometry: actor.appearance.geometry,
            center: actor.position().into(),
            size: actor.appearance.size.into(),
        };
        let Some(t) = volume.cast(start, delta, glam::Vec3::ZERO, false, 0.) else {
            continue;
        };
        if best.is_none_or(|(old, old_t): (&super::replica::Actor, f32)| {
            t < old_t || (t == old_t && actor.id < old.id)
        }) {
            best = Some((actor, t));
        }
    }
    Ok(best.and_then(|(actor, _)| {
        actor
            .appearance
            .kind
            .actor()
            .then_some(super::protocol::Target {
                actor: actor.id,
                life: actor.life,
            })
    }))
}
