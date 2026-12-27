//! Diagnostic build-time grid field. Not a Scene format or an automatic LOD certificate.
//! Positions/masks are compiled once; runtime submits visible spatial blocks.
use anyhow::{Result, ensure};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    sync::Arc,
};

const MAGIC: &[u8; 8] = b"IGFLD1\0\0";
const CONTINUOUS_MAGIC: &[u8; 8] = b"IGFLD2\0\0";
const MASKED_MAGIC: &[u8; 8] = b"IGFLD3\0\0";
pub const SIDE: u32 = 16;
pub const LEVELS: usize = 6;
pub const ABSENT: f32 = -1_000_000.;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SampleVertex {
    pub position: [f32; 4],
    pub normal: [f32; 4],
}
/// Native blade root/identity and centre-line station for continuous fields.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct BladeVertex {
    pub root: [f32; 4],
    pub center: [f32; 4],
}
/// Distinct foliage organs of a level (the shared stem and plume excluded):
/// a level with fewer widens each one so coverage stays the same.
fn foliage_count(vertices: &[BladeVertex]) -> u32 {
    let ids: std::collections::BTreeSet<u32> = vertices
        .iter()
        .map(|v| v.root[3] as u32)
        .filter(|&id| id < crate::planet::grass::STEM_ID as u32)
        .collect();
    (ids.len() as u32).max(1)
}
/// Which faces of a field's templates are visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Faces {
    /// Closed skins shaded on both sides with the back skin discarded.
    Any,
    /// Planet grass with closed skins: the back skin is culled.
    Front,
    /// Planet grass with one-sided sheets, seen from both sides.
    Sheet,
}
pub struct Continuous {
    /// Optional tile-major occupancy; regular terrain heights remain complete.
    pub plant_mask: Option<Vec<u32>>,
    /// Metres per camera pixel, five strictly separated transition centres.
    pub thresholds: [f32; 5],
    pub blend: f32,
    pub blade_width: f32,
    pub blade_height: f32,
    pub vertices: [Vec<BladeVertex>; LEVELS],
}
fn indexed_blades(
    v: &[SampleVertex],
    a: &[BladeVertex],
) -> (Vec<SampleVertex>, Vec<BladeVertex>, Vec<u32>) {
    let mut lookup = BTreeMap::new();
    let mut vertices = Vec::new();
    let mut aux = Vec::new();
    let mut indices = Vec::new();
    for (v, a) in v.iter().zip(a) {
        let key: [u32; 16] = v
            .position
            .into_iter()
            .chain(v.normal)
            .chain(a.root)
            .chain(a.center)
            .map(f32::to_bits)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let i = *lookup.entry(key).or_insert_with(|| {
            let i = vertices.len() as u32;
            vertices.push(*v);
            aux.push(*a);
            i
        });
        indices.push(i);
    }
    (vertices, aux, indices)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn field_shader_validates_without_a_gpu() {
        for field in [
            include_str!("surface_field.wgsl"),
            include_str!("surface_field_legacy.wgsl"),
        ] {
            let source = format!("{}\n{}", include_str!("scene.wgsl"), field);
            let module = wgpu::naga::front::wgsl::parse_str(&source)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap();
        }
    }
    #[test]
    fn indexed_blades_preserve_bits_identity_and_triangle_order() {
        let p = [
            [0., 0., 0., 0.],
            [1., 0., 0., 0.],
            [1., 1., 0., 0.],
            [0., 1., 0., 0.],
        ];
        let order = [0, 1, 2, 0, 2, 3];
        let input: Vec<_> = order
            .map(|i| SampleVertex {
                position: p[i],
                normal: [0., 0., 1., 0.],
            })
            .into();
        let aux = vec![
            BladeVertex {
                root: [0.; 4],
                center: [0., 0., 0., 1.]
            };
            6
        ];
        let (v, a, indices) = indexed_blades(&input, &aux);
        assert_eq!(v.len(), 4);
        assert_eq!(indices, order.map(|i| i as u32));
        for (j, i) in indices.into_iter().enumerate() {
            assert_eq!(
                bytemuck::bytes_of(&v[i as usize]),
                bytemuck::bytes_of(&input[j])
            );
            assert_eq!(
                bytemuck::bytes_of(&a[i as usize]),
                bytemuck::bytes_of(&aux[j])
            );
        }
        let mut aux = aux;
        aux[3].root[3] = 1.;
        let (v, _, _) = indexed_blades(&input, &aux);
        assert_eq!(v.len(), 5);
    }
    fn fixture() -> Pack {
        Pack {
            origin: [-4., -4.],
            spacing: 0.25,
            tiles: [1, 1],
            heights: vec![0.; (SIDE * SIDE) as usize],
            color: [0.1, 0.3, 0.04],
            continuous: None,
            levels: std::array::from_fn(|_| Level {
                stride: 1,
                vertices: vec![
                    SampleVertex {
                        position: [0., 0., 0., 0.],
                        normal: [0., 1., 0., 0.]
                    };
                    3
                ],
            }),
        }
    }
    #[test]
    fn binary_roundtrip_and_invalid_resource_rejection() {
        let p = fixture();
        let mut b = vec![];
        p.write(&mut b).unwrap();
        let restored = Pack::read(b.as_slice()).unwrap();
        assert_eq!(restored.heights, p.heights);
        assert_eq!(restored.tiles, p.tiles);
        for n in [0, 7, 20, b.len() - 1] {
            assert!(Pack::read(&b[..n]).is_err());
        }
        let mut bad = b.clone();
        bad[32..40].fill(255);
        assert!(Pack::read(bad.as_slice()).is_err());
        b.push(0);
        assert!(Pack::read(b.as_slice()).is_err());
        let mut p = fixture();
        p.heights[3] = f32::NAN;
        assert!(p.validate().is_err());
        p.heights[3] = ABSENT;
        p.levels[0].stride = 3;
        assert!(p.validate().is_err());
    }
    #[test]
    fn conservative_block_test_preserves_near_plane_and_partial_intersection() {
        let vp = Mat4::perspective_rh(1., 1.5, 0.05, 100.);
        assert!(visible(Vec3::new(-1., -1., -2.), Vec3::new(1., 1., 1.), vp));
        assert!(!visible(Vec3::new(-1., -1., 2.), Vec3::new(1., 1., 3.), vp));
        assert!(visible(
            Vec3::new(-100., -1., -3.),
            Vec3::new(1., 1., -2.),
            vp
        ));
        assert!(!visible(
            Vec3::new(100., -1., -3.),
            Vec3::new(101., 1., -2.),
            vp
        ));
    }
    #[test]
    fn masked_field_roundtrip_rejects_missing_or_extra_occupancy() {
        let mut p = fixture();
        p.continuous = Some(Continuous {
            plant_mask: Some(vec![0x55555555; p.heights.len().div_ceil(32)]),
            thresholds: [0.004, 0.015, 0.05, 0.16, 0.5],
            blend: 0.3,
            blade_width: 0.0032,
            blade_height: 0.055,
            vertices: std::array::from_fn(|_| {
                vec![
                    BladeVertex {
                        root: [0.; 4],
                        center: [0., 0., 0., 1.]
                    };
                    3
                ]
            }),
        });
        let mut bytes = vec![];
        p.write(&mut bytes).unwrap();
        assert_eq!(&bytes[..8], MASKED_MAGIC);
        let q = Pack::read(bytes.as_slice()).unwrap();
        assert_eq!(
            q.continuous.unwrap().plant_mask.unwrap(),
            p.continuous
                .as_ref()
                .unwrap()
                .plant_mask
                .as_ref()
                .unwrap()
                .clone()
        );
        assert!(Pack::read(&bytes[..bytes.len() - 1]).is_err());
        let mut extra = bytes.clone();
        extra.push(0);
        assert!(Pack::read(extra.as_slice()).is_err());
        p.continuous
            .as_mut()
            .unwrap()
            .plant_mask
            .as_mut()
            .unwrap()
            .pop();
        assert!(p.validate().is_err());
    }
    #[test]
    fn continuous_roundtrip_and_metadata_rejection_preserve_legacy_bytes() {
        let mut p = fixture();
        let mut legacy = vec![];
        p.write(&mut legacy).unwrap();
        assert_eq!(&legacy[..8], MAGIC);
        let mut again = vec![];
        Pack::read(legacy.as_slice())
            .unwrap()
            .write(&mut again)
            .unwrap();
        assert_eq!(legacy, again);
        p.continuous = Some(Continuous {
            plant_mask: None,
            thresholds: [0.004, 0.015, 0.05, 0.16, 0.5],
            blend: 0.3,
            blade_width: 0.0032,
            blade_height: 0.055,
            vertices: std::array::from_fn(|_| {
                vec![
                    BladeVertex {
                        root: [0.; 4],
                        center: [0., 0., 0., 1.]
                    };
                    3
                ]
            }),
        });
        let mut bytes = vec![];
        p.write(&mut bytes).unwrap();
        assert_eq!(&bytes[..8], CONTINUOUS_MAGIC);
        let q = Pack::read(bytes.as_slice()).unwrap();
        assert!(q.continuous.is_some());
        let mut again = vec![];
        q.write(&mut again).unwrap();
        assert_eq!(bytes, again);
        p.continuous.as_mut().unwrap().vertices[0][0].root[3] = f32::NAN;
        assert!(p.validate().is_err());
        p.continuous.as_mut().unwrap().vertices[0][0].root[3] = 0.;
        p.continuous.as_mut().unwrap().vertices[0].pop();
        assert!(p.validate().is_err());
        p.continuous.as_mut().unwrap().vertices[0].push(BladeVertex {
            root: [0.; 4],
            center: [0., 0., 0., 1.],
        });
        p.heights[0] = ABSENT;
        assert!(p.validate().is_err());
    }
}
pub struct Level {
    pub vertices: Vec<SampleVertex>,
    pub stride: u32,
}
pub struct Pack {
    pub origin: [f32; 2],
    pub spacing: f32,
    pub tiles: [u32; 2],
    /// Tile-major heights, including masked locations. Four bytes per planting site.
    pub heights: Vec<f32>,
    pub levels: [Level; LEVELS],
    pub color: [f32; 3],
    /// Opt-in IGFLD2: regular terrain samples, per-blade placement/LOD.
    pub continuous: Option<Continuous>,
}
impl Pack {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.origin.iter().all(|v| v.is_finite())
                && self.spacing.is_finite()
                && self.spacing > 0.,
            "Invalid field metric"
        );
        let count = u64::from(self.tiles[0])
            .checked_mul(u64::from(self.tiles[1]))
            .and_then(|n| n.checked_mul(u64::from(SIDE * SIDE)))
            .ok_or_else(|| anyhow::anyhow!("Field size overflow"))?;
        ensure!(
            self.tiles.iter().all(|n| *n > 0) && count == self.heights.len() as u64,
            "Field grid length mismatch"
        );
        ensure!(
            self.heights
                .iter()
                .all(|v| v.is_finite() && (*v == ABSENT || v.abs() < 100_000.)),
            "Invalid field heights"
        );
        ensure!(
            self.color
                .iter()
                .all(|v| v.is_finite() && (0. ..=1.).contains(v)),
            "Invalid field color"
        );
        for l in &self.levels {
            ensure!(
                l.stride.is_power_of_two()
                    && l.stride <= SIDE
                    && !l.vertices.is_empty()
                    && l.vertices.len() % 3 == 0
                    && l.vertices.len() < 1_000_000,
                "Invalid field level"
            );
            ensure!(
                l.vertices.iter().all(|v| v
                    .position
                    .iter()
                    .chain(v.normal.iter())
                    .all(|c| c.is_finite())),
                "Invalid field template"
            );
            ensure!(
                l.vertices
                    .len()
                    .checked_mul((SIDE / l.stride).pow(2) as usize)
                    .is_some_and(|v| v < u32::MAX as usize),
                "Field draw exceeds u32"
            );
        }
        if let Some(c) = &self.continuous {
            if let Some(mask) = &c.plant_mask {
                ensure!(
                    mask.len() == self.heights.len().div_ceil(32),
                    "Invalid planting mask length"
                );
                let tail = self.heights.len() % 32;
                ensure!(
                    tail == 0 || mask.last().is_some_and(|v| *v >> tail == 0),
                    "Invalid planting mask padding"
                );
            }
            ensure!(
                c.blend.is_finite()
                    && (0.01..=0.4).contains(&c.blend)
                    && c.blade_width.is_finite()
                    && (0.00001..=1.).contains(&c.blade_width)
                    && c.blade_height.is_finite()
                    && (0.00001..=10.).contains(&c.blade_height)
                    && c.thresholds.iter().all(|v| v.is_finite() && *v > 0.)
                    && c.thresholds
                        .windows(2)
                        .all(|v| v[0] * (1. + c.blend) < v[1] * (1. - c.blend))
                    && self.heights.iter().all(|v| *v != ABSENT),
                "Invalid continuous field profile"
            );
            for (l, aux) in self.levels.iter().zip(&c.vertices) {
                ensure!(
                    l.vertices.len() == aux.len()
                        && aux.iter().all(|v| v
                            .root
                            .iter()
                            .chain(&v.center)
                            .all(|x| x.is_finite())
                            && v.root[3] >= 0.
                            && v.root[3] < 4096.
                            && v.root[3].fract() == 0.
                            && (0.1..=2.).contains(&v.center[3])),
                    "Invalid continuous blade metadata"
                );
                ensure!(
                    aux.chunks_exact(3)
                        .all(|t| t[0].root == t[1].root && t[0].root == t[2].root),
                    "Continuous triangle vertices must share one blade root and identity"
                );
            }
        }
        Ok(())
    }
    pub fn write(&self, mut w: impl Write) -> Result<()> {
        self.validate()?;
        w.write_all(
            if self
                .continuous
                .as_ref()
                .is_some_and(|c| c.plant_mask.is_some())
            {
                MASKED_MAGIC
            } else if self.continuous.is_some() {
                CONTINUOUS_MAGIC
            } else {
                MAGIC
            },
        )?;
        for v in [
            self.origin[0],
            self.origin[1],
            self.spacing,
            self.color[0],
            self.color[1],
            self.color[2],
        ] {
            w.write_all(&v.to_le_bytes())?;
        }
        for v in self.tiles {
            w.write_all(&v.to_le_bytes())?;
        }
        if let Some(c) = &self.continuous {
            for v in c
                .thresholds
                .into_iter()
                .chain([c.blend, c.blade_width, c.blade_height])
            {
                w.write_all(&v.to_le_bytes())?;
            }
        }
        for (i, l) in self.levels.iter().enumerate() {
            w.write_all(&l.stride.to_le_bytes())?;
            w.write_all(&(l.vertices.len() as u32).to_le_bytes())?;
            for v in &l.vertices {
                for f in v.position.into_iter().chain(v.normal) {
                    w.write_all(&f.to_le_bytes())?;
                }
            }
            if let Some(c) = &self.continuous {
                for v in &c.vertices[i] {
                    for x in v.root.into_iter().chain(v.center) {
                        w.write_all(&x.to_le_bytes())?;
                    }
                }
            }
        }
        for h in &self.heights {
            w.write_all(&h.to_le_bytes())?;
        }
        if let Some(mask) = self.continuous.as_ref().and_then(|c| c.plant_mask.as_ref()) {
            for word in mask {
                w.write_all(&word.to_le_bytes())?;
            }
        }
        Ok(())
    }
    pub fn read(mut r: impl Read) -> Result<Self> {
        fn word(r: &mut impl Read) -> Result<u32> {
            let mut b = [0; 4];
            r.read_exact(&mut b)?;
            Ok(u32::from_le_bytes(b))
        }
        let mut magic = [0; 8];
        r.read_exact(&mut magic)?;
        ensure!(
            &magic == MAGIC || &magic == CONTINUOUS_MAGIC || &magic == MASKED_MAGIC,
            "Invalid field header"
        );
        let mut values = [0.; 6];
        for v in &mut values {
            *v = f32::from_bits(word(&mut r)?);
        }
        let tiles = [word(&mut r)?, word(&mut r)?];
        let count = u64::from(tiles[0])
            .checked_mul(u64::from(tiles[1]))
            .and_then(|n| n.checked_mul(u64::from(SIDE * SIDE)))
            .ok_or_else(|| anyhow::anyhow!("Field grid size overflow"))?;
        ensure!(
            count > 0 && count <= 128 * 1024 * 1024,
            "Invalid diagnostic field resource size"
        );
        let mut levels = Vec::new();
        let mut profile = [0.; 8];
        let mut metadata = Vec::new();
        if &magic != MAGIC {
            for v in &mut profile {
                *v = f32::from_bits(word(&mut r)?);
            }
        }
        for _ in 0..LEVELS {
            let stride = word(&mut r)?;
            let n = word(&mut r)?;
            ensure!(
                n > 0 && n < 1_000_000 && n % 3 == 0,
                "Invalid field template length"
            );
            let mut vertices = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let mut a = [0.; 8];
                for f in &mut a {
                    *f = f32::from_bits(word(&mut r)?);
                }
                vertices.push(SampleVertex {
                    position: a[..4].try_into().unwrap(),
                    normal: a[4..].try_into().unwrap(),
                });
            }
            levels.push(Level { vertices, stride });
            if &magic != MAGIC {
                let mut vertices = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    let mut a = [0.; 8];
                    for x in &mut a {
                        *x = f32::from_bits(word(&mut r)?);
                    }
                    vertices.push(BladeVertex {
                        root: a[..4].try_into().unwrap(),
                        center: a[4..].try_into().unwrap(),
                    });
                }
                metadata.push(vertices);
            }
        }
        let mut heights = Vec::with_capacity(count as usize);
        for _ in 0..count {
            heights.push(f32::from_bits(word(&mut r)?));
        }
        let plant_mask = if &magic == MASKED_MAGIC {
            Some(
                (0..(count as usize).div_ceil(32))
                    .map(|_| word(&mut r))
                    .collect::<Result<Vec<_>>>()?,
            )
        } else {
            None
        };
        let mut tail = [0];
        ensure!(r.read(&mut tail)? == 0, "Trailing field bytes");
        let out = Self {
            origin: [values[0], values[1]],
            spacing: values[2],
            tiles,
            heights,
            levels: levels.try_into().ok().unwrap(),
            color: values[3..].try_into().unwrap(),
            continuous: (&magic != MAGIC).then(|| Continuous {
                plant_mask,
                thresholds: profile[..5].try_into().unwrap(),
                blend: profile[5],
                blade_width: profile[6],
                blade_height: profile[7],
                vertices: metadata.try_into().ok().unwrap(),
            }),
        };
        out.validate()?;
        Ok(out)
    }
}
/// Shared build/runtime integer jitter; no platform-dependent random generator.
pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}
pub fn jitter(id: u32) -> [f32; 2] {
    let h = hash(id);
    [
        (h & 65535) as f32 / 65535. - 0.5,
        (h >> 16) as f32 / 65535. - 0.5,
    ]
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    metric: [f32; 4],
    grid: [u32; 4],
    color: [f32; 4],
    levels: [[u32; 4]; LEVELS],
    profile: [[f32; 4]; 2],
    transform: [[f32; 4]; 4],
    domain: [u32; 4],
    shape: [[f32; 4]; 2],
    gradient: [f32; 4],
    wind: [u32; 4],
    exclusion: [u32; 4],
    clumps: [[f32; 4]; 3],
    blade_light: [f32; 4],
    /// Gust waves: [direction x, direction z, front offset m, time s] and
    /// [1/wavelength, strength, flutter, sheen].
    waves: [[f32; 4]; 2],
    contact: crate::planet::grass::Contact,
    // Maximum template height relative to its scaling denominator, per role.
    peak: [f32; 4],
    snow: crate::planet::wet::SnowField,
    water: crate::planet::wet::GrassWater,
}
/// Gust waves of planet grass: [direction x, direction z, front offset m,
/// time s] and [1/wavelength, strength, flutter, sheen]; zero without wind.
/// The blades and the far meadow read the same values.
pub(crate) fn gust_wave_params(
    frame: &crate::planet::grass::Frame,
    wind: Option<&crate::wind::grid::Source>,
) -> [[f32; 4]; 2] {
    let (Some(g), Some(wind)) = (frame.config.gust_waves, wind) else {
        return [[0.; 4]; 2];
    };
    let mean = wind.rotation.inverse() * wind.field.mean_at(wind.time);
    let flat = glam::DVec2::new(mean.x, mean.z);
    let speed = flat.length();
    if speed <= 1e-3 {
        return [[0.; 4]; 2];
    }
    let dir = flat / speed;
    // Fronts repeat every 64 wavelengths in the shader's noise, so the
    // travelled distance wraps there and stays precise in f32.
    let period = f64::from(g.wavelength_meters) * 64.;
    let travelled = (wind.time * speed * f64::from(g.speed_gain)).rem_euclid(period);
    [
        [dir.x as f32, dir.y as f32, travelled as f32, wind.time.rem_euclid(628.318_530_7) as f32],
        [1. / g.wavelength_meters, g.strength, g.flutter, g.sheen],
    ]
}
/// Planet grass shadow reach, metres; kept beside the uniform, not in it.
#[derive(Clone, Copy)]
struct ShadowReach(f32);
#[derive(Default, serde::Serialize)]
pub struct Stats {
    pub population: usize,
    pub source_sites: usize,
    pub visible_blocks: usize,
    pub buried_by_snow: bool,
    pub hydraulic_bend: bool,
    pub meadow_tufts: usize,
    pub selected_sites: usize,
    pub triangles: usize,
    pub gpu_bytes: u64,
    pub block_upload_bytes: usize,
    pub draws: usize,
    pub casts_shadows: bool,
    pub shadow_triangles: usize,
    pub shadow_blocks: usize,
    pub cpu_prepare_ms: f64,
    pub continuous: bool,
    pub indexed: bool,
    pub template_vertices: usize,
    pub index_bytes: u64,
    pub shared_template_instances: bool,
    pub reversed_depth: bool,
    pub compaction: Option<crate::surface_compact::Stats>,
}
pub(crate) struct Gpu {
    pack: Arc<Pack>,
    meadow: Option<wgpu::Buffer>,
    pipeline: wgpu::RenderPipeline,
    meadow_pipelines: Option<[wgpu::RenderPipeline; 2]>,
    shadow: wgpu::RenderPipeline,
    reverse_pipeline: wgpu::RenderPipeline,
    reverse_depth: bool,
    compaction: Option<crate::surface_compact::Compact>,
    shadow_reach: ShadowReach,
    /// Compacted per-occurrence draws, then per-organ draws; normal and reverse depth.
    compact_pipelines: Option<[wgpu::RenderPipeline; 4]>,
    bind: wgpu::BindGroup,
    shadow_bind: wgpu::BindGroup,
    shared_instances: bool,
    blocks: wgpu::Buffer,
    bounds: Vec<Option<(Vec3, Vec3)>>,
    ranges: [std::ops::Range<u32>; LEVELS],
    shadow_blocks: wgpu::Buffer,
    shadow_ranges: [std::ops::Range<u32>; LEVELS],
    pub stats: Stats,
    params: Params,
    uniform: wgpu::Buffer,
    indices: Option<wgpu::Buffer>,
    index_ranges: [std::ops::Range<u32>; LEVELS],
    heights_buffer: wgpu::Buffer,
    mask_buffer: wgpu::Buffer,
}
fn visible(lo: Vec3, hi: Vec3, vp: Mat4) -> bool {
    let row = vp.transpose();
    let c = ((lo + hi) * 0.5).extend(1.);
    let e = (hi - lo) * 0.5;
    [
        row.w_axis + row.x_axis,
        row.w_axis - row.x_axis,
        row.w_axis + row.y_axis,
        row.w_axis - row.y_axis,
        row.z_axis,
        row.w_axis - row.z_axis,
    ]
    .iter()
    .all(|p| p.dot(c) + p.truncate().abs().dot(e) >= 0.)
}
fn field_bounds(pack: &Pack) -> Vec<Option<(Vec3, Vec3)>> {
    let width = pack.spacing * SIDE as f32;
    let radius = if let Some(c) = &pack.continuous {
        pack.levels
            .iter()
            .zip(&c.vertices)
            .flat_map(|(l, a)| {
                l.vertices.iter().zip(a).map(move |(v, b)| {
                    ((b.center[0] - b.root[0]).hypot(b.center[2] - b.root[2]))
                        + 8. * (v.position[0] - b.center[0]).hypot(v.position[2] - b.center[2])
                    // Root hashes remain inside their spatial cell,
                    // which is already contained by the block AABB.
                })
            })
            .fold(0., f32::max)
    } else {
        pack.levels
            .iter()
            .flat_map(|l| {
                l.vertices.iter().map(move |v| {
                    (v.position[0] * v.position[0] + v.position[2] * v.position[2]).sqrt()
                        * l.stride as f32
                })
            })
            .fold(0., f32::max)
    };
    let min_y = if let Some(c) = &pack.continuous {
        pack.levels
            .iter()
            .zip(&c.vertices)
            .flat_map(|(l, a)| {
                l.vertices.iter().zip(a).map(|(v, b)| {
                    (v.position[1] - b.root[1])
                        .min(b.center[1] - b.root[1] + 8. * (v.position[1] - b.center[1]))
                        - 0.002
                })
            })
            .fold(0., f32::min)
    } else {
        pack.levels
            .iter()
            .flat_map(|l| l.vertices.iter().map(|v| v.position[1]))
            .fold(0., f32::min)
    };
    let max_y = if let Some(c) = &pack.continuous {
        pack.levels
            .iter()
            .zip(&c.vertices)
            .flat_map(|(l, a)| {
                l.vertices.iter().zip(a).map(|(v, b)| {
                    (v.position[1] - b.root[1])
                        .max(b.center[1] - b.root[1] + 8. * (v.position[1] - b.center[1]))
                        - 0.002
                })
            })
            .fold(0., f32::max)
    } else {
        pack.levels
            .iter()
            .flat_map(|l| l.vertices.iter().map(|v| v.position[1]))
            .fold(0., f32::max)
    };
    // A procedural field may vary height up to its declared profile envelope.
    let max_y = max_y.max(pack.continuous.as_ref().map_or(0., |c| c.blade_height));
    
    pack
        .heights
        .chunks_exact((SIDE * SIDE) as usize)
        .enumerate()
        .map(|(i, h)| {
            if let Some(mask) = pack.continuous.as_ref().and_then(|c| c.plant_mask.as_ref()) {
                let start = i * (SIDE * SIDE) as usize / 32;
                if mask[start..start + (SIDE * SIDE) as usize / 32]
                    .iter()
                    .all(|v| *v == 0)
                {
                    return None;
                }
            }
            let mut lo = h
                .iter()
                .copied()
                .filter(|v| *v != ABSENT)
                .reduce(f32::min)?;
            let mut hi = h
                .iter()
                .copied()
                .filter(|v| *v != ABSENT)
                .reduce(f32::max)?;
            if pack.continuous.is_some() {
                let bx = (i as u32 % pack.tiles[0]) * SIDE;
                let bz = (i as u32 / pack.tiles[0]) * SIDE;
                let w = pack.tiles[0] * SIDE;
                let d = pack.tiles[1] * SIDE;
                for z in -1..=SIDE as i64 {
                    for x in -1..=SIDE as i64 {
                        if x >= 0 && x < SIDE as i64 && z >= 0 && z < SIDE as i64 {
                            continue;
                        }
                        let x = (bx as i64 + x).clamp(0, w as i64 - 1) as u32;
                        let z = (bz as i64 + z).clamp(0, d as i64 - 1) as u32;
                        let k = ((z / SIDE) * pack.tiles[0] + x / SIDE) * SIDE * SIDE
                            + (z % SIDE) * SIDE
                            + x % SIDE;
                        let y = pack.heights[k as usize];
                        lo = lo.min(y);
                        hi = hi.max(y);
                    }
                }
            }
            let x = pack.origin[0] + (i as u32 % pack.tiles[0]) as f32 * width;
            let z = pack.origin[1] + (i as u32 / pack.tiles[0]) as f32 * width;
            Some((
                Vec3::new(x - radius, lo + min_y, z - radius),
                Vec3::new(x + width + radius, hi + max_y, z + width + radius),
            ))
        })
        .collect()
}
/// What selects the field's shader and pipelines; independent of the data.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Variant {
    pub continuous: bool,
    pub shared: bool,
    pub compaction: bool,
    /// Which template faces are drawn (continuous fields only).
    pub faces: Faces,
}
impl Variant {
    /// Every combination `Gpu::new` can build: shared instances need a
    /// continuous field, compaction needs shared instances, and only
    /// continuous fields choose their faces.
    pub const ALL: [Variant; 10] = {
        const fn v(continuous: bool, shared: bool, compaction: bool, faces: Faces) -> Variant {
            Variant { continuous, shared, compaction, faces }
        }
        use Faces::{Any, Front, Sheet};
        [
            v(false, false, false, Any),
            v(true, false, false, Any),
            v(true, true, false, Any),
            v(true, true, true, Any),
            v(true, false, false, Front),
            v(true, true, false, Front),
            v(true, true, true, Front),
            v(true, false, false, Sheet),
            v(true, true, false, Sheet),
            v(true, true, true, Sheet),
        ]
    };
}
pub(crate) struct FieldPipelines {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    meadow_pipelines: Option<[wgpu::RenderPipeline; 2]>,
    reverse_pipeline: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    /// Compacted per-occurrence draws, then per-organ draws; normal and reverse depth.
    compact_pipelines: Option<[wgpu::RenderPipeline; 4]>,
}
pub(crate) fn pipelines(
    device: &wgpu::Device,
    scene: &wgpu::BindGroupLayout,
    depth: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    variant: Variant,
) -> FieldPipelines {
        let mut field_entries = vec![
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ];
        if variant.compaction {
            for (binding, ty) in [
                (6, wgpu::BufferBindingType::Storage { read_only: true }),
                (7, wgpu::BufferBindingType::Uniform),
            ] {
                field_entries.push(wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                });
            }
        }
        let layout = crate::render_pipelines::bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("IGFLD1 data"),
            entries: &field_entries,
        });
        let wind = crate::render_wind::layout(device);
        // Visual feasibility probe only: shading is still evaluated in every lane.
        // Do not report this as VRS or a reduction in shader invocation count.
        let quad_probe = variant.continuous
            && device.features().contains(wgpu::Features::SUBGROUP)
            && std::env::var("IGNIS_HORIZON_QUAD_PROBE").is_ok_and(|v| v == "1");
        let mut field_source = if quad_probe {
            include_str!("surface_field.wgsl").replace(
                "    let color=shade_surface(v,true).color;",
                "    let original=shade_surface(v,true).color;\n    let d=distance(in.world,globals.view_position.xyz);\n    let far=min(min(quadBroadcast(d,0u),quadBroadcast(d,1u)),min(quadBroadcast(d,2u),quadBroadcast(d,3u)));\n    let shared_color=quadBroadcast(original,0u);\n    let color=mix(original,shared_color,smoothstep(20.0,40.0,far));"
            )
        } else if variant.continuous {
            include_str!("surface_field.wgsl").to_owned()
        } else {
            include_str!("surface_field_legacy.wgsl").to_owned()
        };
        if variant.compaction {
            field_source.push_str(&crate::surface_compact::shader_constants());
            field_source.push_str(include_str!("surface_compact_vertex.wgsl"));
        }
        // Planet grass blades are closed skins whose visible side is always the
        // front face: cull the back skin in the rasterizer instead of shading
        // and discarding it. IGNIS_HORIZON_GRASS_TWO_SIDED=1 keeps the previous
        // discard path for comparison. Generated levels hold one-sided sheets
        // seen from both sides.
        let sheet = variant.faces == Faces::Sheet && variant.continuous;
        let front_only = variant.faces == Faces::Front
            && variant.continuous
            && std::env::var("IGNIS_HORIZON_GRASS_TWO_SIDED").as_deref() != Ok("1");
        let shader = crate::render_pipelines::shader(device, wgpu::ShaderModuleDescriptor {
            label: Some("IGFLD1 native surfaces"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}",
                    crate::render::shader_source(),
                    crate::render_wind::SOURCE,
                    field_source
                )
                .into(),
            ),
        });
        let pl = crate::render_pipelines::pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("IGFLD1 native layout"),
            bind_group_layouts: &[scene, &layout, &wind],
            push_constant_ranges: &[],
        });
        let shadow_pl = crate::render_pipelines::pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("IGFLD1 depth layout"),
            bind_group_layouts: &[depth, &layout, &wind],
            push_constant_ranges: &[],
        });
        let attrs = wgpu::vertex_attr_array![0=>Uint32x4];
        let field_buffers = [wgpu::VertexBufferLayout {
            array_stride: 16,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attrs,
        }];
        let targets = [Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let make = |shadow: bool, reverse: bool, compacted: Option<&'static str>| {
            let meadow = compacted == Some("vs_meadow");
            crate::render_pipelines::render(device, &wgpu::RenderPipelineDescriptor {
                label: Some("IGFLD1 mesh field"),
                layout: Some(if shadow { &shadow_pl } else { &pl }),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(if let Some(entry) = compacted {
                        entry
                    } else {
                        match (variant.shared, shadow) {
                            (true, true) => "vs_field_shared_shadow",
                            (true, false) => "vs_field_shared",
                            (false, true) => "vs_field_shadow",
                            (false, false) => "vs_field",
                        }
                    }),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("uniform_material", 1.)],
                        ..Default::default()
                    },
                    buffers: if variant.shared && !meadow {
                        &[]
                    } else {
                        &field_buffers
                    },
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if meadow {
                        "fs_meadow"
                    } else if shadow {
                        "fs_shadow"
                    } else if front_only {
                        "fs_field_front"
                    } else if sheet {
                        "fs_field_sheet"
                    } else if variant.continuous {
                        "fs_field"
                    } else {
                        "fs_main"
                    }),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("uniform_material", 1.)],
                        ..Default::default()
                    },
                    targets: if shadow { &[] } else { &targets },
                }),
                primitive: wgpu::PrimitiveState {
                    cull_mode: (front_only && !shadow && !meadow).then_some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: if reverse {
                        wgpu::CompareFunction::Greater
                    } else {
                        wgpu::CompareFunction::Less
                    },
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let pipeline = make(false, false, None);
        let reverse_pipeline = make(false, true, None);
        let shadow = make(true, false, None);
        let compact_pipelines = variant.compaction.then(|| {
            [
                make(false, false, Some("vs_field_compacted")),
                make(false, true, Some("vs_field_compacted")),
                make(false, false, Some("vs_field_organ")),
                make(false, true, Some("vs_field_organ")),
            ]
        });
        let meadow_pipelines = sheet.then(|| {
            [false, true].map(|reverse| make(false, reverse, Some("vs_meadow")))
        });
        FieldPipelines {
            layout,
            pipeline,
            meadow_pipelines,
            reverse_pipeline,
            shadow,
            compact_pipelines,
        }
}
pub(crate) const MEADOW_SIDE: usize = 384;
impl Gpu {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &wgpu::BindGroupLayout,
        depth: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        pack: Arc<Pack>,
    ) -> Result<Self> {
        Self::new_with_exclusion(device, queue, scene, depth, format, pack, None, Faces::Any)
    }
    pub fn new_planet(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &wgpu::BindGroupLayout,
        depth: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        frame: &crate::planet::grass::Frame,
    ) -> Result<Self> {
        // Generated levels hold one-sided sheets seen from both sides.
        let faces = if frame.config.rendering.generated() {
            Faces::Sheet
        } else {
            Faces::Front
        };
        let mut gpu = Self::new_with_exclusion(
            device,
            queue,
            scene,
            depth,
            format,
            frame.pack.clone(),
            frame.exclusion.as_deref(),
            faces,
        )?;
        if frame.config.rendering.generated() {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Distant meadow roots"),
                size: (MEADOW_SIDE * MEADOW_SIDE * 16) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            gpu.stats.gpu_bytes += buffer.size();
            gpu.meadow = Some(buffer);
            gpu.upload_meadow(queue, frame);
        }
        Ok(gpu)
    }
    fn upload_meadow(&mut self, queue: &wgpu::Queue, frame: &crate::planet::grass::Frame) {
        self.stats.meadow_tufts = frame.meadow.len();
        if let Some(buffer) = &self.meadow && !frame.meadow.is_empty() {
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(frame.meadow.as_slice()));
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn new_with_exclusion(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &wgpu::BindGroupLayout,
        depth: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        pack: Arc<Pack>,
        exclusion: Option<&crate::planet::groundcover::Baked>,
        faces: Faces,
    ) -> Result<Self> {
        use wgpu::util::DeviceExt;
        pack.validate()?;
        let mut params = Params {
            metric: [pack.origin[0], pack.origin[1], pack.spacing, 0.],
            grid: [pack.tiles[0], pack.tiles[1], SIDE, 0],
            color: [pack.color[0], pack.color[1], pack.color[2], 1.],
            levels: [[0; 4]; LEVELS],
            profile: [[0.; 4]; 2],
            transform: Mat4::IDENTITY.to_cols_array_2d(),
            domain: [0; 4],
            shape: [[0.; 4]; 2],
            gradient: [0.; 4],
            exclusion: [0; 4],
            clumps: [[0.; 4]; 3],
            blade_light: [0.; 4],
            waves: [[0.; 4]; 2],
            contact: Default::default(),
            peak: [0.; 4],
            snow: Zeroable::zeroed(),
            water: Zeroable::zeroed(),
            wind: [
                pack.tiles[0]
                    * pack.tiles[1]
                    * if pack.continuous.is_some() {
                        LEVELS as u32
                    } else {
                        1
                    },
                0,
                0,
                0,
            ],
        };
        if let Some(c) = &pack.continuous {
            params.grid[3] = 1 | if c.plant_mask.is_some() { 2 } else { 0 };
            params.profile = [
                c.thresholds[..4].try_into().unwrap(),
                [c.thresholds[4], c.blend, c.blade_width, c.blade_height],
            ];
            params.color[3] = foliage_count(&c.vertices[0]) as f32;
        }
        let mut vertices = Vec::new();
        let mut blade_vertices = Vec::new();
        let indexed =
            pack.continuous.is_some() && std::env::var("IGNIS_FIELD_INDEXED").as_deref() != Ok("0");
        let shared_instances = indexed
            && pack.levels.iter().all(|l| l.stride == 1)
            && pack.heights.len() as u64 * LEVELS as u64 <= u32::MAX as u64
            && pack.tiles[0].saturating_mul(pack.tiles[1]) > 1
            && std::env::var("IGNIS_HORIZON_FIELD_SHARED").as_deref() != Ok("0");
        let mut indices = Vec::new();
        let mut index_ranges = std::array::from_fn(|_| 0..0);
        for (i, l) in pack.levels.iter().enumerate() {
            params.levels[i] = [vertices.len() as u32, l.vertices.len() as u32, l.stride, 0];
            if let Some(c) = &pack.continuous {
                // Some generated stems extend beyond their nominal height.
                // Bound all levels once, including seed heads and flowers.
                for (v, aux) in l.vertices.iter().zip(&c.vertices[i]) {
                    let role = usize::from(aux.root[3] as usize == crate::planet::grass::STEM_ID);
                    let ratio = (v.position[1] - aux.root[1]) / aux.center[3];
                    params.peak[role] = params.peak[role].max(ratio);
                }
                params.levels[i][3] = foliage_count(&c.vertices[i]);
                if indexed {
                    let (v, a, mut local) = indexed_blades(&l.vertices, &c.vertices[i]);
                    if shared_instances {
                        // Group each organ's triangles into one contiguous index
                        // range (stable within the organ), so the GPU selection
                        // can draw every organ only where it is visible.
                        let mut triangles: Vec<[u32; 3]> =
                            local.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
                        triangles.sort_by_key(|t| a[t[0] as usize].root[3].to_bits());
                        local = triangles.into_iter().flatten().collect();
                    }
                    params.levels[i][1] = v.len() as u32;
                    let start = indices.len() as u32;
                    for plant in 0..if shared_instances {
                        1
                    } else {
                        (SIDE / l.stride).pow(2)
                    } {
                        indices.extend(local.iter().map(|j| plant * v.len() as u32 + j));
                    }
                    index_ranges[i] = start..indices.len() as u32;
                    vertices.extend(v);
                    blade_vertices.extend(a);
                } else {
                    vertices.extend_from_slice(&l.vertices);
                    blade_vertices.extend_from_slice(&c.vertices[i]);
                }
            } else {
                vertices.extend_from_slice(&l.vertices);
            }
        }
        ensure!(
            pack.heights.len() as u64 * 4
                <= u64::from(device.limits().max_storage_buffer_binding_size),
            "Field exceeds device storage binding; split the field into resources"
        );
        let heights = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("IGFLD1 resident planting heights"),
            contents: bytemuck::cast_slice(&pack.heights),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let mut mask_data = pack
            .continuous
            .as_ref()
            .and_then(|c| c.plant_mask.as_deref())
            .unwrap_or(&[u32::MAX])
            .to_vec();
        if let Some(exclusion) = exclusion {
            params.exclusion = [mask_data.len() as u32, exclusion.patches, 0, 0];
            mask_data.extend(exclusion.data.iter().copied());
        }
        ensure!(
            mask_data.len() as u64 * 4
                <= u64::from(device.limits().max_storage_buffer_binding_size),
            "Prepared groundcover mask exceeds device storage binding"
        );
        let occupancy = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Native planting occupancy and baked organ exclusion"),
            contents: bytemuck::cast_slice(&mask_data),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let template = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("IGFLD1 compiled mesh scales"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::STORAGE,
        });
        ensure!(
            indices.len() as u64 * 4 <= device.limits().max_buffer_size,
            "Field indices exceed device buffer limit"
        );
        let index_buffer = indexed.then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("IGFLD2 exact shared template indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            })
        });
        if blade_vertices.is_empty() {
            blade_vertices.push(BladeVertex::zeroed());
        }
        let blade_metadata = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("IGFLD2 blade roots and centre-lines"),
            contents: bytemuck::cast_slice(&blade_vertices),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("IGFLD1 metric"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let block_bytes = u64::from(pack.tiles[0])
            * u64::from(pack.tiles[1])
            * 16
            * if pack.continuous.is_some() {
                LEVELS as u64
            } else {
                1
            };
        let create = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("IGFLD1 visible block commands"),
                size: block_bytes.max(16),
                usage: wgpu::BufferUsages::VERTEX
                    | wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let blocks = create();
        let shadow_blocks = create();
        let compaction = if shared_instances && pack.continuous.is_some() {
            crate::surface_compact::Compact::new(
                device,
                queue,
                &heights,
                &uniform,
                &occupancy,
                &blocks,
                &blade_vertices,
                &params.levels,
                &index_ranges,
                &indices,
                params.wind[0],
            )
        } else {
            None
        };
        let variant = Variant {
            continuous: pack.continuous.is_some(),
            shared: shared_instances,
            compaction: compaction.is_some(),
            faces: if pack.continuous.is_some() { faces } else { Faces::Any },
        };
        let FieldPipelines {
            layout,
            pipeline,
            meadow_pipelines,
            reverse_pipeline,
            shadow,
            compact_pipelines,
        } = pipelines(device, scene, depth, format, variant);
        let make_bind = |commands: &wgpu::Buffer| {
            let mut entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: heights.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: template.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: blade_metadata.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: occupancy.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: commands.as_entire_binding(),
                },
            ];
            if let Some(c) = &compaction {
                entries.push(wgpu::BindGroupEntry {
                    binding: 6,
                    resource: c.output.as_entire_binding(),
                });
                entries.push(wgpu::BindGroupEntry {
                    binding: 7,
                    resource: c.control.as_entire_binding(),
                });
            }
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("IGFLD1 resident data"),
                layout: &layout,
                entries: &entries,
            })
        };
        let bind = make_bind(&blocks);
        let shadow_bind = make_bind(&shadow_blocks);
        let bounds = field_bounds(&pack);
        let population = pack
            .continuous
            .as_ref()
            .and_then(|c| c.plant_mask.as_ref())
            .map_or_else(
                || pack.heights.iter().filter(|v| **v != ABSENT).count(),
                |mask| mask.iter().map(|v| v.count_ones() as usize).sum(),
            );
        let stats = Stats {
            population,
            source_sites: pack.heights.len(),
            gpu_bytes: heights.size()
                + occupancy.size()
                + template.size()
                + blade_metadata.size()
                + index_buffer.as_ref().map_or(0, |b| b.size())
                + uniform.size()
                + blocks.size()
                + shadow_blocks.size()
                + compaction.as_ref().map_or(0, |c| c.stats.gpu_bytes),
            casts_shadows: true,
            continuous: pack.continuous.is_some(),
            indexed,
            shared_template_instances: shared_instances,
            template_vertices: vertices.len(),
            index_bytes: index_buffer.as_ref().map_or(0, |b| b.size()),
            ..Default::default()
        };
        let _ = queue;
        Ok(Self {
            pack,
            meadow: None,
            pipeline,
            meadow_pipelines,
            shadow,
            reverse_pipeline,
            reverse_depth: false,
            compaction,
            shadow_reach: ShadowReach(f32::INFINITY),
            compact_pipelines,
            bind,
            shadow_bind,
            shared_instances,
            blocks,
            bounds,
            ranges: std::array::from_fn(|_| 0..0),
            shadow_blocks,
            shadow_ranges: std::array::from_fn(|_| 0..0),
            stats,
            params,
            uniform,
            indices: index_buffer,
            index_ranges,
            heights_buffer: heights,
            mask_buffer: occupancy,
        })
    }
    pub fn update_planet(
        &mut self,
        queue: &wgpu::Queue,
        frame: &crate::planet::grass::Frame,
        wind: Option<&crate::wind::grid::Source>,
    ) -> Result<()> {
        self.stats.buried_by_snow = false;
        self.stats.hydraulic_bend = frame.water.is_some();
        self.params.peak[2] = if self.stats.hydraulic_bend { 1. } else { 0. };
        if let Some(water) = frame.water.as_deref() {
            self.params.water = *water;
        }
        if let Some(snow) = frame.snow.as_deref() {
            let config = frame.config;
            let mut peak = self.params.peak[0] * config.blade_height_meters[1];
            if config.stalk_fraction() > 0. {
                peak = peak.max(self.params.peak[1] * config.stalk_height_meters[1]);
            }
            peak *= config.clumps.map_or(1., |c| c.height_gain[1]);
            if snow.metric[1] >= peak + 0.0001 {
                // Keep the reusable templates. Catch up on grid changes at thaw.
                self.stats.buried_by_snow = true;
                return Ok(());
            }
            self.params.snow = *snow;
        } else {
            self.params.snow.metric = [0.; 4];
        }
        if !Arc::ptr_eq(&self.pack, &frame.pack) {
            ensure!(
                self.pack.tiles == frame.pack.tiles
                    && self.pack.heights.len() == frame.pack.heights.len(),
                "Grass resident grid changed without rebuilding GPU state"
            );
            queue.write_buffer(
                &self.heights_buffer,
                0,
                bytemuck::cast_slice(&frame.pack.heights),
            );
            let mask = frame
                .pack
                .continuous
                .as_ref()
                .and_then(|c| c.plant_mask.as_ref())
                .ok_or_else(|| anyhow::anyhow!("Grass mask missing"))?;
            queue.write_buffer(&self.mask_buffer, 0, bytemuck::cast_slice(mask));
            self.upload_meadow(queue, frame);
            self.bounds = field_bounds(&frame.pack);
            self.stats.population = mask.iter().map(|m| m.count_ones() as usize).sum();
            self.pack = frame.pack.clone();
            self.params.metric[0] = self.pack.origin[0];
            self.params.metric[1] = self.pack.origin[1];
        }
        // The bend reads the shared world wind grid (`render_wind`).
        self.params.wind[2] = u32::from(frame.wind_response.is_some());
        self.params.wind[3] = frame.wind_response.unwrap_or(0.).to_bits();
        self.params.transform = frame.transform.to_cols_array_2d();
        self.params.domain = [
            frame.config.seed,
            1,
            crate::planet::grass::STEM_ID as u32,
            u32::from(frame.casts_shadows),
        ];
        self.params.shape = [
            [
                frame.config.blade_height_meters[0],
                frame.config.blade_height_meters[1],
                frame.config.stalk_height_meters[0],
                frame.config.stalk_height_meters[1],
            ],
            [
                frame.config.fade()[0],
                frame.config.fade()[1],
                frame.config.stalk_fraction(),
                0.,
            ],
        ];
        self.params.gradient = frame
            .config
            .blade_root_color
            .map_or([0.; 4], |rgb| [rgb[0], rgb[1], rgb[2], 1.]);
        self.params.clumps = frame.config.clumps.map_or([[0.; 4]; 3], |c| c.packed());
        self.shadow_reach = ShadowReach(frame.config.shadow_reach());
        self.params.blade_light = frame
            .config
            .blade_light
            .map_or([0.; 4], |l| [l.translucency, l.sheen, 0., 0.]);
        self.params.waves = gust_wave_params(frame, wind);
        self.params.contact = frame.contact;
        Ok(())
    }
    pub fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        camera: &crate::model::Camera,
        width: u32,
        height: u32,
        light: &crate::model::Light,
        player_contact: bool,
    ) {
        let started = std::time::Instant::now();
        let transform = Mat4::from_cols_array_2d(&self.params.transform);
        let eye = transform
            .inverse()
            .transform_point3(Vec3::from(camera.position));
        let vp = Mat4::perspective_rh(
            camera.fov_degrees.to_radians(),
            width as f32 / height as f32,
            0.05,
            10000.,
        ) * Mat4::look_at_rh(
            Vec3::from(camera.position),
            Vec3::from(camera.target),
            Vec3::Y,
        ) * transform;
        let focal = height as f32 / (2. * (camera.fov_degrees.to_radians() * 0.5).tan());
        if !self.stats.buried_by_snow && self.pack.continuous.is_some() {
            self.params.metric[3] = focal;
            queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&self.params));
        }
        let mut groups: [Vec<[u32; 4]>; LEVELS] = Default::default();
        let mut shadows: [Vec<[u32; 4]>; LEVELS] = Default::default();
        let cast = !self.stats.buried_by_snow && (self.params.domain[1] == 0 || self.params.domain[3] != 0);
        let shadow_vp = cast
            .then(|| crate::render::shadow_view_projection(light))
            .flatten()
            .map(|m| m * transform);
        let player = transform.inverse().transform_point3(Vec3::ZERO);
        let tallest = self.params.shape[0].into_iter().fold(0., f32::max);
        let wind_margin = if self.params.wind[2] > 0 || self.stats.hydraulic_bend { tallest * 0.5 } else { 0. };
        let contact_margin = tallest * self.params.clumps[0][2].max(1.) * 1.12;
        let bounds = if self.stats.buried_by_snow { &[][..] } else { self.bounds.as_slice() };
        for (i, b) in bounds.iter().enumerate() {
            let Some((lo, hi)) = b else { continue };
            // A contacted tip can enter the frustum from a neighbouring block.
            // Expand only blocks within reach of the moving player volume.
            let margin = if player_contact && player.distance_squared(player.clamp(*lo, *hi)) < 25. {
                contact_margin
            } else {
                wind_margin
            };
            let lo = &(*lo - Vec3::splat(margin));
            let hi = &(*hi + Vec3::splat(margin));
            let in_view = visible(*lo, *hi, vp);
            // This diagnostic selection is approximate, not a certified appearance bound.
            let d = (eye - eye.clamp(*lo, *hi)).length().max(0.1);
            if self.params.domain[1] > 0 && d > self.params.shape[1][1] {
                continue;
            }
            let metric = d / focal;
            let level = if metric < 0.002 {
                0
            } else if metric < 0.012 {
                1
            } else if metric < 0.045 {
                2
            } else if metric < 0.13 {
                3
            } else if metric < 0.4 {
                4
            } else {
                5
            };
            let command = [
                i as u32,
                i as u32 % self.pack.tiles[0],
                i as u32 / self.pack.tiles[0],
                level as u32,
            ];
            if in_view {
                if let Some(c) = &self.pack.continuous {
                    let far =
                        ((eye - (*lo + *hi) * 0.5).length() + (*hi - *lo).length() * 0.5) / focal;
                    for (l, group) in groups.iter_mut().enumerate() {
                        let low = if l == 0 {
                            0.
                        } else {
                            c.thresholds[l - 1] * (1. - c.blend)
                        };
                        let high = if l == LEVELS - 1 {
                            f32::INFINITY
                        } else {
                            c.thresholds[l] * (1. + c.blend)
                        };
                        if metric <= high && far >= low {
                            let mut command = command;
                            command[3] = l as u32;
                            group.push(command);
                        }
                    }
                } else {
                    groups[level].push(command);
                }
            }
            if let Some(shadow_vp) = shadow_vp
                && (self.params.domain[1] == 0 || d <= self.shadow_reach.0)
                && visible(*lo, *hi, shadow_vp)
            {
                let mut command = command;
                // Blade shadows come from the coarsest template: a sun shadow
                // map texel spans many blade segments, and the finest kept
                // levels drew three times the triangles for the same shadow.
                let l = LEVELS - 1;
                command[3] = l as u32;
                shadows[l].push(command);
            }
        }
        let mut data = Vec::new();
        self.stats.selected_sites = 0;
        self.stats.triangles = 0;
        self.stats.draws = 0;
        for (l, g) in groups.into_iter().enumerate() {
            let start = data.len() as u32;
            let n = (SIDE / self.pack.levels[l].stride).pow(2) as usize;
            self.stats.selected_sites += g.len() * n;
            self.stats.triangles += g.len() * n * self.pack.levels[l].vertices.len() / 3;
            data.extend(g);
            self.ranges[l] = start..data.len() as u32;
            self.stats.draws += usize::from(!self.ranges[l].is_empty());
        }
        self.stats.visible_blocks = data.len();
        self.stats.block_upload_bytes = data.len() * 16;
        if !data.is_empty() {
            queue.write_buffer(&self.blocks, 0, bytemuck::cast_slice(&data));
        }
        data.clear();
        self.stats.shadow_triangles = 0;
        for (l, g) in shadows.into_iter().enumerate() {
            self.stats.shadow_triangles += g.len()
                * (SIDE / self.pack.levels[l].stride).pow(2) as usize
                * self.pack.levels[l].vertices.len()
                / 3;
            let start = data.len() as u32;
            data.extend(g);
            self.shadow_ranges[l] = start..data.len() as u32;
        }
        if !data.is_empty() {
            queue.write_buffer(&self.shadow_blocks, 0, bytemuck::cast_slice(&data));
        }
        self.stats.shadow_blocks = data.len();
        self.stats.casts_shadows = shadow_vp.is_some();
        if let Some(c) = &mut self.compaction {
            c.prepare(queue, camera.position, &self.ranges);
            self.stats.compaction = Some(c.stats.clone());
            if c.stats.active {
                self.stats.draws = LEVELS;
            }
        }
        self.stats.cpu_prepare_ms = started.elapsed().as_secs_f64() * 1000.;
    }
    pub fn compact_active(&self) -> bool {
        self.compaction.as_ref().is_some_and(|c| c.stats.active)
    }
    pub fn encode_compaction(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        stage: usize,
        timing: Option<wgpu::ComputePassTimestampWrites<'_>>,
    ) {
        if let Some(c) = &self.compaction {
            c.encode_stage(encoder, stage, timing);
        }
    }
    pub fn capture_compaction(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<()> {
        if let Some(c) = &mut self.compaction {
            c.diagnostic(device, queue)?;
            self.stats.compaction = Some(c.stats.clone());
        }
        Ok(())
    }
    pub fn set_reverse_depth(&mut self, reverse: bool) {
        self.reverse_depth = reverse;
        self.stats.reversed_depth = reverse;
    }
    /// `wind` is the shared world wind grid (`render_wind`), at group 2.
    pub fn draw<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        scene: &'a wgpu::BindGroup,
        wind: &'a wgpu::BindGroup,
        shadow: bool,
    ) {
        if self.stats.buried_by_snow { return; }
        if !shadow && let (Some(buffer), Some(pipelines)) = (&self.meadow, &self.meadow_pipelines) {
            pass.set_pipeline(&pipelines[usize::from(self.reverse_depth)]);
            pass.set_bind_group(0, scene, &[]);
            pass.set_bind_group(1, &self.bind, &[]);
            pass.set_bind_group(crate::render_wind::GROUP, wind, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..self.stats.meadow_tufts as u32);
        }
        pass.set_pipeline(if shadow {
            &self.shadow
        } else if self.compact_active() {
            &self.compact_pipelines.as_ref().unwrap()[usize::from(self.reverse_depth)]
        } else if self.reverse_depth {
            &self.reverse_pipeline
        } else {
            &self.pipeline
        });
        pass.set_bind_group(0, scene, &[]);
        pass.set_bind_group(
            1,
            if shadow {
                &self.shadow_bind
            } else {
                &self.bind
            },
            &[],
        );
        pass.set_bind_group(crate::render_wind::GROUP, wind, &[]);
        if let Some(indices) = &self.indices {
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        }
        if !shadow && self.compact_active() {
            let c = self.compaction.as_ref().unwrap();
            // The selection zeroes whichever path it did not choose this frame.
            for level in 0..LEVELS {
                pass.draw_indexed_indirect(&c.args, level as u64 * 32);
            }
            if c.stats.organ_draws > 0 {
                pass.set_pipeline(
                    &self.compact_pipelines.as_ref().unwrap()[2 + usize::from(self.reverse_depth)],
                );
                if let Some(indices) = &c.organ_indices {
                    pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                }
                for slot in 0..u64::from(c.stats.organ_draws) {
                    pass.draw_indexed_indirect(&c.args, (LEVELS as u64 + slot) * 32);
                }
            }
            return;
        }
        if !self.shared_instances {
            pass.set_vertex_buffer(
                0,
                if shadow {
                    self.shadow_blocks.slice(..)
                } else {
                    self.blocks.slice(..)
                },
            );
        }
        for (l, range) in (if shadow {
            &self.shadow_ranges
        } else {
            &self.ranges
        })
        .iter()
        .enumerate()
        {
            if !range.is_empty() {
                if self.indices.is_some() {
                    let instances = if self.shared_instances {
                        range.start * SIDE * SIDE..range.end * SIDE * SIDE
                    } else {
                        range.clone()
                    };
                    pass.draw_indexed(self.index_ranges[l].clone(), 0, instances);
                } else {
                    pass.draw(
                        0..self.pack.levels[l].vertices.len() as u32
                            * (SIDE / self.pack.levels[l].stride).pow(2),
                        range.clone(),
                    );
                }
            }
        }
    }
}
