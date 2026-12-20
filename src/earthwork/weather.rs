//! Local precipitation. One column owns each parcel until the hydraulic
//! solver accepts it. All stored depths are metres of liquid equivalent.
use super::{CHUNK, Document, Grid, Site, water};
use crate::model::{Result, invalid};
use glam::DVec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const VERSION: u32 = 164;
use crate::weather::{self, Motion, Precipitation, STRIDE, deposit};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Weather {
    /// Only this site receives the event. None selects the sole site.
    pub site: Option<String>,
    pub visual_only: bool,
    pub intensity_mm_h: f64,
    pub duration_s: f64,
    pub start_s: f64,
    pub air_c: f64,
    pub humidity: f64,
    /// Supply temperature and humidity to the existing local Mist pass.
    pub drive_mist: bool,
    /// Optional thin stationary soil layer. Unlisted materials are impervious.
    pub soils: Vec<Soil>,
    pub reference_y_m: f64,
    pub cooling_c_per_km: f64,
    pub surface_offset_c: f64,
    /// Change air temperature after the end of precipitation.
    pub after_c: Option<f64>,
    pub transition_s: f64,
    pub melt_mm_h_per_c: f64,
    pub snow_density_kg_m3: f64,
    /// Optional rectangle [min X, min Z, max X, max Z] at the emission plane.
    pub bounds: Option<[f64; 4]>,
    pub fall_height_m: f64,
    pub particles: u32,
    /// Circular canopy proxies, useful for imported trees and groves.
    pub canopies: Vec<Canopy>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Soil {
    pub material: String,
    pub capacity_mm: f64,
    pub infiltration_mm_h: f64,
    pub seepage_mm_h: f64,
}

/// A single stationary permeable layer, shared by authored sites and
/// generated terrain. Stored depths and exchanges are metres of water.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Reservoir {
    pub capacity_mm: f64,
    pub infiltration_mm_h: f64,
    pub seepage_mm_h: f64,
}

impl Default for Reservoir {
    fn default() -> Self {
        Self {
            capacity_mm: 60.,
            infiltration_mm_h: 12.,
            seepage_mm_h: 0.2,
        }
    }
}

impl Reservoir {
    pub(crate) fn valid(self) -> bool {
        (0. ..=1000.).contains(&self.capacity_mm)
            && (0. ..=1000.).contains(&self.infiltration_mm_h)
            && (0. ..=1000.).contains(&self.seepage_mm_h)
    }

    pub(crate) fn exchange(self, held: &mut f64, available: f64, dt: f64) -> f64 {
        let capacity = self.capacity_mm * 0.001;
        let seep = (*held - capacity)
            .max(self.seepage_mm_h * dt / 3_600_000.)
            .min(*held);
        *held -= seep;
        let uptake = available
            .min(self.infiltration_mm_h * dt / 3_600_000.)
            .min((capacity - *held).max(0.));
        *held += uptake;
        available - uptake + seep
    }
}

pub(crate) fn intercept(
    held: &mut f64,
    input: f64,
    fraction: f64,
    capacity: f64,
    drip: f64,
) -> f64 {
    let release = held.min(drip);
    *held -= release;
    let caught = (input * fraction).min((capacity - *held).max(0.));
    *held += caught;
    release - caught
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Canopy {
    pub centre: [f64; 2],
    pub radius_m: f64,
    pub interception: f64,
    pub capacity_mm: f64,
    pub drip_mm_h: f64,
}

impl Default for Weather {
    fn default() -> Self {
        let event = Precipitation::default();
        Self {
            site: None,
            visual_only: false,
            intensity_mm_h: event.intensity_mm_h,
            duration_s: event.duration_s,
            start_s: event.start_s,
            air_c: event.air_c,
            humidity: event.humidity,
            drive_mist: false,
            soils: Vec::new(),
            reference_y_m: event.reference_y_m,
            cooling_c_per_km: event.cooling_c_per_km,
            surface_offset_c: 0.,
            after_c: None,
            transition_s: 60.,
            melt_mm_h_per_c: 1.,
            snow_density_kg_m3: 100.,
            bounds: None,
            fall_height_m: event.fall_height_m,
            particles: event.particles,
            canopies: vec![],
        }
    }
}
impl Weather {
    // Keep the original Scene 164 document and save layout.
    pub(crate) fn precipitation(&self) -> Precipitation {
        Precipitation {
            intensity_mm_h: self.intensity_mm_h,
            duration_s: self.duration_s,
            start_s: self.start_s,
            air_c: self.air_c,
            humidity: self.humidity,
            humidity_haze_1km: 0.,
            humidity_exponent: 3.,
            surfaces: Default::default(),
            reference_y_m: self.reference_y_m,
            cooling_c_per_km: self.cooling_c_per_km,
            fall_height_m: self.fall_height_m,
            particles: self.particles,
        }
    }

    pub(super) fn validate(&self, d: &Document, version: u32) -> Result<()> {
        if version < VERSION
            || d.sites.is_empty()
            || match &self.site {
                Some(id) => d.site(id).is_none(),
                None => d.sites.len() != 1,
            }
        {
            return Err(invalid(
                "Weather requires scene164 and one unambiguous earthwork site",
            ));
        }
        if !self.visual_only && d.simulated_water().is_none() {
            return Err(invalid(
                "Simulated precipitation requires simulated Earthwork water",
            ));
        }
        for (i, soil) in self.soils.iter().enumerate() {
            if d.material(&soil.material).is_none()
                || self.soils[..i].iter().any(|a| a.material == soil.material)
                || !(0.01..=1000.).contains(&soil.capacity_mm)
                || !(0.0..=1000.).contains(&soil.infiltration_mm_h)
                || !(0.0..=1000.).contains(&soil.seepage_mm_h)
            {
                return Err(invalid(
                    "Weather soil needs a unique material, capacity and valid rates",
                ));
            }
        }
        if !self.soils.is_empty() && d.simulated_water().is_some_and(|w| w.evaporation_mm_h > 0.) {
            return Err(invalid(
                "Disable combined legacy evaporation/soaking before adding soil storage",
            ));
        }
        let temp = |v: f64| (-100.0..=100.).contains(&v);
        self.precipitation().validate()?;
        if !temp(self.surface_offset_c)
            || !self.after_c.is_none_or(temp)
            || !(0.0..=86400.).contains(&self.transition_s)
            || !(0.0..=100.).contains(&self.melt_mm_h_per_c)
            || !(20.0..=917.).contains(&self.snow_density_kg_m3)
            || self
                .bounds
                .is_some_and(|b| !(b.iter().all(|v| v.abs() <= 1e7) && b[0] < b[2] && b[1] < b[3]))
            || self.canopies.len() > 256
            || self.canopies.iter().any(|c| {
                !c.centre.iter().all(|v| v.abs() <= 1e7)
                    || !(0.01..=500.).contains(&c.radius_m)
                    || !(0.0..=1.).contains(&c.interception)
                    || !(0.0..=100.).contains(&c.capacity_mm)
                    || !(0.0..=1000.).contains(&c.drip_mm_h)
            })
        {
            return Err(invalid(
                "Invalid weather range, footprint, canopy or particle budget",
            ));
        }
        Ok(())
    }
    pub(crate) fn air(&self, t: f64, y: f64) -> f64 {
        let elapsed = t - (self.start_s + self.duration_s);
        let blend = if elapsed <= 0. {
            0.
        } else if self.transition_s == 0. {
            1.
        } else {
            (elapsed / self.transition_s).min(1.)
        };
        let mut event = self.precipitation();
        event.air_c += (self.after_c.unwrap_or(self.air_c) - self.air_c) * blend;
        event.air(y)
    }
    fn footprint(&self, wind: DVec3, solid: bool) -> Option<[f64; 4]> {
        self.bounds.map(|b| {
            let travel = self.fall_height_m / if solid { 1.5 } else { 8. };
            let dx = wind.x * travel;
            let dz = wind.z * travel;
            [b[0] + dx, b[1] + dz, b[2] + dx, b[3] + dz]
        })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct State {
    snow: Vec<f64>,
    carry: Vec<f64>,
    retained: Vec<f64>,
    soil: Vec<f64>,
    #[serde(skip)]
    profiles: Vec<Option<usize>>,
    rain_m3: f64,
    snowfall_m3: f64,
    melted_m3: f64,
    drip_m3: f64,
    supplied_m3: f64,
    wind: [f64; 3],
    drift: [f64; 2],
    #[serde(skip)]
    cover: Vec<u16>,
    shade: Vec<u8>,
    #[serde(skip)]
    dirty: Vec<bool>,
    #[serde(skip)]
    last_ms: f64,
}
impl State {
    pub(super) fn new(
        w: &Weather,
        d: &Document,
        site: &Site,
        n: usize,
        chunks: usize,
    ) -> Option<Self> {
        if w.site.as_ref().is_some_and(|id| id != &site.id) {
            return None;
        }
        let mut s = Self::default();
        if !w.visual_only {
            if !w.soils.is_empty() {
                s.soil = vec![0.; n];
                s.profiles = d
                    .materials
                    .iter()
                    .map(|m| w.soils.iter().position(|p| p.material == m.id))
                    .collect();
            }
            s.snow = vec![0.; n];
            s.carry = vec![0.; n];
            s.shade = vec![0; n];
            s.dirty = vec![false; chunks];
            if !w.canopies.is_empty() {
                s.retained = vec![0.; n];
                s.cover = vec![0; n];
                let nx = site.cells[0] as usize;
                for (i, c) in w.canopies.iter().enumerate() {
                    let cell = site.cell_size as f64;
                    let x = (c.centre[0] - site.origin[0] as f64) / cell;
                    let z = (c.centre[1] - site.origin[2] as f64) / cell;
                    let r = c.radius_m / cell;
                    for k in ((z - r) as usize)..((z + r).ceil() as usize).min(n / nx) {
                        for j in ((x - r) as usize)..((x + r).ceil() as usize).min(nx) {
                            if (j as f64 + 0.5 - x).powi(2) + (k as f64 + 0.5 - z).powi(2) <= r * r
                            {
                                s.cover[k * nx + j] = i as u16 + 1;
                            }
                        }
                    }
                }
            }
        }
        Some(s)
    }

    pub(super) fn restore(&mut self, mut saved: Self) -> Result<()> {
        let ok =
            |v: &[f64], len: usize| v.len() == len && v.iter().all(|x| (0.0..=100.).contains(x));
        if !ok(&saved.snow, self.snow.len())
            || !ok(&saved.retained, self.retained.len())
            || !ok(&saved.soil, self.soil.len())
            || !ok(&saved.carry, self.carry.len())
            || ![
                saved.rain_m3,
                saved.snowfall_m3,
                saved.melted_m3,
                saved.drip_m3,
                saved.supplied_m3,
            ]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.)
            || !saved.wind.iter().chain(&saved.drift).all(|v| v.is_finite())
        {
            return Err(invalid("Invalid Earthwork weather snapshot"));
        }
        saved.profiles = std::mem::take(&mut self.profiles);
        saved.cover = std::mem::take(&mut self.cover);
        if saved.shade.len() != self.shade.len() {
            return Err(invalid("Invalid weather coverage length"));
        }
        saved.dirty = std::mem::take(&mut self.dirty);
        *self = saved;
        Ok(())
    }
    pub(crate) fn storage(&self, cell: f32) -> [f64; 4] {
        [&self.snow, &self.retained, &self.carry, &self.soil]
            .map(|v| v.iter().sum::<f64>() * f64::from(cell).powi(2))
    }
    pub(crate) fn inspect(&self, cell: f32) -> Value {
        let [snow, canopy, pending, soil] = self.storage(cell);
        json!({"rain_m3":self.rain_m3,"snowfall_swe_m3":self.snowfall_m3,"melted_m3":self.melted_m3,
            "snow_swe_m3":snow,"canopy_m3":canopy,"drip_m3":self.drip_m3,"pending_m3":pending,"soil_m3":soil,
            "to_water_m3":self.supplied_m3,"residual_m3":self.rain_m3+self.snowfall_m3-snow-canopy-pending-soil-self.supplied_m3,
            "wind_m_s":self.wind,"last_batch_ms":self.last_ms})
    }
    /// Only a permeable top layer with a real reservoir has a saturation.
    pub(crate) fn soil_saturation(&self, w: &Weather, c: usize, material: u8) -> Option<f64> {
        let profile = self.profiles.get(usize::from(material))?.as_ref()?;
        Some((self.soil.get(c)? * 1000. / w.soils[*profile].capacity_mm).clamp(0., 1.))
    }

    pub(crate) fn sample(&self, w: &Weather, t: u64, g: &Grid, c: usize) -> Value {
        let seconds = t as f64 / 60.;
        let air = w.air(seconds, (g.origin.y + g.columns[c].height) as f64);
        let swe = self.snow.get(c).copied().unwrap_or_default();
        json!({"air_c":air,"surface_c":air+w.surface_offset_c,"humidity":w.humidity,
            "solid_fraction":w.precipitation().solid(air),"snow_swe_mm":swe*1000.,"snow_depth_m":deposit::depth(swe,w.snow_density_kg_m3),
            "soil_mm":self.soil.get(c).copied().unwrap_or_default()*1000.,
            "canopy_mm":self.retained.get(c).copied().unwrap_or_default()*1000.,
            "pending_mm":self.carry.get(c).copied().unwrap_or_default()*1000.})
    }
    pub(crate) fn take_dirty(&mut self) -> impl Iterator<Item = usize> + '_ {
        self.dirty
            .iter_mut()
            .enumerate()
            .filter_map(|(i, v)| std::mem::take(v).then_some(i))
    }
    pub(super) fn tint(&self, c: usize, color: &mut [f32; 3]) {
        if let Some(&v) = self.shade.get(c) {
            let wet = 1. - (v & 15) as f32 * 0.025;
            let snow = (v >> 4) as f32 / 15.;
            for (x, white) in color.iter_mut().zip([0.74, 0.84, 0.95]) {
                *x = *x * wet * (1. - snow) + white * snow;
            }
        }
    }
}

fn coverage(bounds: Option<[f64; 4]>, x: f64, z: f64, cell: f64) -> f64 {
    bounds.map_or(1., |b| {
        (((x + cell).min(b[2]) - x.max(b[0])).max(0.)
            * ((z + cell).min(b[3]) - z.max(b[1])).max(0.)
            / (cell * cell))
            .min(1.)
    })
}

pub(crate) fn step(
    g: &mut Grid,
    w: &Weather,
    tick: u64,
    field: &crate::wind::CompiledField,
    evaporates: bool,
) {
    let Some(s) = &mut g.weather else { return };
    let end = tick + 1;
    if !end.is_multiple_of(STRIDE) {
        return;
    }
    let t = end as f64 / 60.;
    let dt = weather::BATCH_SECONDS;
    let seconds = deposit::active_seconds(w.start_s, w.duration_s, t, dt);
    let started = std::time::Instant::now();
    let cell = g.cell as f64;
    let area = cell * cell;
    let mid = g.origin.as_dvec3()
        + DVec3::new(
            g.nx as f64 * cell * 0.5,
            w.fall_height_m,
            g.nz as f64 * cell * 0.5,
        );
    let wind = field.sample(mid, t - dt * 0.5);
    s.wind = wind.to_array();
    weather::advect(&mut s.drift, wind);
    if w.visual_only || t <= w.start_s {
        return;
    }
    let rain = w.footprint(wind, false);
    let snow = w.footprint(wind, true);
    let event = w.precipitation();
    let depth = w.intensity_mm_h * seconds / 3_600_000.;
    let mut supplied = 0.;
    for (c, col) in g.columns.iter().enumerate() {
        let i = c % g.nx;
        let k = c / g.nx;
        let x = g.origin.x as f64 + i as f64 * cell;
        let z = g.origin.z as f64 + k as f64 * cell;
        let y = (g.origin.y + col.height) as f64;
        let fraction = event.solid(event.air(y));
        let mut liquid = depth * (1. - fraction) * coverage(rain, x, z, cell);
        let solid = depth * fraction * coverage(snow, x, z, cell);
        s.rain_m3 += liquid * area;
        s.snowfall_m3 += solid * area;
        if let Some(&id) = s.cover.get(c)
            && id != 0
        {
            let tree = &w.canopies[id as usize - 1];
            let drip = s.retained[c].min(tree.drip_mm_h * dt / 3_600_000.);
            liquid += intercept(
                &mut s.retained[c],
                liquid,
                tree.interception,
                tree.capacity_mm * 0.001,
                drip,
            );
            s.drip_m3 += drip * area;
        }
        if s.snow[c] > 0. || solid > 0. {
            let surface = w.air(t - dt * 0.5, y) + w.surface_offset_c;
            let budget = deposit::melt_budget(surface, w.melt_mm_h_per_c, dt);
            let melt = deposit::advance(&mut s.snow[c], solid, budget);
            s.melted_m3 += melt * area;
            liquid += melt;
        }
        if let Some(held) = s.soil.get_mut(c) {
            // Seepage returns to surface water. Removal of a permeable
            // layer releases excess here, never into the grain inventory twice.
            let soil = col
                .layers
                .last()
                .and_then(|l| s.profiles[l.material as usize])
                .map(|i| &w.soils[i]);
            let profile = Reservoir {
                capacity_mm: soil.map_or(0., |p| p.capacity_mm),
                infiltration_mm_h: if g.water.depth[c] <= water::WET {
                    soil.map_or(0., |p| p.infiltration_mm_h)
                } else {
                    0.
                },
                seepage_mm_h: soil.map_or(0., |p| p.seepage_mm_h),
            };
            liquid = profile.exchange(held, liquid, dt);
        }
        let chunk = (k / CHUNK) * g.chunks_x + i / CHUNK;
        let mut d = g.water.depth[c];
        let available = s.carry[c] + liquid;
        if available > 0. {
            // Round down. Never borrow from the next batch, even in deep water.
            let before = d as f64;
            d = (before + available) as f32;
            if d as f64 - before > available {
                d = d.next_down();
            }
            let accepted = d as f64 - before;
            s.carry[c] = available - accepted;
            if accepted > 0. {
                supplied += accepted * area;
                g.water.depth[c] = d;
                g.water.changed[chunk] = true;
                g.water.wet[chunk] |= d > water::WET || evaporates;
            }
        }
        // Only invalidate render data at visible changes. Physics colliders
        // are unchanged by wetness and cosmetic snow.
        let shade = ((deposit::depth(s.snow[c], w.snow_density_kg_m3) * 750.).min(15.) as u8) << 4
            | ((d + s.soil.get(c).copied().unwrap_or_default() as f32) * 15000.).min(15.) as u8;
        if shade != s.shade[c] {
            s.shade[c] = shade;
            s.dirty[chunk] = true;
        }
    }
    s.supplied_m3 += supplied;
    if let Some(b) = &mut g.water.balance {
        b.sources_m3 += supplied;
    }
    s.last_ms = started.elapsed().as_secs_f64() * 1000.;
}

pub(crate) fn draw(
    g: &Grid,
    w: &Weather,
    lighting: &weather::LightingReading,
    tick: u64,
    camera: &crate::model::Camera,
    frame: &mut crate::particles::Frame,
) {
    let Some(s) = g.weather.as_ref() else { return };
    let wind = DVec3::from(s.wind);
    let rain = w.footprint(wind, false);
    let snow = w.footprint(wind, true);
    let event = w.precipitation();
    let motion = Motion {
        wind,
        drift: s.drift,
        wind_travel: s.drift,
        uniform_snow: None,
        altitude: 0.,
    };
    let view = weather::WeatherView { lighting, tick, camera };
    weather::draw(&event, view, motion, frame, None, |x, z, p| {
        let c = g.column_at(x as f32, z as f32)?;
        let ground = (g.origin.y + g.columns[c].height) as f64;
        let solid = p < event.solid(event.air(ground));
        if let Some(b) = if solid { snow } else { rain }
            && (x < b[0] || z < b[1] || x >= b[2] || z >= b[3])
        {
            return None;
        }
        let water = g.water.depth.get(c).copied().unwrap_or_default() as f64;
        Some((solid, Some(ground + water)))
    });
}
