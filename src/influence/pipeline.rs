//! Working form of a packet and the engine's transform stages.
//!
//! Amounts are exact rationals (numerator over a power of 10000) so a chain of
//! factors rounds once, toward zero, when the amount is read. This keeps the
//! ability executor's single-rounding contract (EAF-51) and the design's worked
//! example (40 + 10 → 66 + 16 → 82; ice resisted 80% → 3).
use super::{
    BP, CauseKind, Compiled, CompiledProfile, LIMIT, MAX_WORK, Polarity,
    registry::{Registry, Stage},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Normalise when the denominator grows beyond this (precision 1e-16 of a unit).
const MAX_DEN: i128 = 10_000_000_000_000_000;
/// Saturate rationals far beyond any bar. A component may legitimately exceed
/// the 1e12 bar limit before application (1e12 × two 100× ability factors =
/// 1e16, reported as `damage_before_limit`), so units saturate only at 1e18.
const MAX_RATIO: i128 = 1_000_000_000_000_000_000;
pub const MAX_ABSORBED_BY: usize = 4;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Discard {
    /// The target has no influence profile and the component names no bar it has.
    NoProfile,
    /// No route for any of its natures and no default bar.
    NoRoute,
    /// The fixed bar is not one of the target's bars.
    MissingBar,
    /// Positive change on a vitality adapter of a dead actor (healing does not revive).
    Dead,
    /// The packet budget per tick or the depth budget was exhausted.
    Budget,
}

#[derive(Clone, Copy, Debug)]
pub struct Work {
    /// Index of the packet component this came from.
    pub component: u8,
    pub natures: u128,
    pub polarity: Polarity,
    /// Definition index of the target bar, once fixed or routed.
    pub bar: Option<u16>,
    /// The bar was fixed outside routing (component bar or a legacy ability effect).
    pub pinned: bool,
    num: i128,
    den: i128,
    pub requested: i64,
    pub after_emitter: i64,
    pub after_interface: i64,
    pub after_reception: i64,
    pub converted: bool,
    pub converted_out: i64,
    pub reflected: i64,
    pub absorbed: i64,
    pub absorbed_by: [(u16, i64); MAX_ABSORBED_BY],
    pub applied: i64,
    pub excess: i64,
    pub discarded: Option<Discard>,
}
impl Work {
    pub fn new(
        component: u8,
        amount: i64,
        natures: u128,
        polarity: Polarity,
        bar: Option<u16>,
    ) -> Self {
        let amount = amount.clamp(0, LIMIT);
        Self {
            component,
            natures,
            polarity,
            bar,
            pinned: bar.is_some(),
            num: i128::from(amount),
            den: 1,
            requested: amount,
            after_emitter: amount,
            after_interface: amount,
            after_reception: amount,
            converted: false,
            converted_out: 0,
            reflected: 0,
            absorbed: 0,
            absorbed_by: [(0, 0); MAX_ABSORBED_BY],
            applied: 0,
            excess: 0,
            discarded: None,
        }
    }
    /// Current amount in whole units (rounded toward zero, at most 1e18).
    pub fn units(&self) -> i64 {
        (self.num / self.den).clamp(0, MAX_RATIO) as i64
    }
    /// Multiply by `factor` basis points.
    pub fn scale(&mut self, factor: i64) {
        if factor == BP {
            return;
        }
        self.num = self.num.saturating_mul(i128::from(factor.max(0)));
        self.den = self.den.saturating_mul(i128::from(BP));
        self.normalise();
    }
    pub fn add_units(&mut self, units: i64) {
        self.num = (self.num + i128::from(units).saturating_mul(self.den)).max(0);
        self.normalise();
    }
    /// Split off `share` basis points of the current amount (exact).
    pub fn take_share(&mut self, share: i64) -> (i128, i128) {
        let part = (
            self.num.saturating_mul(i128::from(share)),
            self.den * i128::from(BP),
        );
        self.scale(BP - share);
        part
    }
    pub fn from_rational(base: &Work, num: i128, den: i128) -> Self {
        let mut w = *base;
        w.num = num;
        w.den = den;
        w.normalise();
        let u = w.units();
        w.requested = 0;
        w.after_emitter = u;
        w.after_interface = u;
        w.after_reception = u;
        w.converted = true;
        w.converted_out = 0;
        w.reflected = 0;
        w.absorbed = 0;
        w.absorbed_by = [(0, 0); MAX_ABSORBED_BY];
        w
    }
    fn normalise(&mut self) {
        while self.den > MAX_DEN {
            self.num /= i128::from(BP);
            self.den /= i128::from(BP);
        }
        if self.num > MAX_RATIO.saturating_mul(self.den) {
            self.num = MAX_RATIO * self.den;
        }
    }
    pub fn signed(&self) -> i64 {
        self.polarity.sign() * self.units()
    }
}

/// The working components of one packet, without heap allocation.
#[derive(Clone)]
pub struct Works {
    pub items: [Work; MAX_WORK],
    pub len: usize,
    /// Layer bars touched: (bar, before, after).
    pub layers: [(u16, i64, i64); 16],
    pub layer_len: usize,
    /// Reflected shares: (natures, polarity, units).
    pub reflections: [(u128, Polarity, i64); 8],
    pub reflection_len: usize,
    /// Conversions that did not fit in the working set.
    pub dropped: u32,
}
impl Default for Works {
    fn default() -> Self {
        Self::new()
    }
}
impl Works {
    pub fn new() -> Self {
        Self {
            items: [Work::new(0, 0, 0, Polarity::Subtract, None); MAX_WORK],
            len: 0,
            layers: [(0, 0, 0); 16],
            layer_len: 0,
            reflections: [(0, Polarity::Subtract, 0); 8],
            reflection_len: 0,
            dropped: 0,
        }
    }
    pub fn push(&mut self, w: Work) -> bool {
        if self.len == MAX_WORK {
            self.dropped += 1;
            return false;
        }
        self.items[self.len] = w;
        self.len += 1;
        true
    }
    pub fn as_slice(&self) -> &[Work] {
        &self.items[..self.len]
    }
    pub fn as_mut_slice(&mut self) -> &mut [Work] {
        &mut self.items[..self.len]
    }
    /// Sum of signed units of the live components routed to `bar` (None: all).
    pub fn total(&self) -> i64 {
        self.as_slice()
            .iter()
            .filter(|w| w.discarded.is_none())
            .map(|w| w.units())
            .fold(0i64, |a, b| a.saturating_add(b))
            .min(LIMIT)
    }
}

/// Engine factors that do not come from the influence document, such as the
/// ability executor's `combat.damage_dealt` / `combat.damage_received` attributes.
/// Basis points; 10000 is neutral.
pub trait Hooks {
    fn dealt(&self, _component: u8) -> i64 {
        BP
    }
    fn received(&self, _component: u8) -> i64 {
        BP
    }
}
pub struct NoHooks;
impl Hooks for NoHooks {}

/// Everything a stage may read while transforming one packet.
pub struct Ctx<'a> {
    pub compiled: &'a Compiled,
    pub cause: CauseKind,
    pub causer: Option<&'a CompiledProfile>,
    pub instigator: Option<&'a CompiledProfile>,
    /// Causer and instigator are the same holder: its modifiers apply once.
    pub same_source: bool,
    pub target: Option<&'a CompiledProfile>,
    /// Height of the contact point above the target's origin, metres.
    pub contact_height: Option<f32>,
    pub relative_speed: Option<f32>,
    pub hooks: &'a dyn Hooks,
    /// Current value of one of the target's bars (for layers).
    pub read_bar: &'a dyn Fn(u16) -> Option<i64>,
    /// Live attributes (profile, holder overrides and statuses) of the target
    /// and of the instigator, when known.
    pub target_attributes: Option<&'a std::collections::BTreeMap<String, f64>>,
    pub instigator_attributes: Option<&'a std::collections::BTreeMap<String, f64>>,
}

/// Run the transform stages in the compiled order.
pub fn transform(cx: &mut Ctx<'_>, works: &mut Works) {
    let compiled = cx.compiled;
    for (_, stage) in &compiled.stages {
        stage.run(cx, works);
    }
}

/// Apply the live components routed to one bar against its level; sets
/// `applied` and `excess` on each and returns the new value. Mixed polarities
/// are summed first (one change per bar); the shortfall from saturation is
/// attributed to the components of the net direction, last ones first.
pub fn apply_bar(works: &mut [Work], bar: Option<u16>, before: i64, capacity: i64) -> i64 {
    let live = |w: &Work| w.discarded.is_none() && w.bar == bar;
    let net: i64 = works
        .iter()
        .filter(|w| live(w))
        .map(|w| w.signed())
        .fold(0i64, |a, b| a.saturating_add(b));
    let after = before.saturating_add(net).clamp(0, capacity);
    let mut shortfall = (before.saturating_add(net) - after).abs();
    let direction = net.signum();
    for w in works.iter_mut().rev() {
        if !live(w) {
            continue;
        }
        let u = w.units();
        let cut = if w.polarity.sign() == direction {
            shortfall.min(u)
        } else {
            0
        };
        shortfall -= cut;
        w.applied = u - cut;
        w.excess = cut;
    }
    after
}

// ---------------------------------------------------------------- native stages

struct EmitterStage;
impl Stage for EmitterStage {
    fn run(&self, cx: &mut Ctx<'_>, works: &mut Works) {
        let n = &cx.compiled.natures;
        for w in works.as_mut_slice() {
            w.scale(cx.hooks.dealt(w.component));
            let mut sources: [Option<(&CompiledProfile, super::Role)>; 2] = [None, None];
            if let Some(p) = cx.causer {
                sources[0] = Some((p, super::Role::Causer));
            }
            if let Some(p) = cx.instigator {
                if cx.same_source {
                    sources[0] = Some((p, super::Role::Any));
                } else {
                    sources[1] = Some((p, super::Role::Instigator));
                }
            }
            for (profile, role) in sources.into_iter().flatten() {
                for m in &profile.emission {
                    let role_ok =
                        m.role == super::Role::Any || role == super::Role::Any || m.role == role;
                    if role_ok
                        && m.polarity.is_none_or(|p| p == w.polarity)
                        && (m.causes.is_empty() || m.causes.contains(&cx.cause))
                        && n.filter(m.natures, w.natures)
                    {
                        w.scale(m.factor);
                        if m.add != 0 {
                            w.add_units(m.add);
                        }
                    }
                }
            }
            let u = w.units();
            w.after_emitter = u;
            w.after_interface = u;
            w.after_reception = u;
        }
    }
}

struct InterfaceStage;
impl Stage for InterfaceStage {
    fn run(&self, cx: &mut Ctx<'_>, works: &mut Works) {
        let Some(target) = cx.target else {
            return;
        };
        for i in 0..works.len {
            let w = works.items[i];
            let mut factors = [BP; 16];
            let mut count = 0;
            for f in &target.interface {
                if let Some(k) = f.op.factor(&w, cx)
                    && count < factors.len()
                {
                    factors[count] = k;
                    count += 1;
                }
            }
            let w = &mut works.items[i];
            for &k in &factors[..count] {
                w.scale(k);
            }
            let u = w.units();
            w.after_interface = u;
            w.after_reception = u;
        }
    }
}

struct ReceptionStage;
impl Stage for ReceptionStage {
    fn run(&self, cx: &mut Ctx<'_>, works: &mut Works) {
        let original = works.len;
        for i in 0..original {
            if works.items[i].converted {
                continue;
            }
            works.items[i].scale(cx.hooks.received(works.items[i].component));
            if let Some(target) = cx.target {
                let w = works.items[i];
                let n = &cx.compiled.natures;
                // Most specific rule per nature of the component; each rule once.
                let mut chosen = [usize::MAX; 16];
                let mut count = 0;
                for k in 0..n.names.len() {
                    if w.natures & 1u128 << k == 0 {
                        continue;
                    }
                    let best = target
                        .reception
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| {
                            r.polarity == w.polarity && n.lineage[k] & 1u128 << r.nature != 0
                        })
                        .max_by(|a, b| {
                            n.depth[a.1.nature as usize]
                                .cmp(&n.depth[b.1.nature as usize])
                                .then(b.0.cmp(&a.0))
                        })
                        .map(|(r, _)| r);
                    if let Some(r) = best
                        && !chosen[..count].contains(&r)
                        && count < chosen.len()
                    {
                        chosen[count] = r;
                        count += 1;
                    }
                }
                for &r in &chosen[..count] {
                    let rule = &target.reception[r];
                    let result = rule.op.apply(&works.items[i], cx);
                    if let Some(c) = result.convert {
                        let (num, den) = {
                            let w = &works.items[i];
                            (
                                w.num.saturating_mul(i128::from(c.share)),
                                w.den * i128::from(BP),
                            )
                        };
                        let mut part = Work::from_rational(&works.items[i], num, den);
                        if let Some(natures) = c.natures {
                            part.natures = natures;
                        }
                        if let Some(p) = c.polarity {
                            part.polarity = p;
                        }
                        if !part.pinned {
                            part.bar = None;
                        }
                        works.items[i].converted_out += part.units();
                        works.push(part);
                    }
                    if result.reflect > 0 {
                        let w = &works.items[i];
                        let units = ((w.num.saturating_mul(i128::from(result.reflect)))
                            / (w.den * i128::from(BP)))
                        .clamp(0, i128::from(LIMIT)) as i64;
                        works.items[i].reflected += units;
                        if works.reflection_len < works.reflections.len() && units > 0 {
                            works.reflections[works.reflection_len] =
                                (works.items[i].natures, works.items[i].polarity, units);
                            works.reflection_len += 1;
                        }
                    }
                    // Keep includes the shares that were converted or reflected.
                    let keep = result.keep;
                    works.items[i].scale(keep);
                }
            }
            works.items[i].after_reception = works.items[i].units();
        }
    }
}

struct RoutingStage;
impl Stage for RoutingStage {
    fn run(&self, cx: &mut Ctx<'_>, works: &mut Works) {
        let n = &cx.compiled.natures;
        for w in works.as_mut_slice() {
            if w.discarded.is_some() {
                continue;
            }
            let Some(target) = cx.target else {
                if !w.pinned {
                    w.discarded = Some(Discard::NoProfile);
                }
                continue;
            };
            if w.pinned {
                if let Some(b) = w.bar
                    && target.slot(b).is_none()
                {
                    w.discarded = Some(Discard::MissingBar);
                }
                continue;
            }
            let route = target
                .routes
                .iter()
                .enumerate()
                .filter(|(_, (nature, _))| n.covers(*nature, w.natures))
                .max_by(|a, b| {
                    n.depth[a.1.0 as usize]
                        .cmp(&n.depth[b.1.0 as usize])
                        .then(b.0.cmp(&a.0))
                })
                .map(|(_, (_, bar))| *bar);
            match route.or(target.default_bar) {
                Some(b) => w.bar = Some(b),
                None => w.discarded = Some(Discard::NoRoute),
            }
        }
    }
}

struct LayersStage;
impl Stage for LayersStage {
    fn run(&self, cx: &mut Ctx<'_>, works: &mut Works) {
        let Some(target) = cx.target else {
            return;
        };
        if target.layers.is_empty() {
            return;
        }
        let n = &cx.compiled.natures;
        for i in 0..works.len {
            let w = works.items[i];
            if w.discarded.is_some() || w.polarity != Polarity::Subtract {
                continue;
            }
            let Some(bar) = w.bar else {
                continue;
            };
            for layer in &target.layers {
                if layer.protects != bar || !n.filter(layer.natures, w.natures) {
                    continue;
                }
                let slot = match works.layers[..works.layer_len]
                    .iter()
                    .position(|l| l.0 == layer.bar)
                {
                    Some(s) => s,
                    None => {
                        let Some(v) = (cx.read_bar)(layer.bar) else {
                            continue;
                        };
                        if works.layer_len == works.layers.len() {
                            continue;
                        }
                        works.layers[works.layer_len] = (layer.bar, v, v);
                        works.layer_len += 1;
                        works.layer_len - 1
                    }
                };
                let available = works.layers[slot].2;
                let w = &mut works.items[i];
                let want =
                    (i128::from(w.units()) * i128::from(layer.fraction) / i128::from(BP)) as i64;
                let absorbed = want.min(available);
                if absorbed <= 0 {
                    continue;
                }
                w.add_units(-absorbed);
                w.absorbed += absorbed;
                if let Some(entry) = w
                    .absorbed_by
                    .iter_mut()
                    .find(|e| e.1 == 0 || e.0 == layer.bar)
                {
                    entry.0 = layer.bar;
                    entry.1 += absorbed;
                }
                works.layers[slot].2 -= absorbed;
            }
        }
    }
}

pub(super) fn register_stages(r: &mut Registry) {
    r.stage("emitter", Arc::new(EmitterStage))
        .stage("interface", Arc::new(InterfaceStage))
        .stage("reception", Arc::new(ReceptionStage))
        .stage("routing", Arc::new(RoutingStage))
        .stage("layers", Arc::new(LayersStage));
}
