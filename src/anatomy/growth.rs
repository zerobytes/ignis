//! Transverse rest-shape editing for an authored muscle belly.
use super::*;
use crate::{
    engine::Engine,
    extensions::{self, CommandKind},
};
use serde_json::{Value, json};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MuscleGrowth {
    /// Rest vertices and ordered centreline in the same local units.
    pub positions: Vec<[f32; 3]>,
    pub path: Vec<[f32; 3]>,
    /// Peak transverse scale. One preserves the source.
    pub scale: f32,
    /// Location of maximum expansion along the path, from 0.1 to 0.9.
    pub peak: f32,
    /// Fraction of path protected at each end, from zero to 0.25.
    pub attachment: f32,
    /// Optional mobility per vertex. Zero fixes a point to its rest position.
    #[serde(default)]
    pub mobility: Vec<f32>,
    /// For sheet muscles restrict growth to this transverse direction.
    pub thickness_axis: Option<[f32; 3]>,
    /// Extra transverse projection as a fraction of chord length per unit scale change.
    #[serde(default)]
    pub projection: [f32; 3],
    /// Broaden the belly around its peak without moving protected attachments.
    #[serde(default)]
    pub fullness: f32,
    /// Fraction of the mobile span at full expansion around the peak (0..=0.8).
    #[serde(default)]
    pub plateau: f32,
    /// Optional gain for centreline expansion alone (defaults to one).
    pub radial_gain: Option<f32>,
}

impl MuscleGrowth {
    /// Keep vertex order for the source indices, weights and material coordinates.
    pub fn deform(&self) -> Result<Vec<[f32; 3]>> {
        let n = self.positions.len();
        let gain = self.radial_gain.unwrap_or(1.);
        if !(1..=131072).contains(&n)
            || !(0.0..=1.).contains(&gain)
            || !(0.0..=0.8).contains(&self.plateau)
            || !(2..=64).contains(&self.path.len())
            || !(0.5..=2.).contains(&self.scale)
            || !(0.0..=1.).contains(&self.fullness)
            || !(0.0..=0.25).contains(&Vec3::from(self.projection).length())
            || !(0.1..=0.9).contains(&self.peak)
            || !(0.0..=0.25).contains(&self.attachment)
            || (!self.mobility.is_empty() && self.mobility.len() != n)
            || self.mobility.iter().any(|w| !(0.0..=1.).contains(w))
            || self
                .path
                .iter()
                .chain(&self.positions)
                .flatten()
                .any(|x| !(-1e6..=1e6).contains(x))
        {
            return Err(invalid(
                "Invalid muscle growth dimensions, controls or mobility",
            ));
        }
        // Slice transverse to the chord. Nearest-segment projection jumps
        // between tangents at a bend, tearing the displacement field.
        let origin = Vec3::from(self.path[0]);
        let chord = Vec3::from(self.path[self.path.len() - 1]) - origin;
        let length = chord.length();
        if length < 1e-7 || self.peak <= self.attachment || self.peak >= 1. - self.attachment {
            return Err(invalid("Invalid muscle span or protected peak"));
        }
        let tangent = chord / length;
        let axis = if let Some(a) = self.thickness_axis {
            let v = Vec3::from(a)
                .try_normalize()
                .ok_or_else(|| invalid("Invalid thickness axis"))?;
            let normal = v - tangent * v.dot(tangent);
            if normal.length_squared() < 1e-6 {
                return Err(invalid("Thickness axis parallel to path"));
            }
            Some(normal.normalize())
        } else {
            None
        };
        let stations: Vec<_> = self
            .path
            .iter()
            .map(|&p| {
                let rel = Vec3::from(p) - origin;
                (rel.dot(tangent) / length, rel)
            })
            .collect();
        if stations.windows(2).any(|w| w[1].0 - w[0].0 < 1e-6) {
            return Err(invalid("Muscle path must advance along its chord"));
        }
        // A broad muscle can expand away from its support rather than
        // equally into and out of the rib cage. Keep its axial extent fixed.
        let bias = Vec3::from(self.projection);
        let projection = (bias - tangent * bias.dot(tangent)) * length;
        let mut out = self.positions.clone();
        for (i, p) in out.iter_mut().enumerate() {
            let weight = self.mobility.get(i).copied().unwrap_or(1.);
            if weight == 0. || self.scale == 1. {
                continue;
            }
            let v = Vec3::from(*p);
            let rel = v - origin;
            let t = rel.dot(tangent) / length;
            let a = self.attachment;
            if t <= a || t >= 1. - a {
                continue;
            }
            let j = stations
                .partition_point(|s| s.0 < t)
                .min(stations.len() - 1);
            let (u, start) = stations[j - 1];
            let (end_t, end) = stations[j];
            let delta = rel - start.lerp(end, (t - u) / (end_t - u));
            let radial = delta - tangent * delta.dot(tangent);
            let direction = axis.map_or(radial, |n| n * radial.dot(n));
            let peak = self.peak;
            let x = if t < peak {
                (t - a) / (peak - a)
            } else {
                (1. - a - t) / (1. - a - peak)
            };
            // Shorten both ramps proportionally, preserving their zero end slopes.
            let x = (x / (1. - self.plateau)).min(1.);
            let falloff = x * x * (3. - 2. * x);
            let profile = falloff + self.fullness * falloff * (1. - falloff);
            let offset = (direction * gain + projection) * profile;
            *p = (v + offset * (weight * (self.scale - 1.))).into();
        }
        Ok(out)
    }
}
pub(super) struct Tool;
impl CommandKind for Tool {
    fn description(&self) -> &str {
        "Deform one muscle from rest along a centreline. Returns positions in source order, without scene changes."
    }
    fn schema(&self) -> Value {
        extensions::schema_of::<MuscleGrowth>()
    }
    fn execute(&self, _: &mut Engine, params: &Value) -> Result<Value> {
        let input: MuscleGrowth = extensions::parse(params, "anatomy.growth")?;
        Ok(json!({"positions":input.deform()?}))
    }
}
