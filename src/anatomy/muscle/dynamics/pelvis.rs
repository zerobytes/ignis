//! Independent adult local domains. Hollow walls are annular solids,
//! not cuts in the static skin or a distance field merged across a gap.
use super::*;

#[derive(Clone, Copy, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Target {
    Vaginal,
    Anal,
    Erectile,
}

pub(super) struct Lumen {
    pub name: &'static str,
    pub pairs: Vec<[usize; 2]>,
}

impl Lumen {
    pub fn report(&self, s: &Solid) -> Value {
        let spans = |x: &[V]| {
            self.pairs
                .iter()
                .map(|&[a, b]| 1000. * x[a].distance(x[b]))
                .collect::<Vec<_>>()
        };
        json!({"channel":self.name,"rest_ap_mm":spans(&s.rest),"ap_mm":spans(&s.x)})
    }
}

pub(super) fn sample(
    target: Target,
    scale: f64,
    self_contact: bool,
) -> Result<(Solid, f64, Vec<Lumen>)> {
    if !(0.75..=1.25).contains(&scale) {
        return Err(invalid("Adult local scale must be 0.75..1.25"));
    }
    let mut d = Domain::default();
    if matches!(target, Target::Erectile) {
        for row in 0..10 {
            let center = V::NEG_Y * (0.010 * row as f64 * scale);
            let i = d.points.len();
            d.points.push(center);
            for j in 0..8 {
                let (sin, cos) = (std::f64::consts::TAU * j as f64 / 8.).sin_cos();
                d.points
                    .push(center + V::new(0.013 * cos, 0., 0.012 * sin) * scale);
                if row < 9 {
                    d.prism([i, i + 1 + j, i + 1 + (j + 1) % 8], 9);
                }
            }
        }
        d.fixed.extend(0..9);
        d.probe = 9 * 8 + 1;
        return Ok((Solid::new(d, 1030.)?, 180., vec![]));
    }
    let mut lumens = Vec::new();
    // +Y inward along the sample, +Z posterior. Separate node sets,
    // end supports and material coefficients for the two channels.
    for (name, z, length, rx, rz, thickness) in [
        ("vaginal", 0., 0.084, 0.014, 0.003, 0.004),
        ("anal", 0.034, 0.042, 0.006, 0.004, 0.005),
    ] {
        let start = d.points.len();
        let mut pairs = vec![];
        for row in 0usize..7 {
            let center = V::new(0., length * row as f64 / 6., z);
            let base = d.points.len();
            for layer in 0..2 {
                let h = layer as f64 * thickness;
                for j in 0..8 {
                    let (sin, cos) = (std::f64::consts::TAU * j as f64 / 8.).sin_cos();
                    let i = d.points.len();
                    d.points
                        .push((center + V::new((rx + h) * cos, 0., (rz + h) * sin)) * scale);
                    if layer == 1 && (row == 0 || row == 6) {
                        d.fixed.insert(i);
                    }
                    if name == "anal" {
                        d.reinforced.insert(i);
                    }
                }
            }
            pairs.push([base + 2, base + 6]);
            if row == 3
                && matches!(
                    (target, name),
                    (Target::Vaginal, "vaginal") | (Target::Anal, "anal")
                )
            {
                d.probe = base + 2;
            }
            if row < 6 {
                for j in 0..8 {
                    let a = base + j;
                    let b = base + (j + 1) % 8;
                    d.prism([a, b, b + 8], 16);
                    d.prism([a, a + 8, b + 8], 16);
                    if !self_contact {
                        continue;
                    }
                    // Opposed inner wall against both faces of the diagonal
                    // selected by prism(). Include adjacent axial stations.
                    let (lo, hi) = (a.min(b), a.max(b));
                    for ring in row.saturating_sub(1)..=(row + 2).min(6) {
                        for k in 3..=6 {
                            let node = start + ring * 16 + (j + k) % 8;
                            for face in [[lo, hi, hi + 16], [lo, lo + 16, hi + 16]] {
                                d.opposing.push((node, face));
                            }
                        }
                    }
                }
            }
        }
        lumens.push(Lumen { name, pairs });
    }
    Ok((Solid::new(d, 1030.)?, 125., lumens))
}
