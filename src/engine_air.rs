//! Session and scene configuration share the same near-field sampler.
use super::*;
use crate::wind::adaptive::Settings;
use glam::Vec3;
use std::sync::Arc;

impl Engine {
    pub fn wind_refinement(&self) -> Settings {
        self.air
            .config
            .as_deref()
            .or(self.scene.wind.adaptive.as_deref())
            .cloned()
            .unwrap_or_else(|| Settings {
                enabled: self.live_mist().active() && self.live_mist().interactions,
                ..Settings::default()
            })
    }
    pub fn set_wind_refinement(&mut self, settings: Option<Arc<Settings>>) -> Result<()> {
        if let Some(doc) = &settings {
            doc.validate()?;
        }
        let old = self.wind_refinement();
        self.air.config = settings;
        let new = self.wind_refinement();
        if old.tree != new.tree || old.fixed != new.fixed || old.objects != new.objects {
            self.air.revision = None;
        }
        self.advance_air(true);
        self.view_revision += 1;
        Ok(())
    }
    pub fn wind_refinement_stats(&self) -> (usize, usize, f64) {
        (self.air.cells, self.air.limited, self.air.last_ms)
    }
    pub(super) fn advance_air(&mut self, force: bool) {
        let settings = self
            .air
            .config
            .clone()
            .or_else(|| self.scene.wind.adaptive.clone());
        let defaults = Settings::default();
        let cfg = settings.as_deref().unwrap_or(&defaults);
        let sim = &self.simulation;
        let enabled = settings.as_ref().map_or_else(
            || self.live_mist().interactions && self.live_mist().active(),
            |s| s.enabled,
        );
        let env = sim.planet.as_ref().and_then(|w| w.environment.as_ref());
        let frame = sim.planet.as_ref().and_then(|w| env?.wind_frame(w.anchor));
        if !enabled || (sim.planet.is_some() && frame.is_none()) {
            if self.air.tick.is_some() {
                let cfg = self.air.config.take();
                self.air = Default::default();
                self.air.config = cfg;
            }
            return;
        }
        let environment = env.map(Arc::downgrade).unwrap_or_default();
        let rebuild =
            self.air.revision != Some(self.revision) || !self.air.environment.ptr_eq(&environment);
        if !force
            && !rebuild
            && self
                .air
                .tick
                .is_some_and(|t| t == sim.tick || !sim.tick.is_multiple_of(60 / cfg.hz as u64))
        {
            return;
        }
        let start = std::time::Instant::now();
        let air = &mut self.air;
        if rebuild {
            air.revision = Some(self.revision);
            air.environment = environment;
            air.clear_static();
            let mut tree = |p: Vec3, scale: f32, id: Option<&str>| {
                let profile = id
                    .and_then(|s| cfg.objects.get(s))
                    .copied()
                    .unwrap_or(cfg.tree);
                let r = (scale * 0.32).clamp(0.14, 2.);
                let height = (scale * 4.).clamp(1., 15.);
                air.fixed(p + Vec3::Y * height, Vec3::new(r, height, r), profile, true);
            };
            if let Some(e) = env {
                if let Some(origin) = e.mist_anchor() {
                    for (p, scale) in e.mist_trees(origin) {
                        tree(p, scale, None);
                    }
                }
            } else {
                for (_, roots) in sim.earthwork.grids.iter().filter_map(|g| g.backdrop.get()) {
                    for &p in roots {
                        tree(p, 1., None);
                    }
                }
                let mut wood: std::collections::HashSet<_> = self
                    .scene
                    .botany
                    .iter()
                    .map(|b| format!("{}_wood", b.prefix))
                    .collect();
                wood.extend(self.scene.mist.automatic.canopy_assets.iter().cloned());
                for i in &self.scene.meshes.instances {
                    if wood.contains(&i.asset) {
                        tree(i.position.into(), i.scale, Some(&i.id));
                    }
                }
                for e in &self.scene.entities {
                    if e.body == Some(BodyKind::Fixed) {
                        air.fixed(
                            e.transform.position.into(),
                            Vec3::from(e.transform.size) * 0.5,
                            cfg.objects.get(&e.id).copied().unwrap_or(cfg.fixed),
                            !e.geometry.is_box(),
                        );
                    }
                }
            }
        }
        sim.collect_body_samples(&mut air.bodies);
        if let Some(frame) = frame {
            for b in &mut air.bodies {
                b.center = (frame.origin + frame.rotation * b.center.as_dvec3()).as_vec3();
                b.velocity = (frame.rotation * b.velocity.as_dvec3()).as_vec3();
            }
        }
        let focus = air
            .bodies
            .iter()
            .find(|b| b.player)
            .or_else(|| air.bodies.first())
            .map_or(Vec3::ZERO, |b| b.center);
        air.advance(cfg, &sim.wind.field, sim.tick, focus);
        air.last_ms = start.elapsed().as_secs_f64() * 1e3;
        air.peak_ms = air.peak_ms.max(air.last_ms);
    }
}
