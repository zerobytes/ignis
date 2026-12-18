//! Unilateral, frictionless contact. Each projection uses current barycentrics,
//! never a persistent attachment or the tangential velocity of the object.
use super::*;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sphere {
    /// Kinematic path in sample space over this phase. Start outside the solid.
    pub from_m: [f64; 3],
    pub to_m: [f64; 3],
    pub radius_m: f64,
}

impl Sphere {
    pub fn validate(&self, ticks: u32) -> Result<()> {
        let a = V::from(self.from_m);
        let b = V::from(self.to_m);
        if !(0.002..=0.15).contains(&self.radius_m)
            || a.length() > 10.
            || b.length() > 10.
            || a.distance(b) > self.radius_m * ticks as f64
        {
            return Err(invalid(
                "Contact sphere requires radius 2..150 mm, range 10 m, speed <= one radius/tick",
            ));
        }
        Ok(())
    }
}

/// Plane through the most distant rest point opposite the inward normal.
#[derive(Clone, Copy, Serialize)]
pub(super) struct Backing {
    pub normal: V,
    pub offset_m: f64,
}
impl Backing {
    pub fn tangent(normal: V, rest: &[V]) -> Self {
        Self {
            normal,
            offset_m: rest
                .iter()
                .map(|x| normal.dot(*x))
                .fold(f64::INFINITY, f64::min),
        }
    }
}

#[derive(Default, Serialize)]
pub(super) struct Reaction {
    pub last_tick_n: V,
    pub peak_tick_n: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ticks_n: Vec<V>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub press_centers_m: Vec<V>,
}

#[derive(Default)]
pub(super) struct Contacts {
    pub backing: u32,
    pub reaction: Reaction,
    pub sphere_correction: V,
    pub object: u32,
    pub walls: u32,
    pub residual: f64,
}

// Closest point on the triangular patch. Test the planar projection first,
// then the three finite edges, including the degenerate case.
fn closest(p: V, [a, b, c]: [V; 3]) -> ([f64; 3], V) {
    let u = b - a;
    let v = c - a;
    let n = u.cross(v);
    let d = n.length_squared();
    if d > 1e-28 {
        let s = (p - a).cross(v).dot(n) / d;
        let t = u.cross(p - a).dot(n) / d;
        if s >= 0. && t >= 0. && s + t <= 1. {
            return ([1. - s - t, s, t], a + u * s + v * t);
        }
    }
    let mut best = ([1., 0., 0.], a);
    for (i, j, x, y) in [(0, 1, a, b), (1, 2, b, c), (2, 0, c, a)] {
        let e = y - x;
        let t = ((p - x).dot(e) / e.length_squared().max(1e-30)).clamp(0., 1.);
        let q = x + e * t;
        if p.distance_squared(q) < p.distance_squared(best.1) {
            let mut bary = [0.; 3];
            bary[i] = 1. - t;
            bary[j] = t;
            best = (bary, q);
        }
    }
    best
}

pub(super) struct Contact<'a> {
    pub x: &'a mut [V],
    pub w: &'a [f64],
    pub sphere_correction: &'a mut V,
    pub press: Option<&'a mut press::Slider>,
}

impl Contact<'_> {
    pub fn project(
        &mut self,
        point: Option<usize>,
        p: V,
        r: f64,
        face: [usize; 3],
        measure: bool,
    ) -> Result<f64> {
        let p = if point.is_none() {
            self.press.as_ref().map_or(p, |s| s.center())
        } else {
            p
        };
        let tri = face.map(|i| self.x[i]);
        let [a, b, c] = tri;
        if p.cmplt(a.min(b).min(c) - r).any() || p.cmpgt(a.max(b).max(c) + r).any() {
            return Ok(0.);
        }
        let (bary, q) = closest(p, tri);
        let len = p.distance(q);
        if len >= r {
            return Ok(0.);
        }
        if measure {
            return Ok(r - len);
        }
        let wp = point.map_or(0., |i| self.w[i]);
        let mut denom = wp;
        for (i, t) in face.into_iter().zip(bary) {
            denom += t * t * self.w[i];
        }
        if len < 1e-12 {
            return Err(invalid("Contact intersects a fixed or singular surface"));
        }
        let correction = if let Some(slider) = self.press.as_mut()
            && point.is_none()
        {
            let normal = (q - p) / len;
            normal * slider.resolve(normal, r - len, denom)?
        } else {
            if denom < 1e-12 {
                return Err(invalid("Contact intersects a fixed surface"));
            }
            (q - p) * ((r - len) / (len * denom))
        };
        for (i, t) in face.into_iter().zip(bary) {
            self.x[i] += correction * (t * self.w[i]);
        }
        if let Some(i) = point {
            self.x[i] -= correction * wp;
        } else {
            // The opposite signed multiplier acts on the sphere.
            *self.sphere_correction -= correction;
        }
        Ok(r - len)
    }
}
