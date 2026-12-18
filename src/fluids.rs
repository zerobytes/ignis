//! Shared wet and dry column operations. All body positions are in the
//! simulation's local metres. Consumers choose their own spatial frame.
use glam::{Vec2, Vec3};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct BodySample {
    pub id: String,
    pub instance: Option<crate::identity::Reference>,
    pub center: Vec3,
    pub velocity: Vec3,
    pub half: Vec3,
    pub player: bool,
    pub walker: bool,
}
impl BodySample {
    pub fn radius(&self) -> f32 {
        self.half.x.max(self.half.z)
    }
    pub fn foot(&self) -> f32 {
        self.center.y - self.half.y
    }
    /// A column occupied by the body contributes pressure, never inventory.
    pub fn obstruction(&self, xz: Vec2, ground: f32, depth: f32, cell: f32) -> f32 {
        let r = self.radius();
        let d = xz.distance(Vec2::new(self.center.x, self.center.z));
        let fraction = ((r - d) / cell + 0.5).clamp(0., 1.) * (2. * r / cell).min(1.).powi(2);
        let span = (ground + depth).min(self.center.y + self.half.y) - ground.max(self.foot());
        span.max(0.) * fraction
    }
}

/// Flux in m³/s. Share one limiter across all outgoing faces, including
/// open boundaries. A stationary film can be reserved by the caller.
#[inline]
pub(crate) fn limit(out: &mut [f32; 4], dt: f32, held: f32) {
    let total = (out[0] + out[1] + out[2] + out[3]) * dt;
    if total > held {
        let factor = held / total;
        for q in out {
            *q *= factor;
        }
    }
}
#[inline]
pub(crate) fn pipe(previous: f32, damping: f32, acceleration: f32, head: f32) -> f32 {
    (previous * damping + acceleration * head).max(0.)
}
