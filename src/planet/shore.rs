//! Rolling shallow-water boundary between a forced lake and the resident ground.
//! Datum is the lake's resting surface. Only submerged cells communicate with
//! the incident spectrum. A beach can receive water only through its faces.
use super::{residency::Anchor, runtime::World, wet};
use crate::earthwork::water::{self, Water, regional::Level};
use glam::{IVec2, Vec2, Vec3, Vec3Swizzles};

const SIDE: usize = 64;
const DX: f32 = 0.5;
const DT: f32 = 1. / 60.;
const FLOOR: f32 = -4.;

fn ease(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy, Default)]
struct Cell {
    // Signed surface elevation relative to the still plane, in metres.
    eta: f32,
    weight: f32,
    rate: f32,
    flow: Vec2,
    gain: f32,
}

pub(super) struct Patch {
    anchor: Anchor,
    lake: u32,
    params: Water,
    level: Level,
    cells: Vec<Cell>,
    coast: bool,
    time_us: f32,
}

pub(super) struct Sample {
    pub weight: f32,
    pub eta: f32,
    pub gradient: Vec2,
    pub velocity: Vec3,
}

impl World {
    pub(crate) fn advance_shore(&mut self) {
        let lake = if let Some(s) = &self.swell {
            s.lake
        } else if self.boat.is_some()
            && let Some(map) = &self.sampler.hydro
        {
            map.lake_id(self.anchor.basis.y_axis)
        } else {
            0
        };
        if lake == 0 {
            self.shore = None;
            return;
        }
        let started = std::time::Instant::now();
        let old = self.shore.take().filter(|p| {
            p.lake == lake && self.anchor.origin_in(p.anchor).length_squared() < 256. * 256.
        });
        let anchor = old.as_ref().map_or(self.anchor, |p| p.anchor);
        let offset = self.anchor.origin_in(anchor).as_vec3().xz();
        let start = (offset / (DX * 4.)).round().as_ivec2() * 4 - IVec2::splat(SIDE as i32 / 2);
        let mut p = match old {
            Some(p) if p.level.start == start => p,
            other => Patch::build(self, anchor, start, lake, other.as_deref()),
        };
        if p.coast {
            p.step(self, offset);
        }
        p.time_us = started.elapsed().as_secs_f32() * 1e6;
        self.shore = Some(p);
    }
}

impl Patch {
    fn build(
        world: &World,
        anchor: Anchor,
        start: IVec2,
        lake: u32,
        old: Option<&Self>,
    ) -> Box<Self> {
        let params = Water {
            damping: 0.985,
            ..Water::default()
        };
        let mut level = Level::new(start, DX, SIDE, &params);
        let map = world.sampler.hydro.as_ref().expect("lake chart");
        let mut cells = vec![Cell::default(); SIDE * SIDE];
        let (heights, _) = wet::raster_bed(world, anchor, start.as_vec2() * DX, SIDE, DX);
        let mut coast = false;
        for (i, c) in cells.iter_mut().enumerate() {
            let pos = level.centre(i);
            let key = start + water::regional::xy(i, SIDE);
            if let Some((prev, j)) = old.and_then(|p| p.level.index(key).map(|j| (p, j))) {
                level.active[i] = prev.level.active[j];
                level.grid.columns[i].height = prev.level.grid.columns[j].height;
                level.inherit(i, &prev.level, j);
                *c = prev.cells[j];
            } else {
                let local = Vec3::new(pos.x, heights[i], pos.y);
                if !local.is_finite() {
                    level.active[i] = false;
                    continue;
                }
                let (u, bed) = anchor.unproject(local.as_dvec3());
                let (_, d, _, rim) = map.column(u, bed);
                level.active[i] = rim.lake == lake && d > -3. && rim.gain > 0.;
                if !level.active[i] {
                    continue;
                }
                let ground = (-d as f32).max(FLOOR);
                level.grid.columns[i].height = ground;
                level.grid.water.depth[i] = (-ground).max(0.);
                c.gain = rim.gain;
            }
            let bed = level.grid.columns[i].height;
            coast |= level.active[i] && bed > -2.6;
        }
        if let Some(p) = old {
            level.restore_flux(&p.level);
        }
        Box::new(Self {
            anchor,
            lake,
            params,
            level,
            cells,
            coast,
            time_us: 0.,
        })
    }

    fn step(&mut self, world: &World, offset: Vec2) {
        let field = world.swell.as_ref().map(|s| (s, s.frame(self.anchor)));
        let scale = field
            .as_ref()
            .map_or(0.45, |(s, _)| s.config.significant_height_m.clamp(0.45, 2.));
        let gravity = world.config.document.surface_gravity_mps2 as f32;
        let l = &mut self.level;
        for (i, c) in self.cells.iter_mut().enumerate() {
            if !l.active[i] {
                continue;
            }
            let rest = -l.grid.columns[i].height;
            let p = l.centre(i);
            let edge = ease((15.25 - (p - offset).abs().max_element()) / 5.);
            // Blend with open water offshore. No forcing in a dry column
            // or in the swash zone, even if the spectral crest is high.
            let offshore = ease((rest / scale - 0.38) / 1.05);
            c.weight = edge * (1. - offshore);
            if offshore > 0. {
                let incoming = field
                    .as_ref()
                    .map_or(0., |(s, bands)| s.sample(bands, p, rest, c.gain).0)
                    + world
                        .boat
                        .as_ref()
                        .map_or(0., |b| b.displacement(p - offset));
                let depth = &mut l.grid.water.depth[i];
                *depth += ((rest + incoming).max(0.) - *depth) * offshore;
            }
        }
        l.step_shore(&self.params, DT, gravity);
        for (i, c) in self.cells.iter_mut().enumerate() {
            if !l.active[i] {
                continue;
            }
            let d = l.grid.water.depth[i];
            let bed = l.grid.columns[i].height;
            // Give a dry corner negative clearance so interpolation clips
            // between cells. Never pull an exposed slope up to its dry tip.
            let eta = if d > water::WET {
                bed + d
            } else {
                (bed - 0.025).min(0.)
            };
            c.rate = ((eta - c.eta) / DT).clamp(-4., 4.);
            c.eta = eta;
            c.flow = if d > water::WET {
                l.velocity(i).clamp_length_max(6.)
            } else {
                Vec2::ZERO
            };
        }
    }

    fn origin(&self, anchor: Anchor) -> Vec2 {
        // Tangent bases are parallel transported. Re-anchor before the
        // separation reaches 256 m, as in the weather patch.
        self.level.centre(0) - anchor.origin_in(self.anchor).as_vec3().xz()
    }

    pub(super) fn sample(&self, anchor: Anchor, p: Vec2, lake: u32) -> Option<Sample> {
        if !self.coast || self.lake != lake {
            return None;
        }
        let q = (p - self.origin(anchor)) / DX;
        if q.min_element() < 0. || q.max_element() >= (SIDE - 1) as f32 {
            return None;
        }
        let i = q.y as usize * SIDE + q.x as usize;
        let [a, b, c, d] = [i, i + 1, i + SIDE, i + SIDE + 1].map(|k| self.cells[k]);
        let f = q.fract();
        let mix = |field: fn(Cell) -> f32| {
            let lo = field(a) * (1. - f.x) + field(b) * f.x;
            let hi = field(c) * (1. - f.x) + field(d) * f.x;
            lo * (1. - f.y) + hi * f.y
        };
        let weight = mix(|p| p.weight);
        if weight <= 0. {
            return None;
        }
        let slope = Vec2::new(
            (b.eta - a.eta) * (1. - f.y) + (d.eta - c.eta) * f.y,
            (c.eta - a.eta) * (1. - f.x) + (d.eta - b.eta) * f.x,
        ) / DX;
        Some(Sample {
            weight,
            eta: mix(|p| p.eta),
            gradient: slope,
            velocity: Vec3::new(mix(|p| p.flow.x), mix(|p| p.rate), mix(|p| p.flow.y)),
        })
    }

    pub(super) fn coverage(&self, anchor: Anchor, p: Vec2) -> Option<f32> {
        self.sample(anchor, p, self.lake).map(|s| s.weight)
    }

    pub(super) fn upload(&self, anchor: Anchor, gpu: &mut wet::Gpu) {
        if !self.coast {
            return;
        }
        let o = self.origin(anchor);
        gpu.shore = [o.x, o.y, DX, self.lake as f32];
        for (i, c) in self.cells.iter().enumerate() {
            let mm = (c.eta * 1000.).round().clamp(-32768., 32767.) as i32 + 32768;
            gpu.shore_cells[i / 4][i % 4] =
                mm as u32 | (((c.weight * 65535.).round() as u32) << 16);
        }
    }

    pub(super) fn inspect(&self) -> serde_json::Value {
        let mut moving = 0;
        let mut speed = 0_f32;
        let mut up = 0_f32;
        let mut down = 0_f32;
        let l = &self.level;
        for (i, c) in self.cells.iter().enumerate() {
            if !self.coast || c.weight < 0.5 || l.grid.water.depth[i] < 0.005 {
                continue;
            }
            speed = speed.max(c.flow.length());
            if c.flow.length() > 0.1 {
                moving += 1;
            }
            if l.grid.columns[i].height >= 0. {
                up = up.max(c.rate);
                down = down.min(c.rate);
            }
        }
        serde_json::json!({"lake":self.lake,"active":self.coast,"cell_m":DX,"side":SIDE,
            "moving_cells":moving,"max_speed_m_s":speed,"rise_m_s":up,"fall_m_s":down,"step_us":self.time_us})
    }
}
