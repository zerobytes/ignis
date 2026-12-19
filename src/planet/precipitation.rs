//! Surface adapter for the shared precipitation sample. The simulation moves
//! the local frame every tick. Rendering, including paused redraws, is read-only.
use super::{residency::Anchor, runtime::World};
use crate::model::{Result, invalid};
use crate::{particles, weather, wind::CompiledField};
use glam::DVec3;

pub(super) struct State {
    settings: weather::Control,
    motion: weather::Motion,
}

impl State {
    pub(super) fn new(settings: weather::Control) -> Self {
        Self {
            settings,
            motion: Default::default(),
        }
    }
}

impl World {
    pub(crate) fn control_precipitation(
        &mut self,
        settings: Option<weather::Control>,
    ) -> Result<()> {
        let env = self
            .environment
            .as_ref()
            .filter(|e| e.config.wind.is_some())
            .ok_or_else(|| invalid("Surface precipitation requires an environment wind frame"))?;
        let settings = settings.or_else(|| env.config.visual_precipitation.map(Into::into));
        if let Some(settings) = settings {
            settings.event.validate()?;
            // Retarget without discarding wind integration or moving the distribution.
            if let Some(state) = &mut self.precipitation {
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
        }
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
        // The existing sprite depth test clips against the visible planetary
        // terrain and trees. No per-drop terrain queries or physical deposition.
        weather::draw(event, lighting, motion, tick, camera, frame, |_, _, p| {
            Some((p < fraction, None))
        });
    }
}
