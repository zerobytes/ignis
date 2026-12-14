//! Conservative, reusable broadphase of one pre-physics combat snapshot.
use crate::model::Scene;
use glam::Vec3;
use std::collections::BTreeMap;

const NONE: u32 = u32::MAX;
// A balanced tree over the entire u16 entity domain has at most 17 levels.
const STACK: usize = 32;

#[derive(Clone, Copy)]
struct Leaf {
    sensory: u8,
    entity: u16,
    center: Vec3,
    half: Vec3,
}
#[derive(Clone, Copy)]
struct Bounds {
    min: Vec3,
    max: Vec3,
}
impl Bounds {
    fn empty() -> Self {
        Self {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
        }
    }
    fn include(&mut self, min: Vec3, max: Vec3) {
        self.min = self.min.min(min);
        self.max = self.max.max(max);
    }
    fn intersects(self, from: Vec3, delta: Vec3, padding: Vec3, epsilon: f32) -> bool {
        let (mut enter, mut leave) = (0_f32, 1_f32);
        for axis in 0..3 {
            // Match the exact box/wedge query's established parallel policy.
            let min = self.min[axis] - padding[axis];
            let max = self.max[axis] + padding[axis];
            if delta[axis] == 0. || delta[axis].abs() < epsilon {
                if from[axis] < min || from[axis] > max {
                    return false;
                }
            } else {
                let a = (min - from[axis]) / delta[axis];
                let b = (max - from[axis]) / delta[axis];
                enter = enter.max(a.min(b));
                leave = leave.min(a.max(b));
                if enter > leave {
                    return false;
                }
            }
        }
        true
    }
}
struct Node {
    sensory: u8,
    bounds: Bounds,
    left: u32,
    right: u32,
}

#[derive(Default)]
pub struct Index {
    leaves: Vec<Leaf>,
    nodes: Vec<Node>,
    /// Only the vision blockers: sight lines in a crowd of actors that do not
    /// block vision walk this small tree instead of one with every actor.
    sight_leaves: Vec<Leaf>,
    sight_nodes: Vec<Node>,
    positions: Vec<Option<Vec3>>,
}
impl Index {
    pub fn rebuild(&mut self, scene: &Scene, positions: &BTreeMap<String, [f32; 3]>) {
        self.leaves.clear();
        self.nodes.clear();
        self.sight_leaves.clear();
        self.sight_nodes.clear();
        self.positions.clear();
        self.positions.resize(scene.entities.len(), None);
        for (entity, e) in scene.entities.iter().enumerate() {
            if let Some(&position) = positions.get(&e.id) {
                self.positions[entity] = Some(position.into());
                self.leaves.push(Leaf {
                    sensory: u8::from(e.blocks_vision.unwrap_or(e.body.is_some()))
                        | (u8::from(e.sound_transmission.unwrap_or(1.) < 1.) << 1),
                    entity: u16::try_from(entity).expect("validated entity domain"),
                    center: position.into(),
                    half: Vec3::from(e.transform.size) * 0.5,
                });
            }
        }
        self.sight_leaves
            .extend(self.leaves.iter().filter(|l| l.sensory & 1 != 0));
        if !self.leaves.is_empty() {
            let n = self.leaves.len();
            build(&mut self.leaves, &mut self.nodes, 0, n);
        }
        if !self.sight_leaves.is_empty() {
            let n = self.sight_leaves.len();
            build(&mut self.sight_leaves, &mut self.sight_nodes, 0, n);
        }
    }
}
fn build(leaves: &mut [Leaf], nodes: &mut Vec<Node>, start: usize, end: usize) -> u32 {
    {
        let mut bounds = Bounds::empty();
        let mut centers = Bounds::empty();
        let mut sensory = 0;
        for leaf in &leaves[start..end] {
            sensory |= leaf.sensory;
            bounds.include(leaf.center - leaf.half, leaf.center + leaf.half);
            centers.include(leaf.center, leaf.center);
        }
        let node = nodes.len() as u32;
        nodes.push(Node {
            sensory,
            bounds,
            left: start as u32,
            right: NONE,
        });
        if end - start > 1 {
            let extent = centers.max - centers.min;
            let axis = if extent.x >= extent.y && extent.x >= extent.z {
                0
            } else if extent.y >= extent.z {
                1
            } else {
                2
            };
            let middle = (start + end) / 2;
            leaves[start..end].select_nth_unstable_by(middle - start, |a, b| {
                a.center[axis]
                    .total_cmp(&b.center[axis])
                    .then(a.entity.cmp(&b.entity))
            });
            let left = build(leaves, nodes, start, middle);
            let right = build(leaves, nodes, middle, end);
            nodes[node as usize].left = left;
            nodes[node as usize].right = right;
        }
        node
    }
}
impl Index {
    pub(crate) fn candidates(&self, from: Vec3, to: Vec3) -> Candidates<'_> {
        self.query(from, to - from, Vec3::ZERO, 1e-7)
    }
    /// Vision blockers whose bounds the segment touches (in no set order).
    pub(crate) fn sight_candidates(&self, from: Vec3, to: Vec3) -> Candidates<'_> {
        let mut q = Candidates {
            nodes: &self.sight_nodes,
            leaves: &self.sight_leaves,
            ..self.candidates(from, to)
        };
        q.len = usize::from(!q.nodes.is_empty());
        q.sensory = 1;
        q
    }
    pub(crate) fn position(&self, entity: usize) -> Option<Vec3> {
        self.positions.get(entity).copied().flatten()
    }
    pub(crate) fn interior_candidates(&self, from: Vec3, to: Vec3) -> Candidates<'_> {
        // Closed bounds conservatively contain the narrowphase's open interior.
        self.query(from, to - from, Vec3::ZERO, 0.)
    }
    pub(crate) fn sweep(&self, from: Vec3, delta: Vec3, half_extent: f32) -> Candidates<'_> {
        // The legacy TOI subtracts the center first; bounds use world coordinates.
        // Cover their f32 operation roundoff conservatively, without changing TOI.
        let magnitude = self
            .nodes
            .first()
            .map_or(Vec3::ONE, |root| {
                root.bounds.min.abs().max(root.bounds.max.abs())
            })
            .max(from.abs())
            .max(delta.abs())
            .max(Vec3::ONE);
        self.query(
            from,
            delta,
            Vec3::splat(half_extent) + magnitude * (8. * f32::EPSILON),
            1e-8,
        )
    }
    fn query(&self, from: Vec3, delta: Vec3, padding: Vec3, epsilon: f32) -> Candidates<'_> {
        let mut stack = [0; STACK];
        stack[0] = 0;
        Candidates {
            sensory: 0,
            nodes: &self.nodes,
            leaves: &self.leaves,
            from,
            delta,
            padding,
            epsilon,
            stack,
            len: usize::from(!self.nodes.is_empty()),
        }
    }
}
pub(crate) struct Candidates<'a> {
    sensory: u8,
    nodes: &'a [Node],
    leaves: &'a [Leaf],
    from: Vec3,
    delta: Vec3,
    padding: Vec3,
    epsilon: f32,
    stack: [u32; STACK],
    len: usize,
}
impl Iterator for Candidates<'_> {
    type Item = (usize, Vec3);
    fn next(&mut self) -> Option<Self::Item> {
        while self.len != 0 {
            self.len -= 1;
            let node = &self.nodes[self.stack[self.len] as usize];
            if self.sensory != 0 && node.sensory & self.sensory == 0 {
                continue;
            }
            if !node
                .bounds
                .intersects(self.from, self.delta, self.padding, self.epsilon)
            {
                continue;
            }
            if node.right == NONE {
                let leaf = self.leaves[node.left as usize];
                return Some((leaf.entity as usize, leaf.center));
            }
            self.stack[self.len] = node.left;
            self.stack[self.len + 1] = node.right;
            self.len += 2;
        }
        None
    }
}

/// Author-order segment candidates without per-query heap allocation. Required by
/// sensory transmission multiplication, whose floating-point order is observable.
pub(crate) struct OrderedCandidates {
    words: [u64; crate::model::MAX_ENTITIES.div_ceil(64)],
    word: usize,
    end: usize,
}
impl Iterator for OrderedCandidates {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        while self.word < self.end {
            let bits = &mut self.words[self.word];
            if *bits != 0 {
                let bit = bits.trailing_zeros() as usize;
                *bits &= *bits - 1;
                return Some(self.word * 64 + bit);
            }
            self.word += 1;
        }
        None
    }
}
impl Index {
    pub(crate) fn ordered_candidates(&self, from: Vec3, to: Vec3) -> OrderedCandidates {
        let mut out = OrderedCandidates {
            words: [0; crate::model::MAX_ENTITIES.div_ceil(64)],
            word: crate::model::MAX_ENTITIES.div_ceil(64),
            end: 0,
        };
        let mut candidates = self.candidates(from, to);
        candidates.sensory = 2;
        for (i, _) in candidates {
            let word = i / 64;
            out.words[word] |= 1u64 << (i % 64);
            out.word = out.word.min(word);
            out.end = out.end.max(word + 1);
        }
        out
    }
}
