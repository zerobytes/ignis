//! Structural support of construction pieces: which pieces touch, which stand
//! on the ground, how much support reaches each one and the load it carries.
//! Pieces stay fixed bodies; one that loses its support or carries more than
//! its capacity turns dynamic and falls.
use super::*;

/// Pieces closer than this touch, metres.
const TOUCH: f32 = 0.02;
/// Support is computed again at least this often, ticks (fixed scene bodies
/// a foundation stood on may have gone).
const REFRESH_TICKS: u64 = 30;
/// Loads are checked this often, ticks.
const LOAD_TICKS: u64 = 6;

#[derive(Default, Clone, Serialize, Deserialize)]
pub(crate) struct Structure {
    /// Body IDs of the standing pieces the graph below was built for.
    pieces: Vec<String>,
    /// Per piece, in the same order: neighbours it touches (piece indices).
    neighbours: Vec<Vec<u32>>,
    /// Touches the ground (foundations only).
    grounded: Vec<bool>,
    /// Support 0..1 that reaches it.
    pub support: Vec<f32>,
    /// Mass it carried at the last load check, kg.
    pub load: Vec<f32>,
    /// Tick the graph was built.
    built: u64,
    pub collapsed_total: u64,
}

/// Downward impulse a contact pair applies to collider `c`'s side from the
/// other: positive when the other side presses down on `c`.
fn vertical_impulse(pair: &ContactPair, c: ColliderHandle) -> f32 {
    pair.manifolds
        .iter()
        .map(|m| {
            // The normal points from the first collider to the second.
            let n = if pair.collider1 == c {
                m.data.normal.y
            } else {
                -m.data.normal.y
            };
            n * m.points.iter().map(|p| p.data.impulse).sum::<f32>()
        })
        .sum()
}

impl Simulation {
    /// Standing pieces in body order: body index.
    fn standing_pieces(&self) -> Vec<usize> {
        let doc = &self.mechanics.document;
        (0..self.mechanics.bodies.len())
            .filter(|&i| {
                let b = &self.mechanics.bodies[i];
                !b.remove
                    && !b.fallen
                    && b.handle.is_some()
                    && doc.body_templates[b.template].piece.is_some()
            })
            .collect()
    }

    /// Updates support and loads of construction pieces; pieces that lose
    /// their support or are overloaded fall.
    pub(super) fn structure_after_step(&mut self, tick: u64) {
        if !self.mechanics.document.uses_structure() {
            return;
        }
        let pieces = self.standing_pieces();
        let same = pieces.len() == self.mechanics.structure.pieces.len()
            && pieces
                .iter()
                .zip(&self.mechanics.structure.pieces)
                .all(|(&i, id)| &self.mechanics.bodies[i].id == id);
        let rebuild = !same
            || self.earthwork.rebuilt > 0
            || tick.saturating_sub(self.mechanics.structure.built) >= REFRESH_TICKS;
        if rebuild {
            self.build_structure(&pieces, tick);
        }
        if !rebuild && !tick.is_multiple_of(LOAD_TICKS) {
            return;
        }
        let doc = self.mechanics.document.clone();
        let s = &self.mechanics.structure;
        // Body index, value for the event, broken (overloaded) or fallen.
        let mut fall: Vec<(usize, f32, bool)> = Vec::new();
        for (k, &i) in pieces.iter().enumerate() {
            let p = doc.body_templates[self.mechanics.bodies[i].template]
                .piece
                .unwrap();
            if s.support[k] < p.min_support {
                fall.push((i, s.support[k], false));
            }
        }
        // Loads go down to the neighbours with more support, shared evenly;
        // farthest pieces first, so each passes on all it received.
        let mut load: Vec<f32> = pieces
            .iter()
            .map(|&i| {
                let b = &self.mechanics.bodies[i];
                doc.body_templates[b.template].mass_kg + self.resting_load(b.collider)
            })
            .collect();
        let mut order: Vec<usize> = (0..pieces.len()).collect();
        order.sort_by(|&a, &b| s.support[a].total_cmp(&s.support[b]).then(a.cmp(&b)));
        for &k in &order {
            if s.grounded[k] {
                continue;
            }
            let below: Vec<u32> = s.neighbours[k]
                .iter()
                .copied()
                .filter(|&n| s.support[n as usize] > s.support[k])
                .collect();
            if below.is_empty() {
                continue;
            }
            let share = load[k] / below.len() as f32;
            for n in below {
                load[n as usize] += share;
            }
        }
        for (k, &i) in pieces.iter().enumerate() {
            let p = doc.body_templates[self.mechanics.bodies[i].template]
                .piece
                .unwrap();
            if p.capacity_kg.is_some_and(|c| load[k] > c) && !fall.iter().any(|f| f.0 == i) {
                fall.push((i, load[k], true));
            }
        }
        self.mechanics.structure.load = load;
        for (i, value, broken) in fall {
            let b = &mut self.mechanics.bodies[i];
            b.fallen = true;
            // An overloaded piece breaks (is removed; a game may leave debris
            // on the event); an unsupported one falls whole.
            if broken {
                b.remove = true;
            } else if let Some(body) = b.handle.and_then(|h| self.bodies.get_mut(h)) {
                body.set_body_type(RigidBodyType::Dynamic, true);
            }
            let id = b.id.clone();
            let tags = doc.body_templates[b.template].tags.clone();
            let position = b
                .handle
                .and_then(|h| self.bodies.get(h))
                .map_or(Vec3::ZERO, |body| v3(body.translation()));
            self.mechanics.structure.collapsed_total += 1;
            self.mechanics.push(
                tick,
                EventKind::Collapsed,
                &id,
                &tags,
                None,
                position,
                value,
            );
        }
    }

    /// Mass resting on a piece, kg: what each dynamic body touching it
    /// presses down with. The solver's contact impulses run above the true
    /// force by a factor of its own, so each body's are scaled by what holds
    /// it up: at rest, the impulses it gets from below less those from above
    /// equal its weight (a stack passes the upper bodies down).
    fn resting_load(&self, collider: Option<ColliderHandle>) -> f32 {
        let Some(c) = collider else {
            return 0.;
        };
        let mut load = 0.;
        for pair in self.narrow.contact_pairs_with(c) {
            let other = if pair.collider1 == c {
                pair.collider2
            } else {
                pair.collider1
            };
            let Some(body) = self
                .colliders
                .get(other)
                .and_then(|o| o.parent())
                .and_then(|b| self.bodies.get(b))
                .filter(|b| b.is_dynamic())
            else {
                continue;
            };
            let pressing = vertical_impulse(pair, c);
            if pressing <= 0. {
                continue;
            }
            // Net impulse holding the body up, from all it touches.
            let mut held = 0.;
            for &bc in body.colliders() {
                for p in self.narrow.contact_pairs_with(bc) {
                    held += vertical_impulse(p, bc);
                }
            }
            let weight = body.mass() * 9.81 * FIXED_DT;
            let scale = (-held / weight).clamp(0.5, 4.);
            load += pressing / scale / (9.81 * FIXED_DT);
        }
        load
    }

    /// Which pieces touch, which stand on the ground, and the support that
    /// reaches each one.
    fn build_structure(&mut self, pieces: &[usize], tick: u64) {
        let doc = self.mechanics.document.clone();
        let n = pieces.len();
        let colliders: Vec<ColliderHandle> = pieces
            .iter()
            .map(|&i| self.mechanics.bodies[i].collider.unwrap())
            .collect();
        let aabbs: Vec<_> = colliders
            .iter()
            .map(|&c| self.colliders[c].compute_aabb())
            .collect();
        // Sweep along X: only pieces whose boxes overlap there can touch.
        let mut by_x: Vec<usize> = (0..n).collect();
        by_x.sort_by(|&a, &b| aabbs[a].mins.x.total_cmp(&aabbs[b].mins.x).then(a.cmp(&b)));
        let mut neighbours = vec![Vec::new(); n];
        for (q, &a) in by_x.iter().enumerate() {
            for &b in &by_x[q + 1..] {
                if aabbs[b].mins.x > aabbs[a].maxs.x + TOUCH {
                    break;
                }
                if (1..3).any(|ax| {
                    aabbs[b].mins[ax] > aabbs[a].maxs[ax] + TOUCH
                        || aabbs[a].mins[ax] > aabbs[b].maxs[ax] + TOUCH
                }) {
                    continue;
                }
                let (ca, cb) = (&self.colliders[colliders[a]], &self.colliders[colliders[b]]);
                let touching = rapier3d::parry::query::distance(
                    ca.position(),
                    ca.shape(),
                    cb.position(),
                    cb.shape(),
                )
                .is_ok_and(|d| d <= TOUCH);
                if touching {
                    neighbours[a].push(b as u32);
                    neighbours[b].push(a as u32);
                }
            }
        }
        for list in &mut neighbours {
            list.sort_unstable();
        }
        // Foundations on the ground: touching any fixed collider that is not
        // a piece (terrain, earthwork, scene bodies).
        let piece_bodies: std::collections::HashSet<RigidBodyHandle> = pieces
            .iter()
            .filter_map(|&i| self.mechanics.bodies[i].handle)
            .collect();
        let ground = |h: ColliderHandle, c: &Collider| {
            c.is_enabled()
                && c.parent().is_none_or(|b| {
                    !piece_bodies.contains(&b) && self.bodies.get(b).is_some_and(|b| b.is_fixed())
                })
                && !colliders.contains(&h)
        };
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default().predicate(&ground),
        );
        let grounded: Vec<bool> = pieces
            .iter()
            .zip(&colliders)
            .enumerate()
            .map(|(k, (&i, &c))| {
                let t = &doc.body_templates[self.mechanics.bodies[i].template];
                if !t.piece.is_some_and(|p| p.foundation) {
                    return false;
                }
                // Earthwork ground bears the piece where its surface reaches
                // the piece's bottom: under its middle, or under three of its
                // corners (dug out under the middle and two corners, it tips).
                let aabb = &aabbs[k];
                let bears = |x: f32, z: f32| {
                    self.earthwork
                        .grids
                        .iter()
                        .filter_map(|g| g.height_at(x, z))
                        .any(|h| h >= aabb.mins.y - TOUCH)
                };
                let middle = bears(
                    0.5 * (aabb.mins.x + aabb.maxs.x),
                    0.5 * (aabb.mins.z + aabb.maxs.z),
                );
                let corners = [
                    (aabb.mins.x, aabb.mins.z),
                    (aabb.maxs.x, aabb.mins.z),
                    (aabb.mins.x, aabb.maxs.z),
                    (aabb.maxs.x, aabb.maxs.z),
                ]
                .iter()
                .filter(|&&(x, z)| bears(x, z))
                .count();
                if middle || corners >= 3 {
                    return true;
                }
                let c = &self.colliders[c];
                let grown: rapier3d::parry::shape::SharedShape = match t.shape {
                    m::Shape::Box { half_extents: h } => {
                        SharedShape::cuboid(h[0] + TOUCH, h[1] + TOUCH, h[2] + TOUCH)
                    }
                    m::Shape::Sphere { radius } => SharedShape::ball(radius + TOUCH),
                    m::Shape::Cylinder {
                        radius,
                        half_height,
                    } => SharedShape::cylinder(half_height + TOUCH, radius + TOUCH),
                };
                query
                    .intersect_shape(*c.position(), &*grown)
                    .next()
                    .is_some()
            })
            .collect();
        // Support spreads from the ground: the best path wins.
        let mut support: Vec<f32> = grounded.iter().map(|&g| if g { 1. } else { 0. }).collect();
        let centres: Vec<Vec3> = colliders
            .iter()
            .map(|&c| v3(&self.colliders[c].position().translation.vector))
            .collect();
        let mut done = vec![false; n];
        // The undone piece with the most support next (ties by index).
        while let Some(k) = (0..n)
            .filter(|&k| !done[k] && support[k] > 0.)
            .max_by(|&a, &b| support[a].total_cmp(&support[b]).then(b.cmp(&a)))
        {
            done[k] = true;
            for &o in &neighbours[k] {
                let o = o as usize;
                if done[o] {
                    continue;
                }
                let p = doc.body_templates[self.mechanics.bodies[pieces[o]].template]
                    .piece
                    .unwrap();
                let d = centres[o] - centres[k];
                // Up from the one below it, or across from one beside it.
                let loss = if d.y > d.x.hypot(d.z) {
                    p.vertical_loss
                } else {
                    p.horizontal_loss
                };
                support[o] = support[o].max(support[k] - loss);
            }
        }
        let s = &mut self.mechanics.structure;
        s.pieces = pieces
            .iter()
            .map(|&i| self.mechanics.bodies[i].id.clone())
            .collect();
        s.neighbours = neighbours;
        s.grounded = grounded;
        s.support = support;
        s.load = vec![0.; n];
        s.built = tick;
    }

    /// Inspect summary of construction pieces.
    pub(super) fn inspect_structure(&self) -> Option<serde_json::Value> {
        use serde_json::json;
        if !self.mechanics.document.uses_structure() {
            return None;
        }
        let s = &self.mechanics.structure;
        Some(json!({
            "standing": s.pieces.len(),
            "collapsed_total": s.collapsed_total,
            "pieces": s.pieces.iter().enumerate().take(256).map(|(k, id)| json!({
                "id": id,
                "grounded": s.grounded[k],
                "support": s.support[k],
                "load_kg": s.load.get(k),
                "touching": s.neighbours[k].len(),
            })).collect::<Vec<_>>(),
        }))
    }
}
