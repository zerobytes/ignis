//! Rock placement in continuous terrain. Aprons are anchored to actual cliff
//! toes. Background exposures follow the terrain and a shared regional field.
use super::{CELL_METERS, Source, surface_frame};
use crate::{
    meshes::Geometry,
    model::{Result, invalid},
    procedural_fields::random,
    world_space::Position,
};
use glam::Vec2;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Placement {
    /// Bedrock projecting through exposed shoulders.
    Outcrop,
    /// Sparse surface debris in pockets and shallow drainage.
    Colluvium,
    /// Debris at the foot of a cliff. Coarse fragments can run farther.
    Talus {
        reach_meters: f32,
        coarse: bool,
        background: f32,
    },
}

impl Placement {
    pub(super) fn validate(self) -> Result<()> {
        if let Self::Talus {
            reach_meters,
            background,
            ..
        } = self
            && (!(12. ..=180.).contains(&reach_meters) || !(0. ..=0.5).contains(&background))
        {
            return Err(invalid(
                "Talus reach must be 12..180 m and background 0..0.5",
            ));
        }
        Ok(())
    }
}

pub(super) struct Apron {
    pub(super) toe: Vec2,
    pub(super) outward: Vec2,
    pub(super) length_factor: f32,
}

pub(super) struct Candidate {
    pub(super) point: Vec2,
    pub(super) yaw: f32,
    pub(super) size: f64,
    pub(super) background_chance: f32,
    pub(super) is_apron: bool,
}

pub(super) fn candidate(placement: Option<Placement>, aprons: &[Apron], id: u64) -> Candidate {
    let sample = |salt| random(id ^ salt);
    let fallback = Candidate {
        point: Vec2::new(sample(0) as f32, sample(1) as f32) * CELL_METERS as f32,
        yaw: (sample(3) * std::f64::consts::TAU) as f32,
        size: sample(2),
        background_chance: 1.,
        is_apron: false,
    };
    let Some(Placement::Talus {
        reach_meters,
        coarse,
        background,
    }) = placement
    else {
        return fallback;
    };
    if aprons.is_empty() || sample(7) < f64::from(background) {
        let background_chance = if aprons.is_empty() { background } else { 0.52 };
        return Candidate {
            background_chance,
            ..fallback
        };
    }
    let apron = &aprons[(sample(8) * aprons.len() as f64) as usize];
    let along = if coarse {
        sample(9).sqrt()
    } else {
        sample(9).powf(1.45)
    } as f32;
    // Keep the entire lobe within the source tile. Shorten it as a whole
    // near a boundary instead of cutting a straight edge through the deposit.
    let lateral = apron.outward.perp().abs() * 0.30;
    let origin = apron.toe + apron.outward * 2.;
    let positive = (Vec2::splat(CELL_METERS as f32) - origin)
        / (apron.outward.max(Vec2::ZERO) + lateral).max(Vec2::splat(1e-5));
    let negative = origin / ((-apron.outward).max(Vec2::ZERO) + lateral).max(Vec2::splat(1e-5));
    let runout =
        (reach_meters * apron.length_factor).min(positive.min(negative).min_element().max(0.));
    if runout < 12. {
        return Candidate {
            background_chance: background,
            ..fallback
        };
    }
    let across = (sample(10) - sample(11)) as f32;
    let width = runout * (0.07 + 0.23 * along);
    let point = origin + apron.outward * (runout * along) + apron.outward.perp() * across * width;
    Candidate {
        point,
        yaw: apron.outward.x.atan2(apron.outward.y) + (sample(3) as f32 - 0.5) * 2.1,
        size: if coarse {
            sample(2) * 0.7 + f64::from(along) * 0.3
        } else {
            sample(2)
        },
        background_chance: 0.,
        is_apron: true,
    }
}

pub(super) fn acceptance(
    placement: Placement,
    source: &Source,
    position: Position,
    ground: &Geometry,
    candidate: &Candidate,
    height: f32,
    slope: f32,
) -> Result<f32> {
    if candidate.is_apron {
        return Ok(1.);
    }
    let p = candidate.point;
    let exposure = source
        .rock_exposure
        .as_ref()
        .ok_or_else(|| invalid("Missing rock exposure field"))?
        .sample(position)? as f32;
    let smooth = |a: f32, b: f32, value: f32| {
        let t = ((value - a) / (b - a)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    if matches!(placement, Placement::Outcrop) {
        return Ok(smooth(-0.09, 0.52, exposure) * (0.12 + 0.88 * smooth(0.05, 0.28, slope)));
    }
    let average = [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y]
        .into_iter()
        .map(|axis| {
            let q = (p + axis * 18.).clamp(Vec2::ZERO, Vec2::splat(CELL_METERS as f32));
            surface_frame(ground, q.x, q.y).0
        })
        .sum::<f32>()
        * 0.25;
    let trough = smooth(-0.24, 0.45, average - height);
    Ok(candidate.background_chance
        * smooth(-0.05, 0.48, exposure + 0.16 * trough)
        * (0.27 + 0.73 * trough))
}
