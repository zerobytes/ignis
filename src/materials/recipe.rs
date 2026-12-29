//! Deterministic, periodic surface fields shared by fixed baking and live materials.
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, OnceLock, Weak};

type FixedCache = Vec<(Recipe, u16, Weak<Vec<Sample>>)>;
static FIXED_CACHE: OnceLock<Mutex<FixedCache>> = OnceLock::new();

pub const VERSION: u16 = 1;
pub const MAX_LAYERS: usize = 8;
pub const MAX_FILE_BYTES: usize = 96 * 1024 * 1024;
pub const FIBER_SCENE_VERSION: u32 = 123;

/// Material coordinates supplied by a source, independent of its vertex layout.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Mapping {
    #[default]
    Planar,
    /// Rest X/Z encode a circular frame; rest Y is longitudinal distance.
    Fiber { repeats: u16 },
    /// Seam-free source-rest projection, with weights from the rest surface normal.
    Triplanar,
    /// Metric projections on the rest mesh, Y up on both vertical planes.
    /// Each plane carries its own relief and parallax footprint.
    Mesh,
}
impl Mapping {
    fn is_planar(&self) -> bool {
        *self == Self::Planar
    }
}

#[repr(C)]
#[derive(
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    JsonSchema,
    PartialEq,
    bytemuck::Pod,
    bytemuck::Zeroable,
)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    /// Linear base-color multiplier and perceptual roughness.
    pub color_roughness: [f32; 4],
    /// Metalness, normalized height, opacity, indirect occlusion.
    pub response: [f32; 4],
    /// Linear emission RGB and thin-surface diffuse transmission.
    pub emission: [f32; 4],
}
impl Default for Sample {
    fn default() -> Self {
        Self {
            color_roughness: [1., 1., 1., 0.7],
            response: [0., 0.5, 1., 1.],
            emission: [0.; 4],
        }
    }
}
impl Sample {
    fn valid(&self) -> bool {
        self.color_roughness[..3]
            .iter()
            .all(|v| v.is_finite() && (0. ..=2.).contains(v))
            && self.color_roughness[3].is_finite()
            && (0.2..=1.).contains(&self.color_roughness[3])
            && self
                .response
                .iter()
                .all(|v| v.is_finite() && (0. ..=1.).contains(v))
            && self.emission[..3]
                .iter()
                .all(|v| v.is_finite() && (0. ..=64.).contains(v))
            && self.emission[3].is_finite()
            && (0. ..=1.).contains(&self.emission[3])
            && (self.response[0] == 0. || self.emission[3] == 0.)
    }
    pub fn mix(self, b: Self, t: f32) -> Self {
        fn blend(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
        }
        Self {
            color_roughness: blend(self.color_roughness, b.color_roughness, t),
            response: blend(self.response, b.response, t),
            emission: blend(self.emission, b.emission, t),
        }
    }
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    #[default]
    Noise,
    Ridged,
    Cells,
    Bricks,
    Waves,
    Moss,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub field: Field,
    pub frequency: [u16; 2],
    pub seed: u32,
    pub octaves: u8,
    pub warp: f32,
    #[serde(
        default = "default_warp_frequency",
        skip_serializing_if = "is_default_warp_frequency"
    )]
    pub warp_frequency: [u16; 2],
    pub threshold: [f32; 2],
    pub strength: f32,
    pub invert: bool,
    pub target: Sample,
}
fn default_warp_frequency() -> [u16; 2] {
    [2, 2]
}
fn is_default_warp_frequency(value: &[u16; 2]) -> bool {
    *value == [2, 2]
}
impl Default for Layer {
    fn default() -> Self {
        Self {
            field: Field::Noise,
            frequency: [8, 8],
            seed: 0,
            octaves: 3,
            warp: 0.,
            warp_frequency: default_warp_frequency(),
            threshold: [0., 1.],
            strength: 1.,
            invert: false,
            target: Sample::default(),
        }
    }
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Relief {
    #[default]
    Bump,
    Parallax,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NormalFilter {
    #[default]
    Screen,
    Pixel,
}
fn screen_normals(filter: &NormalFilter) -> bool {
    *filter == NormalFilter::Screen
}
fn no_edge(value: &f32) -> bool {
    *value == 0.
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Arc<super::fields::Graph>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coatings: Vec<super::coating::Coating>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptive: Option<super::adaptive::Settings>,
    #[serde(default, skip_serializing_if = "no_edge")]
    pub edge_darkening: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anti_tiling: Option<super::stochastic::Settings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anatomy: Option<Arc<super::anatomy::Domain>>,
    #[serde(default, skip_serializing_if = "Mapping::is_planar")]
    pub mapping: Mapping,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marble: Option<super::marble::Marble>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rock: Option<super::rock::Rock>,
    #[serde(default, skip_serializing_if = "screen_normals")]
    pub normal_filter: NormalFilter,
    pub seed: u32,
    /// Stable instance-ID variation is evaluated only in runtime mode.
    pub unique_instances: bool,
    pub plane: super::Plane,
    /// Repeat size in rest-material units; identity instance units are metres.
    pub tile_size: [f32; 2],
    pub base: Sample,
    pub layers: Vec<Layer>,
    pub height_m: f32,
    pub relief: Relief,
    pub view_steps: u8,
    pub shadow_steps: u8,
}
impl Default for Recipe {
    fn default() -> Self {
        Self {
            fields: None,
            coatings: vec![],
            adaptive: None,
            edge_darkening: 0.,
            anti_tiling: None,
            anatomy: None,
            mapping: Mapping::Planar,
            marble: None,
            rock: None,
            normal_filter: NormalFilter::Screen,
            seed: 1,
            unique_instances: false,
            plane: super::Plane::Xy,
            tile_size: [1.; 2],
            base: Sample::default(),
            layers: vec![],
            height_m: 0.,
            relief: Relief::Bump,
            view_steps: 16,
            shadow_steps: 8,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Fixed {
    pub resolution: u16,
    /// Complete box-filtered mip chain, largest first, texel centers, wrap repeat.
    pub samples: Arc<Vec<Sample>>,
}

/// Derived detail for a planar terrain atlas. Its base height channel carries
/// the blend mask and the source image uses a separate, repeating UV domain.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanarOverlay {
    pub(crate) program: Arc<Procedural>,
    pub(crate) coordinates: [f32; 4],
}

const PLANAR_OVERLAY: u32 = 1 << 31;
const PLANAR_OVERLAY_WORDS: u64 = 5;
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Procedural {
    pub version: u16,
    pub recipe: Recipe,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<Fixed>,
}
impl Procedural {
    pub fn runtime(recipe: Recipe) -> Self {
        Self {
            version: VERSION,
            recipe,
            fixed: None,
        }
    }
    pub fn validate(&self) -> Result<()> {
        let r = &self.recipe;
        if let Some(domain) = &r.anatomy {
            domain.validate()?;
            if r.relief != Relief::Bump || !r.mapping.is_planar() {
                return Err(invalid(
                    "Anatomical charts require bump relief and planar local fields",
                ));
            }
        }
        if matches!(r.mapping, Mapping::Fiber { repeats: 0 }) {
            return Err(invalid(
                "Fiber mapping requires a positive integer repeat count",
            ));
        }
        if let Some(graph) = &r.fields {
            if r.adaptive.is_none() {return Err(invalid("Surface fields require adaptive mapping"));}
            graph.validate()?;
        }
        if !r.coatings.is_empty() {
            if r.adaptive.is_none() || r.coatings.len() > 2 {
                return Err(invalid("Up to two coatings require adaptive mesh mapping"));
            }
            for c in &r.coatings {
                c.validate()?;
            }
        }
        if let Some(s) = r.adaptive {
            s.validate()?;
            if r.mapping != Mapping::Mesh {
                return Err(invalid("Adaptive materials require mesh mapping"));
            }
        }
        if r.mapping == Mapping::Mesh
            && (r.base.response[2] != 1. || r.layers.iter().any(|l| l.target.response[2] != 1.)
                || self.fixed.as_ref().is_some_and(|f| f.samples.iter().any(|s| s.response[2] != 1.)))
        {
            return Err(invalid("Mesh projection requires an opaque material"));
        }
        if r.mapping == Mapping::Triplanar
            && (r.anatomy.is_some()
                || r.relief != Relief::Bump
                || r.base.response[2] != 1.
                || r.layers.iter().any(|l| l.target.response[2] != 1.))
        {
            return Err(invalid(
                "Triplanar material mapping requires opaque bump relief without anatomical charts",
            ));
        }
        if !r.edge_darkening.is_finite()
            || !(0. ..=1.).contains(&r.edge_darkening)
            || (r.edge_darkening > 0. && r.mapping != Mapping::Triplanar)
        {
            return Err(invalid(
                "Edge darkening requires0..1 strength and a triplanar coating",
            ));
        }
        if let Some(settings) = &r.anti_tiling {
            settings.validate()?;
            if r.anatomy.is_some()
                || matches!(r.mapping, Mapping::Fiber { .. })
                || r.relief != Relief::Bump
                || r.base.response[2] != 1.
                || r.layers.iter().any(|l| l.target.response[2] != 1.)
            {
                return Err(invalid(
                    "Stochastic tiling requires opaque bump relief and planar/triplanar coordinates",
                ));
            }
        }
        if let Some(m) = &r.marble {
            m.validate()?;
        }
        if let Some(rock) = &r.rock {
            rock.validate()?;
        }
        if r.marble.is_some() && r.rock.is_some() {
            return Err(invalid(
                "A recipe can contain one mineral program; use ordered layers for overlays",
            ));
        }
        if self.version != VERSION
            || r.layers.len() > MAX_LAYERS
            || !r.base.valid()
            || r.tile_size
                .iter()
                .any(|v| !v.is_finite() || !(0.001..=10000.).contains(v))
            || !r.height_m.is_finite()
            || !(0. ..=0.25).contains(&r.height_m)
            || !(8..=48).contains(&r.view_steps)
            || r.shadow_steps > 24
        {
            return Err(invalid(
                "Material recipe1 requires <=8 layers, valid channels, tile0.001..10000, height0..0.25m, view steps8..48 and shadow steps0..24",
            ));
        }
        for l in &r.layers {
            if !l.target.valid()
                || l.frequency
                    .iter()
                    .any(|f| !(1..=if l.field == Field::Moss { 256 } else { 64 }).contains(f))
                || l.warp_frequency.iter().any(|f| !(1..=64).contains(f))
                || !(1..=4).contains(&l.octaves)
                || !l.warp.is_finite()
                || !(0. ..=1.).contains(&l.warp)
                || l.threshold
                    .iter()
                    .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
                || l.threshold[0] >= l.threshold[1]
                || !l.strength.is_finite()
                || !(0. ..=1.).contains(&l.strength)
            {
                return Err(invalid(
                    "Invalid procedural layer: field frequency1..64 (moss1..256), warp frequency1..64, octaves1..4, ordered mask0..1, warp/strength0..1",
                ));
            }
        }
        let metal = r
            .marble
            .as_ref()
            .is_some_and(|m| m.gold_strength * m.gold_metallic > 0.)
            || r.base.response[0] > 0.
            || r.layers.iter().any(|l| l.target.response[0] > 0.);
        let transmission =
            r.base.emission[3] > 0. || r.layers.iter().any(|l| l.target.emission[3] > 0.);
        let mut metal = metal;
        let mut transmission = transmission;
        for c in &r.coatings {
            let layer = &c.program.recipe;
            metal |= layer
                .marble
                .as_ref()
                .is_some_and(|m| m.gold_strength * m.gold_metallic > 0.)
                || layer.base.response[0] > 0.
                || layer.layers.iter().any(|l| l.target.response[0] > 0.);
            transmission |= layer.base.emission[3] > 0.
                || layer.layers.iter().any(|l| l.target.emission[3] > 0.);
        }
        if metal && transmission {
            return Err(invalid(
                "Procedural metal and thin transmission cannot be mixed",
            ));
        }
        if let Some(f) = &self.fixed
            && (!matches!(f.resolution, 16 | 32 | 64 | 128 | 256 | 512 | 1024)
                || f.samples.len() != sample_count(f.resolution)
                || f.samples.iter().any(|s| !s.valid())
                || (f.samples.iter().any(|s| s.response[0] > 0.)
                    && f.samples.iter().any(|s| s.emission[3] > 0.)))
        {
            return Err(invalid(
                "Fixed material requires resolution16/32/64/128/256/512/1024 and a complete finite mip chain",
            ));
        }

        Ok(())
    }
    pub fn translucent(&self) -> bool {
        self.fixed.as_ref().map_or_else(
            || {
                self.recipe.base.response[2] < 1.
                    || self
                        .recipe
                        .layers
                        .iter()
                        .any(|l| l.strength > 0. && l.target.response[2] < 1.)
            },
            |f| f.samples.iter().any(|s| s.response[2] < 1.),
        )
    }
    pub fn bake(&self, resolution: u16) -> Result<Self> {
        self.validate()?;
        if !matches!(resolution, 16 | 32 | 64 | 128 | 256 | 512 | 1024) {
            return Err(invalid("Bake resolution must be16/32/64/128/256/512/1024"));
        }
        // Anatomy is applied to the sampled tile afterwards. Its clocks and
        // geometry must not force an identical 2D field to be generated again.
        let mut key = self.recipe.clone();
        key.anatomy = None;
        key.coatings.clear();
        key.fields = None;
        let cache = FIXED_CACHE.get_or_init(|| Mutex::new(vec![]));
        {
            let mut entries = cache
                .lock()
                .map_err(|_| invalid("Fixed material cache unavailable"))?;
            entries.retain(|(_, _, samples)| samples.strong_count() > 0);
            if let Some(samples) = entries
                .iter()
                .find(|(r, n, _)| *n == resolution && r == &key)
                .and_then(|(_, _, s)| s.upgrade())
            {
                return Ok(Self {
                    version: VERSION,
                    recipe: self.recipe.clone(),
                    fixed: Some(Fixed {
                        resolution,
                        samples,
                    }),
                });
            }
        }
        let n = usize::from(resolution);
        let mut samples = Vec::with_capacity(sample_count(resolution));
        for y in 0..n {
            for x in 0..n {
                // Four strata suppress fine-field aliasing in the first mip.
                let mut s = Sample::zeroed_value();
                for dy in [0.25, 0.75] {
                    for dx in [0.25, 0.75] {
                        let v = self
                            .recipe
                            .evaluate([(x as f32 + dx) / n as f32, (y as f32 + dy) / n as f32], 0.);
                        s.add_scaled(v, 0.25);
                    }
                }
                samples.push(s);
            }
        }
        let mut size = n;
        let mut start = 0;
        while size > 1 {
            let next = size / 2;
            for y in 0..next {
                for x in 0..next {
                    let at = start + 2 * y * size + 2 * x;
                    let a = samples[at].mix(samples[at + 1], 0.5);
                    let b = samples[at + size].mix(samples[at + size + 1], 0.5);
                    samples.push(a.mix(b, 0.5));
                }
            }
            start += size * size;
            size = next;
        }
        let mut samples = Arc::new(samples);
        {
            let mut entries = cache
                .lock()
                .map_err(|_| invalid("Fixed material cache unavailable"))?;
            entries.retain(|(_, _, samples)| samples.strong_count() > 0);
            if let Some(existing) = entries
                .iter()
                .find(|(r, n, _)| *n == resolution && r == &key)
                .and_then(|(_, _, s)| s.upgrade())
            {
                samples = existing;
            } else {
                entries.push((key, resolution, Arc::downgrade(&samples)));
            }
        }
        Ok(Self {
            version: VERSION,
            recipe: self.recipe.clone(),
            fixed: Some(Fixed {
                resolution,
                samples,
            }),
        })
    }
    pub fn sample(&self, uv: [f32; 2], footprint: f32) -> Sample {
        self.recipe.anti_tiling.as_ref().map_or_else(
            || self.sample_tile(uv, footprint),
            |s| s.sample(self, uv, footprint),
        )
    }
    pub(super) fn sample_tile(&self, uv: [f32; 2], footprint: f32) -> Sample {
        if let Some(f) = &self.fixed {
            f.sample(uv, footprint)
        } else {
            self.recipe.evaluate(uv, footprint)
        }
    }
    pub fn height_m(&self) -> f32 {
        self.recipe
            .anatomy
            .as_ref()
            .and_then(|d| d.moss.as_ref())
            .filter(|m| m.coverage > 0.)
            .map_or(self.recipe.height_m, |m| {
                self.recipe.height_m.max(m.height_span_m())
            })
    }
    pub fn sample_rest(&self, rest: [f32; 3], footprint: f32) -> Sample {
        if matches!(self.recipe.mapping, Mapping::Triplanar | Mapping::Mesh) {
            return self.sample_triplanar(rest, [1.; 3], footprint);
        }
        self.recipe.anatomy.as_ref().map_or_else(
            || self.sample(self.recipe.coordinate(rest), footprint),
            |d| d.sample(self, glam::Vec3::from(rest), footprint),
        )
    }
    /// Explicit normal for rest-space queries; sample_rest uses equal weights when absent.
    pub fn sample_triplanar(&self, p: [f32; 3], normal: [f32; 3], footprint: f32) -> Sample {
        self.sample_mesh(p, normal, footprint, [0.; 3])
    }
    /// Coordinates and normal in projection frame, interpolated per-vertex masks.
    pub fn sample_mesh(
        &self,
        p: [f32; 3],
        normal: [f32; 3],
        footprint: f32,
        masks: [f32; 3],
    ) -> Sample {
        let (masks, scores) = super::coating::unpack(masks);
        self.sample_coated(p, normal, footprint, masks, scores)
    }
    /// Full relief span, including additive surface layers, in local meters.
    pub fn coated_span(&self) -> f32 {
        self.recipe
            .coatings
            .iter()
            .fold(self.recipe.height_m, |span, c| span + c.program.height_m())
    }
    pub fn sample_coated(
        &self,
        p: [f32; 3],
        normal: [f32; 3],
        footprint: f32,
        masks: [f32; 3],
        scores: [f32; 2],
    ) -> Sample {
        let scale = normal
            .iter()
            .map(|n| n.abs())
            .fold(0f32, f32::max)
            .max(1e-30);
        let w = normal.map(|n| (n.abs() / scale).powi(4));
        let w = if self.recipe.adaptive.is_some() || masks[2] > 0. {
            w.map(|x| x + (x * x - x) * masks[2])
        } else {
            w
        };
        let total = w.iter().sum::<f32>().max(1e-20);
        let tile = self.recipe.tile_size;
        let fp = footprint / tile[0].min(tile[1]);
        let mut out = Sample::zeroed_value();
        let side = if self.recipe.mapping == Mapping::Mesh {
            [p[2] / tile[0], p[1] / tile[1]]
        } else {
            [p[1] / tile[0], p[2] / tile[1]]
        };
        for (uv, weight) in [
            (side, w[0]),
            ([p[0] / tile[0], p[2] / tile[1]], w[1]),
            ([p[0] / tile[0], p[1] / tile[1]], w[2]),
        ] {
            out.add_scaled(self.sample(uv, fp), weight / total);
        }
        if self.recipe.adaptive.is_some() {
            out = super::adaptive::finish(out, masks);
        }
        if let Some(graph)=&self.recipe.fields {
            if graph.preview.is_some() {
                return Sample { color_roughness:[masks[0],masks[0],masks[0],1.], response:[0.,0.,1.,1.], ..Sample::default() };
            }
            if let Some(volume)=graph.volume {
                out=volume.apply(out,p,footprint,masks,scores);
            }
        }
        if self.recipe.coatings.is_empty() {
            return out;
        }
        let mut rise = out.response[1] * self.recipe.height_m;
        for (coat, score) in self.recipe.coatings.iter().zip(scores) {
            if score <= 0. || coat.strength == 0. {
                continue;
            }
            let layer = coat
                .program
                .sample_mesh(p, normal, footprint, [0., 0., masks[2]]);
            let weight = coat.coverage(score, layer.response[1]);
            rise += weight * layer.response[1] * coat.program.height_m();
            out = out.mix(layer, weight);
        }
        out.response[1] = (rise / self.coated_span().max(1e-8)).clamp(0., 1.);
        out
    }
    pub fn instance(&self, id: &str) -> Option<Self> {
        if self.fixed.is_some() || !self.recipe.unique_instances {
            return None;
        }
        let mut out = self.clone();
        let mut seed = self.recipe.seed ^ 2166136261;
        for b in id.bytes() {
            seed = (seed ^ u32::from(b)).wrapping_mul(16777619);
        }
        out.recipe.seed = seed;
        out.recipe.unique_instances = false;
        Some(out)
    }
}
impl Sample {
    pub(super) fn zeroed_value() -> Self {
        Self {
            color_roughness: [0.; 4],
            response: [0.; 4],
            emission: [0.; 4],
        }
    }
    pub(super) fn scale(mut self, factor: f32) -> Self {
        for i in 0..4 {
            self.color_roughness[i] *= factor;
            self.response[i] *= factor;
            self.emission[i] *= factor;
        }
        self
    }
    pub(super) fn add_scaled(&mut self, b: Self, scale: f32) {
        for i in 0..4 {
            self.color_roughness[i] += b.color_roughness[i] * scale;
            self.response[i] += b.response[i] * scale;
            self.emission[i] += b.emission[i] * scale;
        }
    }
}
pub fn sample_count(mut size: u16) -> usize {
    let mut count = 0;
    while size > 0 {
        count += usize::from(size).pow(2);
        size /= 2;
    }
    count
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub(super) fn hash(x: i32, y: i32, n: [i32; 2], seed: u32) -> f32 {
    let x = x.rem_euclid(n[0]) as u32;
    let y = y.rem_euclid(n[1]) as u32;
    let mut h = x.wrapping_mul(1597334677) ^ y.wrapping_mul(3812015801) ^ seed;
    h = (h ^ (h >> 16)).wrapping_mul(2246822519);
    h = (h ^ (h >> 13)).wrapping_mul(3266489917);
    h ^= h >> 16;
    (h & 16777215) as f32 / 16777215.
}
pub(super) fn noise(uv: [f32; 2], n: [i32; 2], seed: u32) -> f32 {
    let p = [uv[0] * n[0] as f32, uv[1] * n[1] as f32];
    let b = p.map(|p| p.floor() as i32);
    let f = [p[0] - p[0].floor(), p[1] - p[1].floor()].map(|v| v * v * (3. - 2. * v));
    mix(
        mix(
            hash(b[0], b[1], n, seed),
            hash(b[0] + 1, b[1], n, seed),
            f[0],
        ),
        mix(
            hash(b[0], b[1] + 1, n, seed),
            hash(b[0] + 1, b[1] + 1, n, seed),
            f[0],
        ),
        f[1],
    )
}
/// Periodic clusters of curved, asymmetric shoots, evaluated as image fields.
/// Leaflets have a rounded height cross-section rather than a flat stamp.
fn moss_fibres(uv: [f32; 2], n: [i32; 2], seed: u32, aa: f32) -> f32 {
    use glam::Vec2;
    let p = Vec2::new(uv[0] * n[0] as f32, uv[1] * n[1] as f32);
    let base = p.floor().as_ivec2();
    let mut value = 0f32;
    for y in -1..=1 {
        for x in -1..=1 {
            let c = base + glam::IVec2::new(x, y);
            let h = |s| hash(c.x, c.y, n, seed.wrapping_add(s));
            let d = p - c.as_vec2() - Vec2::new(h(11), h(23));
            let radius = d.length();
            // Compact support keeps the complete field inside the 3x3 stencil.
            if radius >= 0.8 {
                continue;
            }
            let mut tuft = 0f32;
            let sprout_count = 2 + (h(101) * 2.) as u32;
            for sprout in 0..sprout_count {
                let channel = 137 + sprout * 293;
                let phase = h(channel) * std::f32::consts::TAU;
                let (sin, cos) = phase.sin_cos();
                let q = Vec2::new(d.x * cos + d.y * sin, -d.x * sin + d.y * cos);
                let extent = 0.30 + 0.30 * h(channel + 1);
                if q.x < -0.04 || q.x > extent + 0.2 {
                    continue;
                }
                let curl = (h(channel + 2) - 0.5) * 0.28;
                let axis = |u: f32| curl * (u / extent).powi(2);
                let stem = (1. - smooth(0.004 - aa, 0.012 + aa, (q.y - axis(q.x)).abs()))
                    * smooth(0., 0.04, q.x)
                    * (1. - smooth(extent * 0.85, extent, q.x));
                let mut shoot = stem * 0.45;
                let leaf_count = 3 + (h(channel + 19) * 3.) as u32;
                for k in 0..leaf_count {
                    for side_index in 0..2u32 {
                        let leaf = channel + 11 + k * 17 + side_index * 83;
                        let side = if side_index == 0 { -1. } else { 1. };
                        let t = extent * (k as f32 + 0.35 + 0.55 * h(leaf)) / leaf_count as f32;
                        let root = Vec2::new(t, axis(t));
                        let direction =
                            Vec2::new(0.35 + 0.6 * h(leaf + 1), side * (0.65 + 0.3 * h(leaf + 2)))
                                .normalize();
                        let across = Vec2::new(-direction.y, direction.x);
                        let v = q - root;
                        let length = (0.08 + 0.10 * h(leaf + 3)) * (1. - 0.25 * t / extent);
                        let along = v.dot(direction) / length;
                        if !(0. ..=1.).contains(&along) {
                            continue;
                        }
                        let width = (0.014 + 0.020 * h(leaf + 4))
                            * (std::f32::consts::PI * along).sin().max(0.).sqrt();
                        let blade = (1.
                            - smooth(width * 0.15 - aa, width + aa + 0.003, v.dot(across).abs()))
                            * smooth(0., 0.12, along)
                            * (1. - smooth(0.75, 1., along));
                        shoot = shoot.max(blade * (0.5 + 0.5 * h(leaf + 5)));
                    }
                }
                tuft = tuft.max(shoot * (0.65 + 0.35 * h(channel + 7)));
            }
            value = value.max(tuft * (1. - smooth(0.65, 0.8, radius)));
        }
    }
    value.clamp(0., 1.)
}
fn field(uv: [f32; 2], n: [i32; 2], seed: u32, kind: Field, aa: f32) -> f32 {
    if kind == Field::Moss {
        return moss_fibres(uv, n, seed, aa);
    }
    if kind == Field::Noise {
        return noise(uv, n, seed);
    }
    if kind == Field::Ridged {
        return 1. - (2. * noise(uv, n, seed) - 1.).abs();
    }
    if kind == Field::Waves {
        return 0.5
            + 0.5
                * (std::f32::consts::TAU * (uv[0] * n[0] as f32 + noise(uv, [2, 2], seed))).sin();
    }
    let mut p = [uv[0] * n[0] as f32, uv[1] * n[1] as f32];
    if kind == Field::Bricks {
        p[0] +=
            0.5 * (p[1].floor() as i32).rem_euclid(2) as f32 * if n[1] % 2 == 0 { 1. } else { 0. };
        let b = p.map(|v| v.floor() as i32);
        let f = p.map(|v| v - v.floor());
        let edge = f[0].min(1. - f[0]).min(f[1].min(1. - f[1]));
        return smooth(0.035 - aa, 0.065 + aa, edge) * (0.7 + 0.3 * hash(b[0], b[1], n, seed));
    }
    let b = p.map(|v| v.floor() as i32);
    let mut first = 100f32;
    let mut second = 100f32;
    for y in -1..=1 {
        for x in -1..=1 {
            let c = [b[0] + x, b[1] + y];
            let dx = p[0] - c[0] as f32 - hash(c[0], c[1], n, seed);
            let dy = p[1] - c[1] as f32 - hash(c[0], c[1], n, seed.wrapping_add(11));
            let d = (dx * dx + dy * dy).sqrt();
            if d < first {
                second = first;
                first = d;
            } else if d < second {
                second = d;
            }
        }
    }
    smooth(0.02 - aa, 0.12 + aa, second - first)
}
impl Recipe {
    pub(crate) fn required_scene_version(&self) -> u32 {
        if self.edge_darkening > 0. {
            return crate::mesh_projection::EDGE_SCENE_VERSION;
        }
        if self.anti_tiling.is_some()
            || self
                .layers
                .iter()
                .any(|l| l.field == Field::Moss && l.frequency.iter().any(|&f| f > 64))
        {
            return super::stochastic::SCENE_VERSION;
        }
        if matches!(self.mapping, Mapping::Triplanar | Mapping::Mesh) || self.layers.iter().any(|l| l.field == Field::Moss)
        {
            return 131;
        }
        if let Some(domain) = &self.anatomy {
            if let Some(moss) = &domain.moss {
                moss.required_scene_version()
            } else if domain.continuous_frames {
                super::anatomy::FRAMED_SCENE_VERSION
            } else {
                super::anatomy::SCENE_VERSION
            }
        } else if !self.mapping.is_planar()
            || self
                .layers
                .iter()
                .any(|l| !is_default_warp_frequency(&l.warp_frequency))
        {
            FIBER_SCENE_VERSION
        } else if self.rock.as_ref().is_some_and(|r| r.version >= 2) {
            super::rock::SCENE_VERSION
        } else if self.rock.is_some() || self.normal_filter != NormalFilter::Screen {
            117
        } else {
            0
        }
    }
    fn program_words(&self) -> usize {
        if self.rock.is_some() {
            super::rock::WORDS
        } else if self.marble.is_some() {
            super::marble::WORDS
        } else {
            0
        }
    }
    pub fn evaluate(&self, uv: [f32; 2], footprint: f32) -> Sample {
        let uv = uv.map(|v| v - v.floor());
        let mut sample = if let Some(rock) = &self.rock {
            rock.evaluate(uv, footprint, self.seed)
        } else {
            self.marble
                .as_ref()
                .map_or(self.base, |m| m.evaluate(uv, footprint, self.seed))
        };
        for l in &self.layers {
            let seed = self.seed.wrapping_add(l.seed);
            let mut q = uv;
            if l.warp > 0. {
                let warp_n = l.warp_frequency.map(i32::from);
                q[0] += l.warp * (noise(uv, warp_n, seed.wrapping_add(11)) - 0.5);
                q[1] += l.warp * (noise(uv, warp_n, seed.wrapping_add(23)) - 0.5);
            }
            let mut value = 0.;
            let mut total = 0.;
            let mut weight = 0.5;
            let mut n = l.frequency.map(i32::from);
            for octave in 0..l.octaves {
                let fp = footprint
                    * n[0].max(n[1]) as f32
                    * (1. + l.warp * 2. * f32::from(l.warp_frequency[0].max(l.warp_frequency[1])));
                let coverage = 1. - smooth(0.25, 0.75, fp);
                let v = if coverage > 0. {
                    field(
                        q,
                        n,
                        seed.wrapping_add(u32::from(octave) * 1013),
                        l.field,
                        fp * 0.5,
                    )
                } else {
                    0.5
                };
                value += weight * mix(0.5, v, coverage);
                total += weight;
                weight *= 0.5;
                n = n.map(|v| v * 2);
            }
            let mut mask = smooth(l.threshold[0], l.threshold[1], value / total);
            if l.invert {
                mask = 1. - mask;
            }
            sample = sample.mix(l.target, mask * l.strength);
        }
        sample
    }
    pub fn coordinate(&self, rest: [f32; 3]) -> [f32; 2] {
        if let Mapping::Fiber { repeats } = self.mapping {
            let phase = if rest[0] * rest[0] + rest[2] * rest[2] > 1e-12 {
                rest[0].atan2(rest[2]) / std::f32::consts::TAU + 0.5
            } else {
                0.5
            };
            return [phase * f32::from(repeats), rest[1] / self.tile_size[1]];
        }
        let q = match self.plane {
            super::Plane::Xy => [rest[0], rest[1]],
            super::Plane::Xz => [rest[0], rest[2]],
            super::Plane::Yz => [rest[1], rest[2]],
        };
        [q[0] / self.tile_size[0], q[1] / self.tile_size[1]]
    }
}
impl Fixed {
    fn level(&self, uv: [f32; 2], level: u32) -> Sample {
        let mut n = usize::from(self.resolution);
        let mut start = 0;
        for _ in 0..level {
            start += n * n;
            n /= 2;
        }
        let p = uv.map(|v| (v - v.floor()) * n as f32 - 0.5);
        let b = p.map(|v| v.floor() as i32);
        let f = p.map(|v| v - v.floor());
        let at = |x: i32, y: i32| {
            self.samples
                [start + y.rem_euclid(n as i32) as usize * n + x.rem_euclid(n as i32) as usize]
        };
        at(b[0], b[1])
            .mix(at(b[0] + 1, b[1]), f[0])
            .mix(at(b[0], b[1] + 1).mix(at(b[0] + 1, b[1] + 1), f[0]), f[1])
    }
    pub fn sample(&self, uv: [f32; 2], footprint: f32) -> Sample {
        let max = self.resolution.ilog2();
        let lod = (footprint * f32::from(self.resolution))
            .max(1.)
            .log2()
            .clamp(0., max as f32);
        let level = lod.floor() as u32;
        self.level(uv, level)
            .mix(self.level(uv, (level + 1).min(max)), lod - level as f32)
    }
}

/// Packed vec4 words: domain, relief, base sample, program metadata, layer records
/// or fixed mip samples. Offsets are transient renderer state, never asset IDs.
pub(crate) fn storage_bytes(
    source: &[super::Material],
    slots: &crate::render::fixed_materials::Slots,
) -> u64 {
    let mut seen = std::collections::BTreeSet::new();
    let mut bytes = 0u64;
    for p in source.iter().flat_map(super::Material::programs) {
        if seen.insert(Arc::as_ptr(p) as usize) {
            bytes = bytes
                .saturating_add(96)
                .saturating_add(p.fixed.as_ref().map_or(
                    (p.recipe.layers.len() * 96 + p.recipe.program_words() * 16) as u64,
                    |f| {
                        if crate::render::fixed_materials::slot(slots, f).is_some() {
                            0
                        } else {
                            (f.samples.len() * 48) as u64
                        }
                    },
                ));
            if p.recipe.anti_tiling.is_some() {
                bytes = bytes.saturating_add(16);
            }
            if let Some(d) = &p.recipe.anatomy {
                bytes = bytes.saturating_add(d.storage_words() as u64 * 16);
            }
        }
    }
    let overlays = source.iter().filter(|m| m.planar_overlays.iter().any(Option::is_some)).count() as u64;
    let coatings=source.iter().filter(|m|m.procedural.as_ref().is_some_and(|p| p.recipe.fields.is_some() || !p.recipe.coatings.is_empty())).count() as u64;
    bytes.saturating_add(overlays * PLANAR_OVERLAY_WORDS * 16).saturating_add(coatings*128).max(16)
}
pub(crate) fn pack(source: &[super::Material]) -> (Vec<super::GpuMaterial>, Vec<[f32; 4]>) {
    pack_gpu(source, &Default::default())
}
pub(crate) fn pack_gpu(
    source: &[super::Material],
    slots: &crate::render::fixed_materials::Slots,
) -> (Vec<super::GpuMaterial>, Vec<[f32; 4]>) {
    let mut data = Vec::new();
    let mut table = Vec::with_capacity(source.len());
    let mut offsets = std::collections::BTreeMap::new();
    for p in source.iter().flat_map(super::Material::programs) {
        let fixed_slot = p
            .fixed
            .as_ref()
            .and_then(|f| crate::render::fixed_materials::slot(slots, f));
        let key = Arc::as_ptr(p) as usize;
        offsets.entry(key).or_insert_with(|| {
            let offset = data.len() as u32;
            let r = &p.recipe;
            data.push([
                if let Mapping::Fiber { repeats } = r.mapping {
                    1. / f32::from(repeats)
                } else {
                    r.tile_size[0]
                },
                r.tile_size[1],
                if r.adaptive.is_some() {
                    6.
                } else if r.mapping == Mapping::Mesh {
                    5.
                } else if r.mapping == Mapping::Triplanar {
                    4.
                } else if !r.mapping.is_planar() {
                    3.
                } else {
                    match r.plane {
                        super::Plane::Xy => 0.,
                        super::Plane::Xz => 1.,
                        super::Plane::Yz => 2.,
                    }
                },
                u8::from(r.relief == Relief::Parallax) as f32,
            ]);
            data.push([
                p.height_m(),
                if r.edge_darkening > 0. {
                    -r.edge_darkening
                } else {
                    f32::from(r.view_steps)
                },
                f32::from(r.shadow_steps),
                u8::from(r.normal_filter == NormalFilter::Pixel) as f32,
            ]);
            data.extend([r.base.color_roughness, r.base.response, r.base.emission]);
            data.push([
                f32::from((r.seed & 65535) as u16),
                r.layers.len() as f32,
                f32::from((r.seed >> 16) as u16),
                if let Some(rock) = &r.rock {
                    if rock.version >= 2 { 3. } else { 2. }
                } else if r.marble.is_some() {
                    1.
                } else {
                    0.
                },
            ]);
            if let Some(slot) = fixed_slot {
                data[offset as usize + 5] = slot;
                if slot[3] > 0.5 {
                    data[offset as usize + 4] = p.fixed.as_ref().unwrap().samples[0].emission;
                }
            } else if let Some(f) = &p.fixed {
                for s in f.samples.iter() {
                    data.extend([s.color_roughness, s.response, s.emission]);
                }
            } else {
                if let Some(rock) = &r.rock {
                    data.extend(rock.packed());
                } else if let Some(m) = &r.marble {
                    data.extend(m.packed());
                }
                for l in &r.layers {
                    data.extend([
                        [
                            match l.field {
                                Field::Noise => 0.,
                                Field::Ridged => 1.,
                                Field::Cells => 2.,
                                Field::Bricks => 3.,
                                Field::Waves => 4.,
                                Field::Moss => 5.,
                            },
                            f32::from(l.frequency[0]),
                            f32::from(l.frequency[1]),
                            f32::from((l.seed & 65535) as u16),
                        ],
                        [
                            f32::from(l.octaves),
                            l.warp,
                            f32::from((l.seed >> 16) as u16),
                            f32::from(l.warp_frequency[0] * 256 + l.warp_frequency[1]),
                        ],
                        [
                            l.threshold[0],
                            l.threshold[1],
                            l.strength,
                            u8::from(l.invert) as f32,
                        ],
                        l.target.color_roughness,
                        l.target.response,
                        l.target.emission,
                    ]);
                }
            }
            if let Some(settings) = &r.anti_tiling {
                let relative = data.len() as u32 - offset + 2;
                data[offset as usize][3] = relative as f32;
                data.push([
                    (settings.seed & 65535) as f32,
                    (settings.seed >> 16) as f32,
                    settings.blend_power,
                    u8::from(settings.rotate) as f32,
                ]);
            }
            let anatomy = if let Some(d) = &r.anatomy {
                let at = data.len() as u32;
                data.extend(d.packed(r.height_m));
                at
            } else {
                0
            };
            [
                if fixed_slot.is_some() {
                    3
                } else if p.fixed.is_some() {
                    2
                } else {
                    1
                },
                offset,
                p.fixed.as_ref().map_or(0, |f| u32::from(f.resolution)),
                anatomy,
            ]
        });
    }
    for material in source {
        let mut gpu = super::GpuMaterial::from(material);
        if let Some(p) = &material.procedural {
            gpu.procedural = offsets[&(Arc::as_ptr(p) as usize)];
            if p.recipe.fields.is_some() || !p.recipe.coatings.is_empty() {
                let at = data.len() as u32;
                for slot in 0..2 {
                    if let Some(c) = p.recipe.coatings.get(slot) {
                        data.push(offsets[&(Arc::as_ptr(&c.program) as usize)].map(|v| v as f32));
                        data.push([c.threshold, c.softness, c.breakup, c.strength]);
                    } else {
                        data.extend([[0.; 4]; 2]);
                    }
                }
                let fields = p.recipe.fields.as_deref();
                let mut words=fields.and_then(|g|g.volume).map_or([[0.;4];4], |v|v.words());
                if fields.is_some_and(|g| g.preview.is_some()) {
                    words[0][0] = -1.;
                }
                data.extend(words);
                gpu.procedural[3] = at | 0x40000000;
            } else if material.planar_overlays.iter().any(Option::is_some) {
                let at = data.len() as u32;
                for overlay in &material.planar_overlays {
                    if let Some(overlay) = overlay {
                        data.push(offsets[&(Arc::as_ptr(&overlay.program) as usize)].map(|v| v as f32));
                        data.push(overlay.coordinates);
                    } else {
                        data.extend([[0.; 4]; 2]);
                    }
                }
                // Integer halves survive the float buffer without precision loss or NaNs.
                let [x, z] = material.planar_overlay_tile;
                data.push([
                    (x & 0xffff) as f32,
                    (z & 0xffff) as f32,
                    (x >> 16) as f32,
                    (z >> 16) as f32,
                ]);
                gpu.procedural[3] = at | PLANAR_OVERLAY;
            }
        }
        table.push(gpu);
    }
    if data.is_empty() {
        data.push([0.; 4]);
    }
    (table, data)
}
