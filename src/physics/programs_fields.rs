//! Live fields: tagged cylinders that apply a status to the actors inside
//! and react to each other (and to tagged mechanics media) by the document's
//! rules. Everything is in creation order, so it is deterministic.
use super::*;
use crate::programs::fields::MAX_LIVE;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct FieldLive {
    pub id: u64,
    /// Index in the document's fields.
    pub def: usize,
    pub center: Vec3,
    /// 0 lasts until a rule removes it.
    pub until: u64,
    pub next: u64,
    pub owner: Option<String>,
}

/// One rule outcome found this tick.
struct Outcome {
    rule: usize,
    a: u64,
    /// A field, or None for a medium.
    b: Option<u64>,
    at: Vec3,
}

impl Simulation {
    /// Create a field; None past the live limit.
    pub(super) fn create_field(
        &mut self,
        def: usize,
        center: Vec3,
        ticks: Option<u32>,
        owner: Option<String>,
        reason: &str,
    ) -> Option<u64> {
        if self.programs.fields.len() >= MAX_LIVE {
            self.programs.dropped_fields += 1;
            return None;
        }
        let d = &self.programs.document.fields[def];
        let ticks = ticks.unwrap_or(d.ticks);
        let id = self.programs.next_field;
        self.programs.next_field += 1;
        let tick = self.tick;
        self.programs.fields.push(FieldLive {
            id,
            def,
            center,
            until: if ticks == 0 {
                0
            } else {
                tick + u64::from(ticks)
            },
            next: tick,
            owner: owner.clone(),
        });
        let field = d.id.clone();
        self.field_event(EventKind::FieldCreated, &field, id, center, reason, owner);
        Some(id)
    }

    fn remove_field(&mut self, id: u64, reason: &str) {
        let Some(i) = self.programs.fields.iter().position(|f| f.id == id) else {
            return;
        };
        let f = self.programs.fields.remove(i);
        let field = self.programs.document.fields[f.def].id.clone();
        self.field_event(
            EventKind::FieldRemoved,
            &field,
            id,
            f.center,
            reason,
            f.owner,
        );
    }

    fn field_event(
        &mut self,
        kind: EventKind,
        field: &str,
        id: u64,
        at: Vec3,
        reason: &str,
        owner: Option<String>,
    ) {
        self.push_program_event(pg::Event {
            sequence: 0,
            tick: self.tick,
            kind,
            execution: 0,
            program: String::new(),
            actor: owner.unwrap_or_default(),
            stage: Some(field.to_string()),
            reason: Some(reason.to_string()),
            targets: vec![],
            point: Some(at.to_array()),
            value: id as f64,
            packets: vec![],
            source: None,
            status: None,
            aim: None,
            seed: None,
        });
    }

    fn field_contains(&self, f: &FieldLive, p: Vec3) -> bool {
        let d = &self.programs.document.fields[f.def];
        let flat = Vec3::new(p.x - f.center.x, 0., p.z - f.center.z).length();
        let dy = p.y - f.center.y;
        flat <= d.radius && (-1.0..=d.height).contains(&dy)
    }

    /// Placement, expiry, statuses on those inside, then the rules.
    pub(super) fn step_fields(&mut self) {
        let doc = self.programs.document.clone();
        if !self.programs.fields_placed {
            self.programs.fields_placed = true;
            for p in &doc.placed_fields {
                if let Some(def) = doc.fields.iter().position(|f| f.id == p.field) {
                    self.create_field(def, Vec3::from(p.position), None, None, "placed");
                }
            }
        }
        if self.programs.fields.is_empty() {
            self.programs.field_contacts.clear();
            return;
        }
        let tick = self.tick;
        let expired: Vec<u64> = self
            .programs
            .fields
            .iter()
            .filter(|f| f.until != 0 && tick >= f.until)
            .map(|f| f.id)
            .collect();
        for id in expired {
            self.remove_field(id, "expired");
        }
        // Statuses on the actors inside.
        let mut apply: Vec<(String, usize, Option<String>)> = Vec::new();
        let actors: Vec<(String, Vec3)> = SimWorld {
            sim: self,
            rewind: None,
        }
        .actors();
        for f in self.programs.fields.iter_mut().filter(|f| tick >= f.next) {
            f.next = tick + u64::from(doc.fields[f.def].every_ticks);
        }
        for f in &self.programs.fields {
            if f.next != tick + u64::from(doc.fields[f.def].every_ticks) {
                continue;
            }
            let Some(status) = doc.fields[f.def]
                .status
                .as_ref()
                .and_then(|s| doc.statuses.iter().position(|x| x.id == *s))
            else {
                continue;
            };
            for (id, p) in &actors {
                if self.field_contains(f, *p) {
                    apply.push((id.clone(), status, f.owner.clone()));
                }
            }
        }
        for (target, status, owner) in apply {
            self.apply_status(&target, status, owner.as_deref(), None);
        }
        self.field_rules(&doc);
    }

    fn field_rules(&mut self, doc: &pg::Document) {
        let tick = self.tick;
        let fields = self.programs.fields.clone();
        let media = self.mechanics.document.media.clone();
        let water_tags: Vec<String> = self
            .earthwork
            .document
            .water
            .as_ref()
            .map(|w| w.medium.tags.clone())
            .unwrap_or_default();
        let tagged = |f: &FieldLive, t: &str| doc.fields[f.def].tags.iter().any(|x| x == t);
        let mut seen = BTreeMap::new();
        let mut outcomes = Vec::new();
        for (ri, r) in doc.field_rules.iter().enumerate() {
            for a in fields.iter().filter(|f| tagged(f, &r.a)) {
                let da = &doc.fields[a.def];
                let mut touching: Vec<(String, Option<u64>, Vec3)> = Vec::new();
                for b in fields.iter().filter(|b| b.id != a.id && tagged(b, &r.b)) {
                    let db = &doc.fields[b.def];
                    let flat = Vec3::new(a.center.x - b.center.x, 0., a.center.z - b.center.z);
                    if flat.length() < da.radius + db.radius
                        && (a.center.y - b.center.y).abs() < da.height.max(db.height)
                    {
                        touching.push((format!("{ri}:{}:{}", a.id, b.id), Some(b.id), b.center));
                    }
                }
                for (mi, m) in media.iter().enumerate() {
                    let inside = (0..3).all(|k| {
                        let pad = if k == 1 { 0. } else { da.radius };
                        a.center[k] >= m.min[k] - pad && a.center[k] <= m.max[k] + pad
                    });
                    if inside && m.tags.contains(&r.b) {
                        touching.push((format!("{ri}:{}:m{mi}", a.id), None, a.center));
                    }
                }
                // Earthwork water under or around the field's centre.
                if water_tags.contains(&r.b)
                    && self.earthwork.water_medium(a.center, da.height).is_some()
                {
                    touching.push((format!("{ri}:{}:water", a.id), None, a.center));
                }
                for (key, b, bc) in touching {
                    let since = *self.programs.field_contacts.get(&key).unwrap_or(&tick);
                    seen.insert(key, since);
                    if tick - since >= u64::from(r.after_ticks) {
                        outcomes.push(Outcome {
                            rule: ri,
                            a: a.id,
                            b,
                            at: if b.is_some() {
                                (a.center + bc) * 0.5
                            } else {
                                bc
                            },
                        });
                    }
                }
            }
        }
        self.programs.field_contacts = seen;
        // Apply in order; a field already gone takes part in nothing more.
        let mut gone = std::collections::BTreeSet::new();
        for o in outcomes {
            if gone.contains(&o.a) || o.b.is_some_and(|b| gone.contains(&b)) {
                continue;
            }
            let r = &doc.field_rules[o.rule];
            let why = format!("{}+{}", r.a, r.b);
            let owner = fields
                .iter()
                .find(|f| f.id == o.a)
                .and_then(|f| f.owner.clone());
            if let Some(b) = o.b {
                if let Some(into) = &r.b_becomes {
                    let center = fields.iter().find(|f| f.id == b).map(|f| f.center);
                    let def = doc.fields.iter().position(|f| f.id == *into);
                    gone.insert(b);
                    self.remove_field(b, &why);
                    if let (Some(c), Some(d)) = (center, def) {
                        self.create_field(d, c, None, owner.clone(), &why);
                    }
                } else if r.remove_b {
                    gone.insert(b);
                    self.remove_field(b, &why);
                }
            }
            if let Some(d) = r
                .create
                .as_ref()
                .and_then(|c| doc.fields.iter().position(|f| f.id == *c))
            {
                self.create_field(d, o.at, None, owner.clone(), &why);
            }
            if r.remove_a {
                gone.insert(o.a);
                self.remove_field(o.a, &why);
            }
        }
    }

    /// Fields drawn as flat slabs of their colour.
    pub(crate) fn program_field_boxes(&self, out: &mut Vec<crate::render::RenderBox>) {
        for f in &self.programs.fields {
            let d = &self.programs.document.fields[f.def];
            let side = d.radius * 1.77;
            out.push(crate::render::RenderBox {
                geometry: Default::default(),
                position: [f.center.x, f.center.y + 0.03, f.center.z],
                size: [side, 0.06, side],
                color: d.color,
            });
        }
    }

    pub(super) fn inspect_fields(&self) -> Json {
        let d = &self.programs.document;
        Json::Array(
            self.programs
                .fields
                .iter()
                .map(|f| {
                    json!({"id": f.id, "field": d.fields[f.def].id, "center": f.center.to_array(),
                           "until": f.until, "owner": f.owner})
                })
                .collect(),
        )
    }
}
