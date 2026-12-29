//! Source-owned appearance, local clocks and explicit surface renewal history.
use super::*;
use crate::materials::{
    anatomy::{Domain, Evolution, Segment},
    recipe::{Procedural, Recipe as MaterialRecipe},
};
use std::sync::{Mutex, OnceLock};

type FieldCache = Vec<(String, Procedural)>;
static FIELD_CACHE: OnceLock<Mutex<FieldCache>> = OnceLock::new();

/// Shared, mipmapped bark in rest space. It does not search the organ graph
/// per fragment. Fiber projection follows the authored axes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BarkMaterial {
    pub recipe: MaterialRecipe,
    pub resolution: u16,
}

impl BarkMaterial {
    pub(crate) fn validate(&self) -> Result<()> {
        use crate::materials::recipe::Mapping;
        let p = Procedural::runtime(self.recipe.clone());
        p.validate()?;
        if !matches!(
            self.recipe.mapping,
            Mapping::Mesh | Mapping::Triplanar | Mapping::Fiber { .. }
        ) || self.recipe.unique_instances
            || p.translucent()
            || !matches!(self.resolution, 16 | 32 | 64 | 128 | 256 | 512 | 1024)
        {
            return Err(invalid(
                "Fixed bark requires an opaque mesh, triplanar or fiber field",
            ));
        }
        Ok(())
    }

    pub(super) fn follows_axes(&self) -> bool {
        matches!(
            self.recipe.mapping,
            crate::materials::recipe::Mapping::Fiber { .. }
        )
    }

    pub(super) fn build(&self) -> Result<Arc<Procedural>> {
        let key = serde_json::to_string(&(&self.recipe, Some(self.resolution)))
            .map_err(|error| invalid(error.to_string()))?;
        let mut cache = FIELD_CACHE
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .map_err(|_| invalid("Surface cache unavailable"))?;
        if let Some((_, material)) = cache.iter().find(|(cached, _)| *cached == key) {
            return Ok(Arc::new(material.clone()));
        }
        let material = Procedural::runtime(self.recipe.clone()).bake(self.resolution)?;
        if cache.len() >= 2 {
            cache.remove(0);
        }
        cache.push((key, material.clone()));
        Ok(Arc::new(material))
    }
}
/// Reuse a validated, loaded fixed field when only the 3D coating changes.
pub(crate) fn remember_field(profile: &Profile, current: &Procedural) -> Result<()> {
    let mut base = current.clone();
    base.recipe.anatomy = None;
    if base.recipe != profile.material
        || base.fixed.as_ref().map(|f| f.resolution) != profile.resolution
    {
        return Ok(());
    }
    let key = serde_json::to_string(&(&profile.material, profile.resolution))
        .map_err(|e| invalid(e.to_string()))?;
    let mut cache = FIELD_CACHE
        .get_or_init(|| Mutex::new(vec![]))
        .lock()
        .map_err(|_| invalid("Surface cache unavailable"))?;
    if !cache.iter().any(|(k, _)| k == &key) {
        if cache.len() >= 2 {
            cache.remove(0);
        }
        cache.push((key, base));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Renewal {
    pub id: String,
    pub organ: String,
    pub year: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub material: MaterialRecipe,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moss: Option<crate::materials::moss::Moss>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub continuous_frames: bool,
    pub evolution: Evolution,
    pub blend_m: f32,
    pub initial_radius_m: f32,
    pub resolution: Option<u16>,
    #[serde(default)]
    pub diagnostic: bool,
    #[serde(default)]
    pub renewals: Vec<Renewal>,
}
fn is_false(value: &bool) -> bool {
    !*value
}
impl Profile {
    pub fn validate(&self, source: &Source) -> Result<()> {
        if self.material.anatomy.is_some()
            || self.material.mapping != crate::materials::recipe::Mapping::Planar
        {
            return Err(invalid(
                "Source surface requires a planar local material, without a derived anatomy domain",
            ));
        }
        Procedural::runtime(self.material.clone()).validate()?;
        if let Some(moss) = &self.moss {
            moss.validate()?;
        }
        if self.material.relief != crate::materials::recipe::Relief::Bump
            || !self.initial_radius_m.is_finite()
            || self.initial_radius_m <= 0.
            || self.renewals.len() > 1024
            || self
                .resolution
                .is_some_and(|r| !matches!(r, 16 | 32 | 64 | 128 | 256 | 512 | 1024))
        {
            return Err(invalid(
                "Invalid source surface sampling/initial radius/renewal budget",
            ));
        }
        self.evolution.validate()?;
        if !self.blend_m.is_finite() || self.blend_m <= 0. {
            return Err(invalid(
                "Surface blend distance must be finite and positive",
            ));
        }
        let mut ids = BTreeSet::new();
        for event in &self.renewals {
            if !identifier(&event.id)
                || !ids.insert(&event.id)
                || !event.year.is_finite()
                || event.year < 0.
                || event.organ.is_empty()
                || event.organ.len() > 512
                || !event.organ.is_ascii()
                || source
                    .organs
                    .iter()
                    .any(|o| o.id == event.organ && !matches!(o.shape, Shape::Axis { .. }))
            {
                return Err(invalid(
                    "Surface renewals require unique IDs, woody organ addresses and finite nonnegative dates; absent historical organs remain archived",
                ));
            }
        }
        Ok(())
    }
}
pub(super) fn clock(
    recipe: &Recipe,
    organ: usize,
    u: f64,
    radius: f64,
    profile: &Profile,
    clocks: &super::surface_clocks::Clocks,
) -> ([f32; 2], f32) {
    (
        clocks.age(&recipe.source.organs[organ].id, u),
        (radius / profile.initial_radius_m as f64).ln().max(0.) as f32,
    )
}
pub(super) fn build(
    recipe: &Recipe,
    poses: &[bake::Pose],
    skin: Option<&wood_bundle::Skin>,
) -> Result<Option<Procedural>> {
    let Some(profile) = &recipe.settings.surface else {
        return Ok(None);
    };
    let clocks = super::surface_clocks::Clocks::new(recipe, profile)?;
    let mut segments = skin.map_or_else(Vec::new, |s| {
        s.material_segments(poses, recipe, profile, &clocks)
    });
    let mut group = segments.iter().map(|s| s.group).max().map_or(0, |g| g + 1);
    for (i, p) in poses.iter().enumerate() {
        if p.width > 0. || skin.is_some_and(|s| s.axes[i]) {
            continue;
        }
        let count = p.samples.len() - 1;
        let mut arc = 0.;
        for (k, pair) in p.samples.windows(2).enumerate() {
            let length = pair[0].p.distance(pair[1].p);
            if length < 1e-6 {
                continue;
            }
            let tangent = (pair[1].p.as_vec3() - pair[0].p.as_vec3()).normalize();
            let original = pair[0].n.as_vec3();
            let normal = (original - tangent * original.dot(tangent)).normalize();
            let u0 = k as f64 / count as f64;
            let u1 = (k + 1) as f64 / count as f64;
            let r0 = p.radius_at(&recipe.source, u0).0;
            let r1 = p.radius_at(&recipe.source, u1).0;
            let (c0, g0) = clock(recipe, p.source, u0, r0, profile, &clocks);
            let (c1, g1) = clock(recipe, p.source, u1, r1, profile, &clocks);
            segments.push(Segment {
                organ: recipe.source.organs[p.source].id.clone(),
                group,
                a: pair[0].p.as_vec3().to_array(),
                b: pair[1].p.as_vec3().to_array(),
                normal: normal.to_array(),
                radii: [r0 as f32, r1 as f32],
                arc: [arc as f32, (arc + length) as f32],
                age: [c0[0], c1[0]],
                surface_age: [c0[1], c1[1]],
                growth: [g0, g1],
            });
            arc += length;
        }
        group += 1;
    }
    let mut domain = Domain::new(
        segments,
        profile.blend_m,
        profile.evolution.clone(),
        profile.diagnostic,
    );
    domain.continuous_frames = profile.continuous_frames;
    domain.moss = profile.moss.clone();
    domain.validate()?;
    // Cache only the reusable 2D field. Derived anatomy/clocks belong to this snapshot.
    let key = serde_json::to_string(&(&profile.material, profile.resolution))
        .map_err(|e| invalid(e.to_string()))?;
    let mutex = FIELD_CACHE.get_or_init(|| Mutex::new(vec![]));
    let cached = mutex
        .lock()
        .map_err(|_| invalid("Surface cache unavailable"))?
        .iter()
        .find(|(k, _)| k == &key)
        .map(|(_, p)| p.clone());
    let mut material = if let Some(p) = cached {
        p
    } else {
        let p = Procedural::runtime(profile.material.clone());
        p.validate()?;
        let p = if let Some(r) = profile.resolution {
            p.bake(r)?
        } else {
            p
        };
        let mut cache = mutex
            .lock()
            .map_err(|_| invalid("Surface cache unavailable"))?;
        if cache.len() >= 2 {
            cache.remove(0);
        }
        cache.push((key, p.clone()));
        p
    };
    material.recipe.anatomy = Some(Arc::new(domain));
    material.validate()?;
    Ok(Some(material))
}

pub(crate) fn compile_material(recipe: &Recipe) -> Result<Procedural> {
    let poses = bake::poses(recipe)?;
    let skin = wood_bundle::Skin::new(&poses, recipe)?;
    build(recipe, &poses, skin.as_ref())?.ok_or_else(|| invalid("No source surface profile"))
}
