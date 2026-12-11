//! Named registry of influence pieces (extension model, option a).
//!
//! Stages, reception operations, interface factors and emitter kinds are traits
//! registered by name. The engine's own pieces are registered here through the
//! same calls a game makes before loading a scene:
//!
//! ```ignore
//! ignis::influence::registry::register(|r| {
//!     r.stage("my_game.armor_pierce", std::sync::Arc::new(ArmorPierce));
//! });
//! ```
//!
//! Documents refer to pieces by name; validation fails on unknown names.
use super::{
    BP, EmittedComponent, Natures, Polarity, bp, finite,
    pipeline::{Ctx, Work, Works},
    value::{self, EmitContext},
};
use crate::model::{Result, invalid};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock, RwLock, RwLockReadGuard},
};

/// One transform stage of the pipeline (emitter, interface, reception, routing, layers…).
pub trait Stage: Send + Sync {
    fn run(&self, cx: &mut Ctx<'_>, works: &mut Works);
}

/// What one reception rule does to a component, in basis points of its current amount.
#[derive(Clone, Copy, Debug)]
pub struct ReceptionResult {
    /// Share kept on the component (8000 = 80%; above 10000 amplifies).
    pub keep: i64,
    /// Share moved to a new component with another nature and/or polarity.
    pub convert: Option<Conversion>,
    /// Share sent back to the instigator.
    pub reflect: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct Conversion {
    pub natures: Option<u128>,
    pub polarity: Option<Polarity>,
    pub share: i64,
}
pub trait ReceptionOp: Send + Sync {
    fn apply(&self, work: &Work, cx: &Ctx<'_>) -> ReceptionResult;
}
pub trait ReceptionKind: Send + Sync {
    fn compile(
        &self,
        params: &serde_json::Value,
        natures: &Natures,
    ) -> Result<Arc<dyn ReceptionOp>>;
}

/// A contact factor; None when it does not apply to this component.
pub trait InterfaceOp: Send + Sync {
    fn factor(&self, work: &Work, cx: &Ctx<'_>) -> Option<i64>;
}
pub trait InterfaceKind: Send + Sync {
    fn compile(
        &self,
        params: &serde_json::Value,
        natures: &Natures,
    ) -> Result<Arc<dyn InterfaceOp>>;
}

/// A component produced by an emitter, before the pipeline.
#[derive(Clone, Copy, Debug)]
pub struct RawComponent {
    pub amount: i64,
    pub natures: u128,
    pub polarity: Polarity,
    pub bar: Option<u16>,
}
pub trait EmitterGenerator: Send + Sync {
    fn emit(&self, cx: &EmitContext<'_>, out: &mut Vec<RawComponent>);
}
pub trait EmitterKind: Send + Sync {
    fn compile(
        &self,
        params: &serde_json::Value,
        natures: &Natures,
        bars: &BTreeMap<String, u16>,
    ) -> Result<Arc<dyn EmitterGenerator>>;
}

#[derive(Default)]
pub struct Registry {
    stages: BTreeMap<String, Arc<dyn Stage>>,
    receptions: BTreeMap<String, Arc<dyn ReceptionKind>>,
    interfaces: BTreeMap<String, Arc<dyn InterfaceKind>>,
    emitters: BTreeMap<String, Arc<dyn EmitterKind>>,
}
impl Registry {
    pub fn stage(&mut self, name: &str, stage: Arc<dyn Stage>) -> &mut Self {
        self.stages.insert(name.into(), stage);
        self
    }
    pub fn reception_kind(&mut self, name: &str, kind: Arc<dyn ReceptionKind>) -> &mut Self {
        self.receptions.insert(name.into(), kind);
        self
    }
    pub fn interface_kind(&mut self, name: &str, kind: Arc<dyn InterfaceKind>) -> &mut Self {
        self.interfaces.insert(name.into(), kind);
        self
    }
    pub fn emitter_kind(&mut self, name: &str, kind: Arc<dyn EmitterKind>) -> &mut Self {
        self.emitters.insert(name.into(), kind);
        self
    }
    pub fn get_stage(&self, name: &str) -> Option<Arc<dyn Stage>> {
        self.stages.get(name).cloned()
    }
    pub fn reception(&self, name: &str) -> Option<Arc<dyn ReceptionKind>> {
        self.receptions.get(name).cloned()
    }
    pub fn interface(&self, name: &str) -> Option<Arc<dyn InterfaceKind>> {
        self.interfaces.get(name).cloned()
    }
    pub fn emitter(&self, name: &str) -> Option<Arc<dyn EmitterKind>> {
        self.emitters.get(name).cloned()
    }
    pub fn names(&self) -> serde_json::Value {
        serde_json::json!({
            "stages": self.stages.keys().collect::<Vec<_>>(),
            "reception": self.receptions.keys().collect::<Vec<_>>(),
            "interface": self.interfaces.keys().collect::<Vec<_>>(),
            "emitters": self.emitters.keys().collect::<Vec<_>>(),
        })
    }
    fn native() -> Self {
        let mut r = Self::default();
        super::pipeline::register_stages(&mut r);
        r.reception_kind("resist", Arc::new(Factor::Resist))
            .reception_kind("vulnerable", Arc::new(Factor::Vulnerable))
            .reception_kind("immune", Arc::new(Factor::Immune))
            .reception_kind("convert", Arc::new(ConvertKind))
            .reception_kind("reflect", Arc::new(ReflectKind))
            .reception_kind("armor", Arc::new(ArmorKind))
            .reception_kind("scale", Arc::new(ScaleKind))
            .interface_kind("zone", Arc::new(ZoneKind))
            .interface_kind("speed", Arc::new(SpeedKind))
            .emitter_kind("kinetic_impact", Arc::new(KineticKind));
        r
    }
}

fn global() -> &'static RwLock<Registry> {
    static REGISTRY: OnceLock<RwLock<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| RwLock::new(Registry::native()))
}
/// Read access for compilation and inspection.
pub fn registry() -> RwLockReadGuard<'static, Registry> {
    global().read().unwrap_or_else(|e| e.into_inner())
}
/// Register game pieces (or replace engine ones) before loading scenes that use them.
pub fn register(f: impl FnOnce(&mut Registry)) {
    let mut guard = global().write().unwrap_or_else(|e| e.into_inner());
    f(&mut guard);
}

fn params<T: serde::de::DeserializeOwned>(v: &serde_json::Value, what: &str) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|e| invalid(format!("{what}: {e}")))
}
fn natures_of(n: &Natures, v: &[String]) -> Result<u128> {
    n.mask(v)
}

// ---------------------------------------------------------------- reception natives

enum Factor {
    Resist,
    Vulnerable,
    Immune,
}
struct Keep(i64);
impl ReceptionOp for Keep {
    fn apply(&self, _: &Work, _: &Ctx<'_>) -> ReceptionResult {
        ReceptionResult {
            keep: self.0,
            convert: None,
            reflect: 0,
        }
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Percent {
    #[serde(default)]
    percent: f64,
}
impl ReceptionKind for Factor {
    fn compile(&self, p: &serde_json::Value, _: &Natures) -> Result<Arc<dyn ReceptionOp>> {
        let keep = match self {
            Self::Immune => 0,
            Self::Resist => {
                let p: Percent = params(p, "resist")?;
                if !finite(p.percent, 0., 100.) {
                    return Err(invalid("resist percent0..100"));
                }
                BP - bp(p.percent / 100.)
            }
            Self::Vulnerable => {
                let p: Percent = params(p, "vulnerable")?;
                if !finite(p.percent, 0., 10_000.) {
                    return Err(invalid("vulnerable percent0..10000"));
                }
                BP + bp(p.percent / 100.)
            }
        };
        Ok(Arc::new(Keep(keep)))
    }
}

struct ConvertKind;
struct ConvertOp(Conversion);
impl ReceptionOp for ConvertOp {
    fn apply(&self, _: &Work, _: &Ctx<'_>) -> ReceptionResult {
        ReceptionResult {
            keep: BP - self.0.share,
            convert: Some(self.0),
            reflect: 0,
        }
    }
}
impl ReceptionKind for ConvertKind {
    fn compile(&self, p: &serde_json::Value, n: &Natures) -> Result<Arc<dyn ReceptionOp>> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct P {
            #[serde(default)]
            nature: Option<String>,
            #[serde(default)]
            polarity: Option<Polarity>,
            #[serde(default = "h")]
            percent: f64,
        }
        fn h() -> f64 {
            100.
        }
        let p: P = params(p, "convert")?;
        if !finite(p.percent, 0., 100.) || p.nature.is_none() && p.polarity.is_none() {
            return Err(invalid(
                "convert needs a nature and/or polarity and percent0..100",
            ));
        }
        let natures = p
            .nature
            .map(|x| natures_of(n, std::slice::from_ref(&x)))
            .transpose()?;
        Ok(Arc::new(ConvertOp(Conversion {
            natures,
            polarity: p.polarity,
            share: bp(p.percent / 100.),
        })))
    }
}

struct ReflectKind;
struct ReflectOp(i64);
impl ReceptionOp for ReflectOp {
    fn apply(&self, _: &Work, _: &Ctx<'_>) -> ReceptionResult {
        ReceptionResult {
            keep: BP - self.0,
            convert: None,
            reflect: self.0,
        }
    }
}
impl ReceptionKind for ReflectKind {
    fn compile(&self, p: &serde_json::Value, _: &Natures) -> Result<Arc<dyn ReceptionOp>> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct P {
            #[serde(default = "h")]
            percent: f64,
        }
        fn h() -> f64 {
            100.
        }
        let p: P = params(p, "reflect")?;
        if !finite(p.percent, 0., 100.) {
            return Err(invalid("reflect percent0..100"));
        }
        Ok(Arc::new(ReflectOp(bp(p.percent / 100.))))
    }
}

struct ArmorKind;
struct ArmorOp {
    armor: String,
    penetration: Option<String>,
    scale: f64,
}
impl ReceptionOp for ArmorOp {
    fn apply(&self, _: &Work, cx: &Ctx<'_>) -> ReceptionResult {
        let armor = cx
            .target
            .and_then(|t| t.attributes.get(&self.armor))
            .copied()
            .unwrap_or(0.);
        let pen = self.penetration.as_ref().map_or(0., |p| {
            cx.instigator
                .or(cx.causer)
                .and_then(|s| s.attributes.get(p))
                .copied()
                .unwrap_or(0.)
        });
        let armor = (armor - pen).max(0.);
        ReceptionResult {
            keep: crate::influence::bp(self.scale / (self.scale + armor)),
            convert: None,
            reflect: 0,
        }
    }
}
impl ReceptionKind for ArmorKind {
    fn compile(&self, p: &serde_json::Value, _: &Natures) -> Result<Arc<dyn ReceptionOp>> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct P {
            armor: String,
            #[serde(default)]
            penetration: Option<String>,
            #[serde(default = "h")]
            scale: f64,
        }
        fn h() -> f64 {
            100.
        }
        let p: P = params(p, "armor")?;
        if p.armor.is_empty() || !finite(p.scale, 1., 1e6) {
            return Err(invalid("armor: attribute name, scale1..1000000"));
        }
        Ok(Arc::new(ArmorOp {
            armor: p.armor,
            penetration: p.penetration,
            scale: p.scale,
        }))
    }
}

/// Keeps the target's live attribute `target` (damage taken) times the
/// instigator's `instigator` (damage dealt); unset attributes are 1.
struct ScaleKind;
struct ScaleOp {
    target: Option<String>,
    instigator: Option<String>,
}
fn factor(
    name: &Option<String>,
    live: Option<&std::collections::BTreeMap<String, f64>>,
    profile: Option<&crate::influence::CompiledProfile>,
) -> f64 {
    name.as_ref().map_or(1., |n| {
        live.and_then(|a| a.get(n))
            .or_else(|| profile.and_then(|p| p.attributes.get(n)))
            .copied()
            .unwrap_or(1.)
            .clamp(0., 100.)
    })
}
impl ReceptionOp for ScaleOp {
    fn apply(&self, _: &Work, cx: &Ctx<'_>) -> ReceptionResult {
        let f = factor(&self.target, cx.target_attributes, cx.target)
            * factor(
                &self.instigator,
                cx.instigator_attributes,
                cx.instigator.or(cx.causer),
            );
        ReceptionResult {
            keep: crate::influence::bp(f),
            convert: None,
            reflect: 0,
        }
    }
}
impl ReceptionKind for ScaleKind {
    fn compile(&self, p: &serde_json::Value, _: &Natures) -> Result<Arc<dyn ReceptionOp>> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct P {
            #[serde(default)]
            target: Option<String>,
            #[serde(default)]
            instigator: Option<String>,
        }
        let p: P = params(p, "scale")?;
        if p.target.is_none() && p.instigator.is_none()
            || [&p.target, &p.instigator]
                .iter()
                .any(|n| n.as_ref().is_some_and(|n| n.is_empty() || n.len() > 80))
        {
            return Err(invalid("scale: a target or instigator attribute name"));
        }
        Ok(Arc::new(ScaleOp {
            target: p.target,
            instigator: p.instigator,
        }))
    }
}

// ---------------------------------------------------------------- interface natives

struct ZoneKind;
struct ZoneOp {
    min: f32,
    max: f32,
    factor: i64,
    natures: u128,
}
impl InterfaceOp for ZoneOp {
    fn factor(&self, work: &Work, cx: &Ctx<'_>) -> Option<i64> {
        let h = cx.contact_height?;
        (h >= self.min && h <= self.max && cx.compiled.natures.filter(self.natures, work.natures))
            .then_some(self.factor)
    }
}
impl InterfaceKind for ZoneKind {
    fn compile(&self, p: &serde_json::Value, n: &Natures) -> Result<Arc<dyn InterfaceOp>> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        #[allow(dead_code)]
        struct P {
            name: String,
            min_height: f32,
            max_height: f32,
            multiplier: f64,
            #[serde(default)]
            natures: Vec<String>,
        }
        let p: P = params(p, "zone")?;
        if !p.min_height.is_finite()
            || !p.max_height.is_finite()
            || p.max_height < p.min_height
            || !finite(p.multiplier, 0., 100.)
        {
            return Err(invalid("zone: min_height<=max_height, multiplier0..100"));
        }
        Ok(Arc::new(ZoneOp {
            min: p.min_height,
            max: p.max_height,
            factor: bp(p.multiplier),
            natures: natures_of(n, &p.natures)?,
        }))
    }
}

struct SpeedKind;
struct SpeedOp {
    min: f32,
    full: f32,
    natures: u128,
}
impl InterfaceOp for SpeedOp {
    fn factor(&self, work: &Work, cx: &Ctx<'_>) -> Option<i64> {
        let v = cx.relative_speed?;
        if !cx.compiled.natures.filter(self.natures, work.natures) {
            return None;
        }
        let t = ((v - self.min) / (self.full - self.min)).clamp(0., 1.);
        Some(bp(f64::from(t)))
    }
}
impl InterfaceKind for SpeedKind {
    fn compile(&self, p: &serde_json::Value, n: &Natures) -> Result<Arc<dyn InterfaceOp>> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct P {
            min_speed: f32,
            full_speed: f32,
            #[serde(default)]
            natures: Vec<String>,
        }
        let p: P = params(p, "speed")?;
        if !p.min_speed.is_finite()
            || !p.full_speed.is_finite()
            || p.min_speed < 0.
            || p.full_speed <= p.min_speed
        {
            return Err(invalid("speed: 0<=min_speed<full_speed"));
        }
        Ok(Arc::new(SpeedOp {
            min: p.min_speed,
            full: p.full_speed,
            natures: natures_of(n, &p.natures)?,
        }))
    }
}

// ---------------------------------------------------------------- emitter natives

/// The data emitter: a list of components whose amounts are values.
struct ComponentsGenerator(Vec<(u128, Polarity, value::Value, Option<u16>)>);
impl EmitterGenerator for ComponentsGenerator {
    fn emit(&self, cx: &EmitContext<'_>, out: &mut Vec<RawComponent>) {
        for (natures, polarity, amount, bar) in &self.0 {
            out.push(RawComponent {
                amount: value::units(amount.eval(cx)),
                natures: *natures,
                polarity: *polarity,
                bar: *bar,
            });
        }
    }
}
pub(super) fn components_generator(
    components: &[EmittedComponent],
    natures: &Natures,
    bars: &BTreeMap<String, u16>,
) -> Result<Arc<dyn EmitterGenerator>> {
    let mut out = Vec::new();
    for c in components {
        c.amount.validate(0)?;
        let bar = c
            .bar
            .as_ref()
            .map(|b| {
                bars.get(b)
                    .copied()
                    .ok_or_else(|| invalid(format!("Emitter component: unknown bar {b}")))
            })
            .transpose()?;
        out.push((natures.mask(&c.natures)?, c.polarity, c.amount.clone(), bar));
    }
    Ok(Arc::new(ComponentsGenerator(out)))
}

/// Registered rule: amount = factor × ½ m v_rel² (joules), above `min_speed`.
/// Not active on any body unless an emitter names it.
struct KineticKind;
struct Kinetic {
    natures: u128,
    polarity: Polarity,
    factor: f64,
    min_speed: f32,
}
impl EmitterGenerator for Kinetic {
    fn emit(&self, cx: &EmitContext<'_>, out: &mut Vec<RawComponent>) {
        let v = cx.relative_speed.unwrap_or(0.);
        if v < self.min_speed {
            return;
        }
        let energy = 0.5 * f64::from(cx.mass.unwrap_or(0.)) * f64::from(v) * f64::from(v);
        out.push(RawComponent {
            amount: value::units(self.factor * energy),
            natures: self.natures,
            polarity: self.polarity,
            bar: None,
        });
    }
}
impl EmitterKind for KineticKind {
    fn compile(
        &self,
        p: &serde_json::Value,
        n: &Natures,
        _: &BTreeMap<String, u16>,
    ) -> Result<Arc<dyn EmitterGenerator>> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct P {
            natures: Vec<String>,
            #[serde(default)]
            polarity: Polarity,
            factor: f64,
            #[serde(default)]
            min_speed: f32,
        }
        let p: P = params(p, "kinetic_impact")?;
        if !finite(p.factor, 0., 1e9) || !p.min_speed.is_finite() || p.min_speed < 0. {
            return Err(invalid("kinetic_impact: factor0..1e9, min_speed>=0"));
        }
        Ok(Arc::new(Kinetic {
            natures: n.mask(&p.natures)?,
            polarity: p.polarity,
            factor: p.factor,
            min_speed: p.min_speed,
        }))
    }
}
