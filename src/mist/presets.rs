//! Editable atmospheric setups. Expand into ordinary zones at authoring time.
use super::*;

#[derive(Debug, Copy, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    ForestMist,
    MorningMist,
    DenseFog,
    WaterMist,
    HeavyGas,
    FallingSmoke,
    Steam,
    Smoke,
    Dust,
}

impl Document {
    /// The origin is the point of emission in wind coordinates. For a ground
    /// current, XZ locates the source and the bank follows the sampled floor.
    pub fn with_preset(&self, preset: Preset, origin: [f32; 3]) -> Result<Self> {
        use Preset::*;
        let mut doc = self.clone();
        let [x, y, z] = origin;
        let unique = |base: &str| {
            (1..)
                .map(|n| format!("{base}-{n}"))
                .find(|id| !self.zones.iter().any(|v| v.id == *id))
                .expect("bounded source count")
        };
        let mut source = match preset {
            Steam | Smoke | Dust => {
                let kind = match preset {
                    Steam => Kind::Steam,
                    Dust => Kind::Dust,
                    _ => Kind::Smoke,
                };
                Zone {
                    center: origin,
                    ..Zone::preset(kind)
                }
            }
            HeavyGas | FallingSmoke => {
                let falling = matches!(preset, FallingSmoke);
                let color = [0.55, 0.015, 0.035];
                let feed_from = falling.then(|| {
                    let id = unique("plume");
                    doc.zones.push(Zone {
                        id: id.clone(),
                        center: origin,
                        size: [0.6; 3],
                        color,
                        density: 6.6,
                        wind: 0.125,
                        spread: 0.14,
                        rise_mps: -2.,
                        cooling: 0.1,
                        ..Zone::preset(Kind::Smoke)
                    });
                    id
                });
                doc.interactions = true;
                Zone {
                    kind: Kind::Custom,
                    center: [x, 0.8, z],
                    size: [1.4, 1.6, 1.4],
                    color,
                    density: 5.35,
                    wind: 0.21,
                    variation: 0.98,
                    scale_m: 1.8,
                    bank: Some(Bank {
                        decay_s: 120.,
                        ..Bank::default()
                    }),
                    dense: Some(Dense {
                        initial_m: if falling { 0. } else { 0.8 },
                        rate_m3_s: 1.6,
                        feed_from,
                        ..Dense::default()
                    }),
                    ..Zone::default()
                }
            }
            ForestMist | MorningMist | DenseFog | WaterMist => {
                let water = matches!(preset, WaterMist);
                let mut bank = Zone {
                    size: [18., 3., 14.],
                    density: 0.24,
                    wind: 0.35,
                    scale_m: 4.,
                    variation: 0.9,
                    bank: Some(Bank {
                        follow_ground: !water,
                        ..Bank::default()
                    }),
                    ..Zone::default()
                };
                match preset {
                    ForestMist => {
                        bank.size = [32., 8., 28.];
                        bank.kind = Kind::Forest;
                        doc.automatic.enabled = true;
                    }
                    WaterMist => {
                        bank.kind = Kind::Water;
                        doc.automatic.enabled = true;
                    }
                    DenseFog => {
                        bank.size[1] = 6.;
                        bank.density = 0.65;
                    }
                    _ => {}
                }
                let base = if water { y } else { 0. };
                bank.center = [x, base + 0.5 * bank.size[1], z];
                bank
            }
        };
        if source.bank.is_some() {
            doc.clouds.get_or_insert(Clouds {
                grouping: 0.52,
                porosity: 0.82,
                erosion: 0.58,
                filaments: 0.55,
                contrast: 0.94,
            });
            doc.sunlight.get_or_insert(Sunlight {
                shadows: 0.78,
                self_shadow: 0.56,
                indirect: 0.25,
                forward: 0.28,
            });
        }
        source.id = unique(match preset {
            HeavyGas | FallingSmoke => "current",
            Steam => "steam",
            Smoke => "smoke",
            Dust => "dust",
            _ => "mist",
        });
        doc.zones.push(source);
        doc.validate()?;
        Ok(doc)
    }
}
