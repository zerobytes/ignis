//! Surface adapter for the shared precipitation sample. The simulation moves
//! the local frame every tick. Rendering, including paused redraws, is read-only.
use super::{residency::Anchor, runtime::World, wet::Exposure};
use crate::model::{Result, invalid};
use crate::{particles, weather, wind::CompiledField};
use glam::DVec3;

pub(super) struct State {
    settings: weather::Control,
    motion: weather::Motion,
    patch: Option<Box<super::wet::Patch>>,
}

impl State {
    pub(super) fn new(settings: weather::Control) -> Self {
        Self {
            settings,
            motion: Default::default(),
            patch: None,
        }
    }
}

impl World {
    pub(crate) fn align_surface_shadow(&self, light: &mut crate::model::Light) {
        if let Some(state) = &self.precipitation
            && state.settings.event.surfaces.enabled
            && let Some(patch) = &state.patch
        {
            patch.align_shadow(self.anchor, light);
        }
    }

    pub(crate) fn precipitation_environment(&self) -> Result<&super::environment::State> {
        self.environment
            .as_deref()
            .filter(|e| e.config.wind.is_some())
            .ok_or_else(|| invalid("Surface precipitation requires an environment wind frame"))
    }

    pub(crate) fn control_precipitation(
        &mut self,
        settings: Option<weather::Control>,
    ) -> Result<()> {
        let env = self.precipitation_environment()?;
        let settings = settings.or_else(|| env.config.visual_precipitation.map(Into::into));
        if let Some(settings) = settings {
            settings.event.validate()?;
            // Retarget without discarding wind integration or moving the distribution.
            if let Some(state) = &mut self.precipitation {
                if let Some(patch) = &mut state.patch {
                    patch.select(&settings.event.surfaces);
                }
                state.settings = settings;
            } else {
                self.precipitation = Some(State::new(settings));
            }
        } else {
            self.precipitation = None;
        }
        Ok(())
    }

    /// Humidity describes the air even between showers or with particles muted.
    pub(crate) fn humidity_extinction_per_m(&self) -> f32 {
        self.precipitation.as_ref().map_or(0., |state| {
            state.settings.event.humidity_extinction_per_m() as f32
        })
    }

    pub(crate) fn precipitation_at(&self, tick: u64) -> Option<weather::Reading> {
        let state = self.precipitation.as_ref()?;
        let settings = state.settings;
        let event = settings.event;
        let local_air_c = event.air(self.anchor.pose.altitude_meters);
        let active = settings.enabled && event.active(tick as f64 / 60.);
        Some(weather::Reading {
            settings,
            active,
            sample_count: if active { event.sample_count() } else { 0 },
            local_air_c,
            snow_fraction: event.solid(local_air_c),
            humidity_fade_1km: event.humidity_fade(1000.),
            wind_m_s: state.motion.wind.to_array(),
        })
    }

    pub(crate) fn advance_precipitation(
        &mut self,
        previous: Anchor,
        tick: u64,
        field: &CompiledField,
        body_radius: Option<f32>,
        grounded: bool,
    ) {
        let Some(state) = &mut self.precipitation else {
            return;
        };
        let Some(env) = &self.environment else { return };
        let motion = &mut state.motion;
        let event = &state.settings.event;
        let time = tick as f64 / 60.;
        // The player axes are parallel transported. Subtract only the actual
        // horizontal displacement, never camera rotation or intended motion.
        let delta = self.anchor.origin_in(previous);
        motion.drift[0] -= delta.x;
        motion.drift[1] -= delta.z;
        // Keep transport continuous while the event is muted. It can be
        // re-enabled at the current tick without replaying skipped steps.
        if tick.is_multiple_of(weather::STRIDE) {
            let Some(air) = env.wind_frame(self.anchor) else {
                return;
            };
            let point = air.origin + air.rotation * (DVec3::Y * event.fall_height_m);
            motion.wind =
                air.rotation.inverse() * field.sample(point, time - weather::BATCH_SECONDS * 0.5);
            weather::advect(&mut motion.drift, motion.wind);
            weather::advect(&mut motion.wind_travel, motion.wind);
            let settings = state.settings;
            let speed = motion.wind.x.hypot(motion.wind.z) as f32;
            if settings.event.surfaces.enabled {
                let mut patch = state
                    .patch
                    .take()
                    .unwrap_or_else(|| Box::new(super::wet::Patch::new(self.anchor)));
                patch.step(self, settings, tick, speed, Exposure::Batch, body_radius);
                self.precipitation.as_mut().unwrap().patch = Some(patch);
            }
        }
        if let Some(state) = &mut self.precipitation
            && state.settings.event.surfaces.enabled
            && let Some(patch) = &mut state.patch
        {
            patch.step_tracks(
                self.anchor,
                grounded && body_radius.is_some(),
                &state.settings.event.surfaces,
            );
            patch.step_waves(self.anchor, body_radius, &state.settings.event.surfaces);
        }
    }

    pub(crate) fn prime_wetness(&mut self, tick: u64, seconds: f32) -> Result<()> {
        self.expose_surface(tick, Exposure::Preview(seconds))
    }

    pub(crate) fn accumulate_precipitation(&mut self, tick: u64, seconds: f32) -> Result<()> {
        self.expose_surface(tick, Exposure::Accumulate(seconds))
    }

    fn expose_surface(&mut self, tick: u64, exposure: Exposure) -> Result<()> {
        let state = self
            .precipitation
            .as_mut()
            .ok_or_else(|| invalid("No surface precipitation"))?;
        let settings = state.settings;
        let new_patch = || Box::new(super::wet::Patch::new(self.anchor));
        let mut patch = match exposure {
            Exposure::Preview(seconds) => {
                if !weather::surface::Surfaces::LEAD.contains(&seconds) {
                    return Err(invalid("Exposure must be 0..86400 seconds"));
                }
                new_patch()
            }
            Exposure::Accumulate(seconds) => {
                if !weather::surface::Surfaces::LEAD.contains(&seconds) || seconds <= 0. {
                    return Err(invalid(
                        "Add more than 0 and at most 86400 seconds per interval",
                    ));
                }
                if !settings.event.surfaces.enabled
                    || !settings.enabled
                    || settings.event.intensity_at(tick as f64 / 60.) <= 0.
                {
                    return Err(invalid(
                        "Accumulation requires enabled surfaces and active rain or snow",
                    ));
                }
                state.patch.take().unwrap_or_else(new_patch)
            }
            Exposure::Batch => unreachable!("simulation batches use advance_precipitation"),
        };
        let wind = state.motion.wind;
        patch.step(
            self,
            settings,
            tick,
            wind.x.hypot(wind.z) as f32,
            exposure,
            None,
        );
        self.precipitation.as_mut().unwrap().patch = Some(patch);
        Ok(())
    }
    pub(crate) fn surface_wetness(&self, point: [f32; 3]) -> Option<super::SurfaceWetness> {
        let state = self.precipitation.as_ref()?;
        let settings = &state.settings.event.surfaces;
        if !settings.enabled {
            return None;
        }
        let mut reading = state
            .patch
            .as_ref()?
            .inspect(self.anchor, point, settings)?;
        if !state.settings.enabled {
            reading.rain_mm_h = 0.;
        }
        Some(reading)
    }
    pub(crate) fn grass_water(&self) -> Option<std::sync::Arc<super::wet::GrassWater>> {
        let state = self.precipitation.as_ref()?;
        let settings = &state.settings.event.surfaces;
        if !settings.enabled || !settings.puddles {
            return None;
        }
        state.patch.as_ref()?.grass_water()
    }

    pub(crate) fn grass_snow(&self) -> Option<std::sync::Arc<super::wet::SnowField>> {
        let state = self.precipitation.as_ref()?;
        let settings = &state.settings.event.surfaces;
        if !settings.enabled {
            return None;
        }
        state
            .patch
            .as_ref()?
            .snow_field(self.anchor, settings)
            .map(std::sync::Arc::new)
    }

    pub(crate) fn draw_surface_water(&self, out: &mut Vec<crate::render_earthwork::Chunk>, perennial: &mut Vec<super::hydrography::Draw>) {
        let patch = self.precipitation.as_ref()
            .filter(|state| state.settings.event.surfaces.enabled)
            .and_then(|state| state.patch.as_deref());
        self.draw_hydrography(patch, perennial);
        if let Some(state) = &self.precipitation
            && state.settings.event.surfaces.enabled
            && let Some(patch) = &state.patch
        {
            patch.draw_water(self.anchor, out);
        }
    }

    pub(crate) fn snow_tracks(&self) -> Vec<std::sync::Arc<Vec<[u16; 4]>>> {
        self.precipitation.as_ref()
            .filter(|s| s.settings.event.surfaces.enabled)
            .and_then(|s| s.patch.as_ref())
            .map_or_else(Vec::new, |patch| patch.track_samples())
    }

    pub(crate) fn contact_waves(&self, particles: &mut particles::Frame) -> Option<std::sync::Arc<Vec<[u16; 4]>>> {
        if let Some(boat) = &self.boat {
            return boat.waves.samples().map(std::sync::Arc::new);
        }
        let state = self.precipitation.as_ref().filter(|s| s.settings.event.surfaces.enabled)?;
        let patch = state.patch.as_ref()?;
        patch.spray(self.anchor, particles);
        patch.wave_samples().map(std::sync::Arc::new)
    }

    pub(crate) fn water_frame(
        &self,
        tick: u64,
        snow: [f32; 3],
    ) -> Option<std::sync::Arc<super::wet::Gpu>> {
        let state = self.precipitation.as_ref();
        let settings = state.map(|s| s.settings.event.surfaces).unwrap_or_default();
        let Some((state, patch)) = state.filter(|_| settings.enabled)
            .and_then(|s| Some((s, s.patch.as_ref()?))) else {
            return self.sampler.hydro.as_ref().map(|_| {
                let mut gpu = super::wet::Gpu::perennial(tick, &settings);
                self.configure_water(&mut gpu);
                std::sync::Arc::new(gpu)
            });
        };
        let mut gpu = patch.gpu(self.anchor, &settings, tick);
        self.configure_water(&mut gpu);
        gpu.snow_color[..3].copy_from_slice(&snow);
        gpu.wave_light[0] = state.motion.wind.x as f32;
        gpu.wave_light[1] = state.motion.wind.z as f32;
        if !state.settings.enabled {
            gpu.water[2] = 0.;
        }
        Some(std::sync::Arc::new(gpu))
    }

    pub(crate) fn draw_precipitation(
        &self,
        lighting: &weather::LightingReading,
        tick: u64,
        camera: &crate::model::Camera,
        frame: &mut particles::Frame,
    ) {
        let Some(state) = &self.precipitation else {
            return;
        };
        if !state.settings.enabled {
            return;
        }
        let mut motion = state.motion;
        let event = &state.settings.event;
        motion.altitude = self.anchor.pose.altitude_meters;
        let fraction = event.solid(event.air(motion.altitude));
        motion.uniform_snow = Some(fraction);
        let contacts = state
            .patch
            .as_deref()
            .filter(|_| event.surfaces.enabled)
            .map(|patch| super::wet::Contacts {
                patch,
                current: self.anchor,
                settings: &event.surfaces,
            });
        weather::draw(
            event,
            weather::WeatherView {
                lighting,
                tick,
                camera,
            },
            motion,
            frame,
            contacts
                .as_ref()
                .map(|c| c as &dyn weather::surface::Receiver),
            |_, _, p| Some((p < fraction, None)),
        );
    }
}

impl World {
    // Same field frame as water_frame, without packing the entire GPU film per tick.
    pub(super) fn pond_frame(&self) -> (Anchor, glam::Vec2, f32) {
        let state = self.precipitation.as_ref();
        let settings = state.map(|s| s.settings.event.surfaces).unwrap_or_default();
        if let Some(s) = state.filter(|_| settings.enabled) && let Some(patch) = &s.patch {
            let air = glam::Vec2::new(s.motion.wind.x as f32, s.motion.wind.z as f32);
            return (patch.anchor, air / air.length().max(2.), settings.waves.wind);
        }
        (self.anchor, glam::Vec2::ZERO, settings.waves.wind)
    }
}
