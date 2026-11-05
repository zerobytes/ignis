//! Truncated f64 point-to-height-mesh distance, with a cold regular-grid BVH.
//! No per-query allocations; sign is supplied by the height-field solid.
use super::*;
struct Node {
    lo: DVec3,
    hi: DVec3,
    range: [usize; 4],
    children: Option<[usize; 2]>,
    minimum_up: f64,
}
pub(super) struct Hit {
    pub distance: f64,
    pub point: Option<DVec3>,
}
pub(super) struct Grid {
    nodes: Vec<Node>,
}
fn point(g: &Raster, x: usize, z: usize) -> DVec3 {
    DVec3::new(
        x as f64 * g.patch.spacing_meters,
        g.heights[z * g.width() + x],
        z as f64 * g.patch.spacing_meters,
    )
}
fn segment(p: DVec3, a: DVec3, b: DVec3) -> DVec3 {
    let d = b - a;
    let t = ((p - a).dot(d) / d.length_squared()).clamp(0., 1.);
    a + d * t
}
fn triangle(p: DVec3, a: DVec3, b: DVec3, c: DVec3, n: DVec3) -> DVec3 {
    let q = p - n * ((p - a).dot(n) / n.length_squared());
    if (b - a).cross(q - a).dot(n) >= 0.
        && (c - b).cross(q - b).dot(n) >= 0.
        && (a - c).cross(q - c).dot(n) >= 0.
    {
        q
    } else {
        [segment(p, a, b), segment(p, b, c), segment(p, c, a)]
            .into_iter()
            .min_by(|a, b| p.distance_squared(*a).total_cmp(&p.distance_squared(*b)))
            .unwrap_or(a)
    }
}
impl Grid {
    pub(super) fn new(g: &Raster) -> Self {
        let mut out = Self { nodes: vec![] };
        out.build(
            g,
            [
                0,
                0,
                usize::from(g.patch.cells[0]),
                usize::from(g.patch.cells[1]),
            ],
        );
        out
    }
    fn build(&mut self, g: &Raster, r: [usize; 4]) -> usize {
        let mut lo = point(g, r[0], r[1]);
        let mut hi = lo;
        for z in r[1]..=r[3] {
            for x in r[0]..=r[2] {
                let p = point(g, x, z);
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        let index = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            range: r,
            children: None,
            minimum_up: 1.,
        });
        let (dx, dz) = (r[2] - r[0], r[3] - r[1]);
        if dx * dz > 16 {
            let (a, b) = if dx >= dz {
                let m = (r[0] + r[2]) / 2;
                ([r[0], r[1], m, r[3]], [m, r[1], r[2], r[3]])
            } else {
                let m = (r[1] + r[3]) / 2;
                ([r[0], r[1], r[2], m], [r[0], m, r[2], r[3]])
            };
            let children = [self.build(g, a), self.build(g, b)];
            self.nodes[index].minimum_up = self.nodes[children[0]]
                .minimum_up
                .min(self.nodes[children[1]].minimum_up);
            self.nodes[index].children = Some(children);
        } else {
            let mut minimum = 1f64;
            for z in r[1]..r[3] {
                for x in r[0]..r[2] {
                    let (a, b, c, d) = (
                        point(g, x, z),
                        point(g, x + 1, z),
                        point(g, x, z + 1),
                        point(g, x + 1, z + 1),
                    );
                    for n in [(c - a).cross(b - a), (b - d).cross(c - d)] {
                        minimum = minimum.min(n.y / n.length());
                    }
                }
            }
            self.nodes[index].minimum_up = minimum;
        }
        index
    }
    fn bound(&self, index: usize, p: DVec3) -> f64 {
        let n = &self.nodes[index];
        p.distance_squared(p.clamp(n.lo, n.hi))
    }
    pub(super) fn query(&self, g: &Raster, p: DVec3, cap: f64, maximum_up: Option<f64>) -> Hit {
        let mut best = cap * cap;
        let mut hit = None;
        let mut stack = [0usize; 64];
        let mut count = 1;
        // u16 grid axes imply split depth<=32; DFS pending siblings<=33.
        while count > 0 {
            count -= 1;
            let index = stack[count];
            let node = &self.nodes[index];
            if self.bound(index, p) >= best
                || maximum_up.is_some_and(|limit| node.minimum_up > limit)
            {
                continue;
            }
            if let Some([a, b]) = node.children {
                let (near, far) = if self.bound(a, p) <= self.bound(b, p) {
                    (a, b)
                } else {
                    (b, a)
                };
                stack[count] = far;
                stack[count + 1] = near;
                count += 2;
            } else {
                let r = node.range;
                for z in r[1]..r[3] {
                    for x in r[0]..r[2] {
                        let (a, b, c, d) = (
                            point(g, x, z),
                            point(g, x + 1, z),
                            point(g, x, z + 1),
                            point(g, x + 1, z + 1),
                        );
                        for [a, b, c] in [[a, c, b], [d, b, c]] {
                            let n = (b - a).cross(c - a);
                            if maximum_up.is_some_and(|limit| n.y / n.length() > limit) {
                                continue;
                            }
                            let q = triangle(p, a, b, c, n);
                            let squared = p.distance_squared(q);
                            if squared < best {
                                best = squared;
                                hit = Some(q);
                            }
                        }
                    }
                }
            }
        }
        Hit {
            distance: best.sqrt(),
            point: hit,
        }
    }
}
