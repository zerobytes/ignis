//! Reuse rest analysis across time steps and gameplay consumers.
use super::{Analysis, Evaluation, Geometry, Graph, Result, Settings, Vec3, gradients, invalid};
use serde::Serialize;

pub struct Surface<'a> {
    geometry: &'a Geometry,
    graph: &'a Graph,
    settings: Settings,
    analysis: Analysis,
}
#[derive(Serialize)]
pub struct Point {
    pub triangle: u32,
    pub barycentric: [f32; 3],
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub gradient: [f32; 3],
    pub weight: f32,
}
impl<'a> Surface<'a> {
    pub fn new(geometry: &'a Geometry, graph: &'a Graph, mut settings: Settings) -> Result<Self> {
        graph.validate()?;
        graph.check_mesh(geometry)?;
        if graph.source_domain {
            settings.align = false;
        }
        let analysis = crate::materials::adaptive::analyze(geometry, settings)?;
        Ok(Self {
            geometry,
            graph,
            settings,
            analysis,
        })
    }
    pub fn evaluate(&self, inputs: &[&[f32]]) -> Result<Evaluation> {
        for &values in inputs {
            self.check(values)?;
        }
        Ok(self.graph.resolve(
            self.geometry,
            &self.analysis,
            self.settings,
            [None; 2],
            inputs,
        ))
    }
    fn check(&self, x: &[f32]) -> Result<()> {
        if x.len() != self.geometry.positions.len() || x.iter().any(|v| !v.is_finite()) {
            return Err(invalid("Expected one finite field value per rest vertex"));
        }
        Ok(())
    }
    pub fn gradient(&self, x: &[f32]) -> Result<Vec<Vec3>> {
        self.check(x)?;
        Ok(gradients(self.geometry, x))
    }
    /// Advance an authored reservoir with fixed rates over dt seconds.
    /// Caller owns the history and chooses when to feed it back as an input.
    pub fn advance(
        &self,
        state: &mut [f32],
        exposure: &[f32],
        deposit: f32,
        loss: f32,
        dt: f32,
    ) -> Result<()> {
        self.check(state)?;
        self.check(exposure)?;
        if [deposit, loss, dt]
            .iter()
            .any(|&x| !x.is_finite() || x < 0.)
            || state.iter().any(|x| !(0. ..=1.).contains(x))
        {
            return Err(invalid(
                "Accumulation requires state in 0..1, nonnegative finite rates and time",
            ));
        }
        for (x, &e) in state.iter_mut().zip(exposure) {
            let add = deposit as f64 * e.clamp(0., 1.) as f64;
            let rate = add + loss as f64;
            if rate > 0. {
                let t = -(-rate * dt as f64).exp_m1();
                *x = (*x as f64 + (add / rate - *x as f64) * t) as f32;
            }
        }
        Ok(())
    }
    /// Sample a piecewise-linear density without rejection. Each triangle's
    /// mass is area times mean density. Conditional on one weighted corner,
    /// combine two uniform spacings there to draw Dirichlet(2,1,1).
    pub fn scatter(&self, x: &[f32], seed: u32, count: u16) -> Result<Vec<Point>> {
        self.check(x)?;
        let g = self.geometry;
        let mut total = 0.;
        let density = |t: [u32; 3]| t.map(|i| x[i as usize].clamp(0., 1.) as f64);
        let positions = |t: [u32; 3]| t.map(|i| Vec3::from(g.positions[i as usize]));
        let cdf: Vec<f64> = g
            .triangles
            .iter()
            .map(|&t| {
                let [a, b, c] = positions(t).map(|p| p.as_dvec3());
                total += (b - a).cross(c - a).length() * density(t).iter().sum::<f64>() / 6.;
                total
            })
            .collect();
        if total == 0. || count == 0 {
            return Ok(vec![]);
        }
        let slopes = self.gradient(x)?;
        let mut state = (seed as u64) << 32;
        let mut rand = || {
            state += 1;
            crate::procedural_fields::random(state)
        };
        Ok((0..count)
            .map(|_| {
                let dart = rand() * total;
                let i = cdf.partition_point(|&v| v <= dart).min(cdf.len() - 1);
                let t = g.triangles[i];
                let w = density(t);
                let r = rand() * w.iter().sum::<f64>();
                let k = if r < w[0] {
                    0
                } else if r < w[0] + w[1] {
                    1
                } else {
                    2
                };
                let mut u = [rand(), rand(), rand()];
                u.sort_unstable_by(f64::total_cmp);
                let mut b = [u[1], u[2] - u[1], 1. - u[2]].map(|v| v as f32);
                b.rotate_right(k);
                let mix = |v: [Vec3; 3]| v[0] * b[0] + v[1] * b[1] + v[2] * b[2];
                let p = positions(t);
                let mut n = mix(t.map(|j| Vec3::from(self.analysis.vertices[j as usize].normal)))
                    .normalize_or_zero();
                if n == Vec3::ZERO {
                    n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
                }
                Point {
                    triangle: i as u32,
                    barycentric: b,
                    position: mix(p).to_array(),
                    normal: n.to_array(),
                    gradient: mix(t.map(|j| slopes[j as usize])).to_array(),
                    weight: (0..3).map(|j| b[j] * w[j] as f32).sum(),
                }
            })
            .collect())
    }
}
