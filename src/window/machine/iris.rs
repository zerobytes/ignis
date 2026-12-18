//! A local, kinematic earthmover. The flight path is independent of the
//! machines. Only ordinary runtime Dig/Fill operations change the world.
use super::*;
use crate::earthwork::{self as e, Grid};
use glam::Vec2;

mod hull;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    site: String,
    material: String,
    spawn: [f32; 2],
    bed: f32,
    crest: f32,
    radius: f32,
    #[serde(default)]
    route: Vec<[f32; 2]>,
    #[serde(default)]
    cutaway: BTreeSet<String>,
    #[serde(default)]
    gauges: Vec<Gauge>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Gauge {
    name: String,
    axis: e::water::Axis,
    face: usize,
    start: usize,
    end: usize,
}

impl Gauge {
    fn rate(&self, grid: &Grid) -> Result<f64> {
        let (forward, reverse) = e::water::rates(grid, self.axis, self.face, self.start, self.end)?;
        Ok(forward - reverse)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Beam {
    Idle,
    Cut,
    Raise,
}

pub(super) struct Iris {
    profile: Profile,
    site: usize,
    position: Vec2,
    altitude: f32,
    radius: f32,
    bed: f32,
    beam: Beam,
    waypoint: Option<usize>,
    last_stamp: Option<(Vec2, f32, f32, Beam)>,
    elapsed: f32,
    measuring: bool,
}

fn surface(grid: &Grid, p: Vec2) -> f32 {
    grid.column_at(p.x, p.y)
        .map_or(grid.origin.y, |i| grid.column_top(i) + grid.water_depth(i))
}

impl Iris {
    pub(super) fn new(profile: Profile, service: &Service) -> anyhow::Result<Self> {
        let rt = &service.engine.simulation.earthwork;
        let site = rt
            .document
            .sites
            .iter()
            .position(|s| s.id == profile.site)
            .ok_or_else(|| invalid("Unknown flight site"))?;
        let g = rt
            .grids
            .get(site)
            .ok_or_else(|| invalid("Flight site unavailable"))?;
        anyhow::ensure!(
            rt.document.material(&profile.material).is_some()
                && (1.0..=6.0).contains(&profile.radius)
                && (g.origin.y..profile.crest).contains(&profile.bed)
                && profile.crest <= g.origin.y + 100.
                && std::iter::once(&profile.spawn)
                    .chain(&profile.route)
                    .all(|&[x, z]| g.contains(Vec3::new(x, 0., z))),
            "Invalid flight path, material or beam dimensions"
        );
        anyhow::ensure!(
            profile.gauges.len() <= 4
                && profile
                    .gauges
                    .iter()
                    .all(|v| v.name.len() <= 24 && v.rate(g).is_ok()),
            "Invalid water gauge"
        );
        Ok(Self {
            measuring: false,
            site,
            position: profile.spawn.into(),
            radius: profile.radius,
            bed: profile.bed,
            altitude: profile.crest + 3.,
            profile,
            beam: Beam::Idle,
            waypoint: None,
            last_stamp: None,
            elapsed: 0.,
        })
    }

    pub(super) fn stop(&mut self) {
        self.waypoint = None;
        self.beam = Beam::Idle;
        self.last_stamp = None;
    }

    pub(super) fn home(&mut self) {
        self.stop();
        self.position = self.profile.spawn.into();
        self.radius = self.profile.radius;
        self.bed = self.profile.bed;
        self.altitude = self.profile.crest + 3.;
    }

    pub(super) fn key(&mut self, code: KeyCode) {
        use KeyCode::*;
        match code {
            KeyB if self.waypoint.is_some() => self.stop(),
            KeyB if !self.profile.route.is_empty() => {
                self.home();
                self.waypoint = Some(0);
            }
            KeyQ => self.home(),
            KeyH if !self.profile.gauges.is_empty() => self.measuring = !self.measuring,
            _ => {}
        }
    }

    pub(super) fn tick(
        &mut self,
        service: &mut Service,
        keys: &BTreeSet<KeyCode>,
        orbit: f32,
        scale: f32,
    ) -> Result<()> {
        use KeyCode::*;
        let axis = |a, b| f32::from(keys.contains(&a) as u8) - f32::from(keys.contains(&b) as u8);
        let drive = Vec2::new(axis(KeyD, KeyA), axis(KeyS, KeyW));
        let width = axis(ArrowRight, ArrowLeft);
        let depth = axis(ArrowUp, ArrowDown);
        let cut = keys.contains(&Space);
        let raise = keys.contains(&KeyE);
        if drive != Vec2::ZERO || width != 0. || depth != 0. || cut || raise {
            self.waypoint = None;
        }
        let g = &service.engine.simulation.earthwork.grids[self.site];
        let dt = scale * FIXED_DT;
        let auto = self.waypoint.is_some();
        if let Some(i) = self.waypoint {
            let target = Vec2::from(self.profile.route[i]);
            let delta = target - self.position;
            let step = 4.5 * dt;
            if delta.length() <= step {
                self.position = target;
                self.waypoint = (i + 1 < self.profile.route.len()).then_some(i + 1);
            } else {
                self.position += delta.normalize() * step;
            }
        } else {
            self.position += Vec2::from_angle(orbit).rotate(drive.normalize_or_zero()) * (7.5 * dt);
            self.radius = (self.radius + width * 2.0 * dt).clamp(1., 6.);
            self.bed = (self.bed + depth * 2.5 * dt).clamp(g.origin.y, self.profile.crest);
        }
        let origin = Vec2::new(g.origin.x, g.origin.z);
        let extent = Vec2::new(g.nx as f32, g.nz as f32) * g.cell;
        let margin = Vec2::splat(g.cell * 0.5);
        self.position = self
            .position
            .clamp(origin + margin, origin + extent - margin);
        // Stay above the banks when the bed drops away.
        let mut high = self.profile.crest.max(surface(g, self.position));
        for offset in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
            high = high.max(surface(g, self.position + offset * 2.));
        }
        self.altitude = (self.altitude + (high + 3. - self.altitude) * 0.09).max(high + 1.5);
        self.beam = match (auto || cut, raise) {
            (true, false) => Beam::Cut,
            (false, true) => Beam::Raise,
            _ => {
                self.stop();
                return Ok(());
            }
        };

        // Overlap stamps by much more than a cell. While stationary, only
        // refresh periodically to pick up material settling into the cut.
        let height = if self.beam == Beam::Raise {
            self.profile.crest
        } else {
            self.bed
        };
        self.elapsed += FIXED_DT;
        if let Some((p, r, h, mode)) = self.last_stamp
            && mode == self.beam
            && self.elapsed < 0.15
            && p.distance(self.position) < (g.cell * 0.5).min(self.radius * 0.2)
            && (r - self.radius).abs() < 0.05
            && (h - height).abs() < 0.05
            && !(auto && self.waypoint.is_none())
        {
            return Ok(());
        }
        let stamp = (self.position, self.radius, height, self.beam);
        let site = Some(self.profile.site.clone());
        let cylinder = |offset: f32| e::Shape::Cylinder {
            centre: [self.position.x, height + offset, self.position.y],
            radius: self.radius,
            half_height: offset.abs(),
        };
        let action = if self.beam == Beam::Raise {
            e::Action::Fill {
                site,
                shape: cylinder(-1.),
                material: self.profile.material.clone(),
            }
        } else {
            e::Action::Dig {
                site,
                shape: cylinder(100.),
                strength: 1.,
            }
        };
        service.execute(
            Command::Earthwork {
                operation: Box::new(e::Operation::Act {
                    actions: vec![action],
                }),
            }
            .into(),
        )?;
        self.last_stamp = Some(stamp);
        self.elapsed = 0.;
        Ok(())
    }

    pub(super) fn camera(&self, frame: &mut RenderFrame, pilot: &Pilot) {
        let (tilt, range) = match pilot.view {
            1 => (1.34, 33.),
            2 => (0.38, 13.),
            _ => (0.76, 20.),
        };
        let tilt = (tilt + pilot.pitch).clamp(0.22, 1.48);
        let (s, c) = pilot.orbit.sin_cos();
        let direction = Vec3::new(-s * tilt.cos(), tilt.sin(), c * tilt.cos());
        let focus = Vec3::new(self.position.x, self.altitude - 2.8, self.position.y);
        frame.camera.position = (focus + direction * (range * pilot.zoom).max(10.)).to_array();
        frame.camera.target = focus.to_array();
        frame.camera.fov_degrees = 52.;
        if !self.profile.cutaway.is_empty() {
            frame.meshes.camera_cutaway.extend(
                frame
                    .meshes
                    .source
                    .assets
                    .iter()
                    .map(|a| self.profile.cutaway.contains(&a.id)),
            );
        }
    }

    pub(super) fn title(&self, service: &Service, status: &str, metrics: &str) -> String {
        if self.measuring {
            let g = &service.engine.simulation.earthwork.grids[self.site];
            let p = Vec3::new(self.position.x, 0., self.position.y);
            let local = e::water::at(g, p).map_or_else(
                || "seco".to_string(),
                |(top, bed, flow)| {
                    format!(
                        "prof. {:.2} m   nível {top:.2} m   corrente {:.2} m/s",
                        top - bed,
                        flow.length()
                    )
                },
            );
            let mut gauges = String::new();
            for gauge in &self.profile.gauges {
                if let Ok(rate) = gauge.rate(g) {
                    use std::fmt::Write;
                    let _ = write!(gauges, "   {} {rate:+.2} m³/s", gauge.name);
                }
            }
            return format!("Íris  ·  {status}   H controles   {local}  | {gauges}  |  {metrics}");
        }
        let hint = if self.profile.gauges.is_empty() {
            ""
        } else {
            "H água   "
        };
        let mode = if self.waypoint.is_some() {
            "B cancelar desvio"
        } else if self.profile.route.is_empty() {
            ""
        } else {
            "B desvio"
        };
        format!(
            "Íris  ·  {status}   WASD voar   Espaço cavar   E aterrar   {mode}   {hint}↑↓ fundo {:.2} m   ←→ largura {:.1} m   Q origem   V trocar   Tab câmera   |  {metrics}",
            self.bed,
            self.radius * 2.
        )
    }
}
