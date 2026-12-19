//! Pressure history for both the detailed rods and the render grid.
//! Streamlining limits drag in a gale. A sustained load has unit DC gain.
use glam::Vec3;

pub(crate) fn drag(v: Vec3) -> Vec3 {
    let speed = v.length();
    v * (speed / (1. + speed * speed / 1200.))
}

/// A positive relaxation kernel cannot drive an unloaded stem past vertical.
/// Thin wood follows pressure faster. Only a loss of pressure in the same
/// direction uses the long return time, so a real reversal still turns it.
pub(crate) fn follow(load: &mut Vec3, target: Vec3, dt: f32, fast: f32) {
    let projection = load.dot(target);
    let releasing = projection >= 0. && projection < load.length_squared();
    let seconds = if releasing {
        2.7 - 1.2 * fast
    } else {
        0.55 - 0.37 * fast
    };
    *load += (target - *load) * (1. - (-dt / seconds).exp());
    if load.length_squared() < 1e-12 {
        *load = Vec3::ZERO;
    }
}
