//! Horizon cluster hierarchy: a mesh cut into clusters of at most
//! `CLUSTER_TRIANGLES` triangles, then, level after level, neighbouring
//! clusters grouped, their union simplified to half with the group's outer
//! border locked, and the result cut into clusters again. Every cluster keeps
//! the original vertices it uses, so attributes (material coordinates,
//! normals, colours) stay exact at every level.
//!
//! Each cluster stores its own error and the error of the group that
//! replaced it (its parent), both as a sphere and a world distance. A
//! renderer draws a cluster when its own error projects under the screen
//! tolerance and its parent's does not. Errors and spheres only grow towards
//! the roots, so this test, run on every cluster independently, picks a cut
//! with no gaps or overlaps, and a group's locked border always meets its
//! neighbours exactly.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const CLUSTER_TRIANGLES: usize = 128;
const CLUSTER_VERTICES: usize = 128;
const GROUP_CLUSTERS: usize = 8;
/// A group that keeps more than this share of its triangles stops there:
/// its clusters become roots.
const STUCK: f32 = 0.85;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bound {
    pub center: [f32; 3],
    pub radius: f32,
    /// World distance the cluster's surface may stray from the source.
    pub error: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cluster {
    /// First triangle and triangle count in `Dag::triangles`.
    pub first: u32,
    pub count: u32,
    pub level: u8,
    pub own: Bound,
    /// The group that replaced it; infinite error for a root.
    pub parent: Bound,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Dag {
    /// Triangles over the source vertices, cluster after cluster.
    pub triangles: Vec<[u32; 3]>,
    pub clusters: Vec<Cluster>,
}

impl Dag {
    /// Clusters drawn when every error must stay under `tolerance` metres
    /// seen from infinitely close: the finest cut, the source itself.
    pub fn levels(&self) -> usize {
        self.clusters
            .iter()
            .map(|c| c.level as usize + 1)
            .max()
            .unwrap_or(0)
    }
    /// Triangles of the cut for a view where a world error `e` at distance
    /// `d` spans `e * focal / d` pixels; used for inspection.
    pub fn cut_triangles(&self, eye: [f32; 3], focal: f32, tolerance_px: f32) -> usize {
        let projected = |b: &Bound| {
            if !b.error.is_finite() {
                return f32::INFINITY;
            }
            let d = (dist(b.center, eye) - b.radius).max(1e-3);
            b.error * focal / d
        };
        self.clusters
            .iter()
            .filter(|c| projected(&c.own) <= tolerance_px && projected(&c.parent) > tolerance_px)
            .map(|c| c.count as usize)
            .sum()
    }
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The smallest of two quick spheres around points: good enough bounds,
/// always enclosing.
fn sphere(points: impl Iterator<Item = [f32; 3]> + Clone) -> ([f32; 3], f32) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in points.clone() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] > hi[0] {
        return ([0.; 3], 0.);
    }
    let c = [
        (lo[0] + hi[0]) * 0.5,
        (lo[1] + hi[1]) * 0.5,
        (lo[2] + hi[2]) * 0.5,
    ];
    let r = points.map(|p| dist(p, c)).fold(0f32, f32::max);
    (c, r)
}

/// A sphere enclosing spheres.
fn enclose(spheres: &[([f32; 3], f32)]) -> ([f32; 3], f32) {
    let (c, _) = sphere(spheres.iter().map(|s| s.0));
    let r = spheres
        .iter()
        .map(|(p, r)| dist(*p, c) + r)
        .fold(0f32, f32::max);
    (c, r)
}

/// Cuts triangles into clusters of nearby, connected triangles.
fn cut(triangles: &[[u32; 3]], adapter: &meshopt::VertexDataAdapter<'_>) -> Vec<Vec<[u32; 3]>> {
    let indices: &[u32] = bytemuck::cast_slice(triangles);
    let meshlets =
        meshopt::build_meshlets(indices, adapter, CLUSTER_VERTICES, CLUSTER_TRIANGLES, 0.);
    meshlets
        .iter()
        .map(|m| {
            m.triangles
                .chunks_exact(3)
                .map(|t| {
                    [
                        m.vertices[t[0] as usize],
                        m.vertices[t[1] as usize],
                        m.vertices[t[2] as usize],
                    ]
                })
                .collect()
        })
        .collect()
}

/// Builds the hierarchy of a mesh. Empty input gives an empty hierarchy.
pub fn build(positions: &[[f32; 3]], triangles: &[[u32; 3]]) -> Dag {
    let mut dag = Dag::default();
    if triangles.is_empty() || positions.is_empty() {
        return dag;
    }
    let adapter = match meshopt::VertexDataAdapter::new(bytemuck::cast_slice(positions), 12, 0) {
        Ok(a) => a,
        Err(_) => return dag,
    };
    // Vertices split by seams share a position: borders and grouping go by
    // position, so a seam is never mistaken for an open edge between groups.
    let mut welded = vec![0u32; positions.len()];
    let mut by_position: HashMap<[u32; 3], u32> = HashMap::new();
    for (i, p) in positions.iter().enumerate() {
        let next = by_position.len() as u32;
        welded[i] = *by_position.entry(p.map(f32::to_bits)).or_insert(next);
    }
    let welded_count = by_position.len();
    let bound_of = |tris: &[[u32; 3]], error: f32| {
        let (center, radius) = sphere(tris.iter().flatten().map(|v| positions[*v as usize]));
        Bound {
            center,
            radius,
            error,
        }
    };
    let root = Bound {
        center: [0.; 3],
        radius: 0.,
        error: f32::INFINITY,
    };
    let push = |dag: &mut Dag, tris: Vec<[u32; 3]>, level: u8, own: Bound| {
        let first = dag.triangles.len() as u32;
        dag.triangles.extend_from_slice(&tris);
        dag.clusters.push(Cluster {
            first,
            count: tris.len() as u32,
            level,
            own,
            parent: root,
        });
        dag.clusters.len() - 1
    };
    let mut current = vec![];
    for tris in cut(triangles, &adapter) {
        let own = bound_of(&tris, 0.);
        current.push(push(&mut dag, tris, 0, own));
    }
    let mut lock = vec![false; positions.len()];
    let mut groups_of = vec![0u32; welded_count];
    let mut stamp = vec![u32::MAX; welded_count];
    for level in 1..=24u8 {
        if current.len() <= 1 {
            break;
        }
        // Group neighbouring clusters.
        let mut cluster_indices = vec![];
        let mut counts = vec![];
        for &c in &current {
            let cl = &dag.clusters[c];
            let tris = &dag.triangles[cl.first as usize..(cl.first + cl.count) as usize];
            cluster_indices.extend(tris.iter().flatten().map(|v| welded[*v as usize]));
            counts.push(cl.count * 3);
        }
        let mut partition = vec![0u32; current.len()];
        let groups = meshopt::partition_clusters(
            &mut partition,
            &cluster_indices,
            &counts,
            welded_count,
            GROUP_CLUSTERS,
        );
        let mut members = vec![vec![]; groups];
        for (k, &c) in current.iter().enumerate() {
            members[partition[k] as usize].push(c);
        }
        // A position is on a group border when triangles of two groups use it.
        for (g, list) in members.iter().enumerate() {
            for &c in list {
                let cl = &dag.clusters[c];
                for v in dag.triangles[cl.first as usize..(cl.first + cl.count) as usize]
                    .iter()
                    .flatten()
                {
                    let w = welded[*v as usize] as usize;
                    if stamp[w] != level as u32 {
                        stamp[w] = level as u32;
                        groups_of[w] = g as u32;
                    } else if groups_of[w] != g as u32 {
                        groups_of[w] = u32::MAX;
                    }
                }
            }
        }
        let mut next = vec![];
        for list in &members {
            let mut merged: Vec<[u32; 3]> = vec![];
            for &c in list {
                let cl = &dag.clusters[c];
                merged.extend_from_slice(
                    &dag.triangles[cl.first as usize..(cl.first + cl.count) as usize],
                );
            }
            for v in merged.iter().flatten() {
                lock[*v as usize] = groups_of[welded[*v as usize] as usize] == u32::MAX;
            }
            let mut error = 0f32;
            let simplified = meshopt::simplify_with_locks(
                bytemuck::cast_slice(&merged),
                &adapter,
                &lock,
                (merged.len() / 2) * 3,
                f32::MAX,
                meshopt::SimplifyOptions::ErrorAbsolute | meshopt::SimplifyOptions::Sparse,
                Some(&mut error),
            );
            for v in merged.iter().flatten() {
                lock[*v as usize] = false;
            }
            let reduced: Vec<[u32; 3]> = bytemuck::cast_slice(&simplified).to_vec();
            if reduced.is_empty() || reduced.len() as f32 > merged.len() as f32 * STUCK {
                // Cannot halve without moving its border: these stay roots.
                continue;
            }
            // The group's error covers every child's, and its sphere every
            // child's sphere, so the projected error only grows upwards.
            let children: Vec<_> = list.iter().map(|&c| dag.clusters[c].own).collect();
            let child_error = children.iter().map(|b| b.error).fold(0f32, f32::max);
            let (center, radius) = enclose(
                &children
                    .iter()
                    .map(|b| (b.center, b.radius))
                    .collect::<Vec<_>>(),
            );
            let group = Bound {
                center,
                radius,
                error: child_error + error.max(0.),
            };
            for &c in list {
                dag.clusters[c].parent = group;
            }
            for tris in cut(&reduced, &adapter) {
                next.push(push(&mut dag, tris, level, group));
            }
        }
        if next.len() >= current.len() {
            // No progress: the new clusters are roots as they are.
            break;
        }
        current = next;
    }
    dag
}

/// Static assets with at least this many triangles get a hierarchy.
pub const MIN_TRIANGLES: usize = 20_000;
const OWNER: &str = "horizon:";

/// Whether an asset of the scene may be drawn by clusters: big, static
/// (no rig or clips) and not already given levels by a generator.
fn eligible(asset: &crate::meshes::Asset, lods: &crate::mesh_lods::Document) -> bool {
    asset.geometry.triangles.len() >= MIN_TRIANGLES
        && asset.rig.is_none()
        && asset.clips.is_empty()
        && !lods.botanical.iter().any(|p| p.owns(&asset.id))
        && !lods
            .generated
            .iter()
            .any(|p| !p.owner.starts_with(OWNER) && p.owns(&asset.id))
}

/// Brings the scene's cluster hierarchies up to date: every big static asset
/// placed in the scene has one, as a Horizon pack drawn by clusters from the
/// first level on; stale and orphaned ones go. Hierarchies are derived data,
/// built in parallel and never saved. Returns failures, which leave full
/// detail.
pub(crate) fn refresh_packs(
    scene: &crate::model::Scene,
    lods: &mut std::sync::Arc<crate::mesh_lods::Document>,
) -> Vec<String> {
    if std::env::var_os("IGNIS_HORIZON_CLUSTERS_OFF").is_some() {
        if lods.generated.iter().any(|p| p.owner.starts_with(OWNER)) {
            std::sync::Arc::make_mut(lods)
                .generated
                .retain(|p| !p.owner.starts_with(OWNER));
        }
        return vec![];
    }
    let meshes = &scene.meshes;
    let wanted: Vec<&crate::meshes::Asset> = meshes
        .assets
        .iter()
        .filter(|a| eligible(a, lods) && meshes.instances.iter().any(|i| i.asset == a.id))
        .collect();
    let owner = |a: &crate::meshes::Asset| format!("{OWNER}{}", a.id);
    let keep = |p: &super::generated::Pack| {
        !p.owner.starts_with(OWNER)
            || (p.matches(meshes) && wanted.iter().any(|a| owner(a) == p.owner))
    };
    let missing: Vec<_> = wanted
        .iter()
        .filter(|a| {
            !lods
                .generated
                .iter()
                .any(|p| p.owner == owner(a) && p.matches(meshes))
        })
        .copied()
        .collect();
    if missing.is_empty() && lods.generated.iter().all(|p| keep(p)) {
        return vec![];
    }
    let started = std::time::Instant::now();
    let built: Vec<_> = std::thread::scope(|scope| {
        let jobs: Vec<_> = missing
            .iter()
            .map(|a| scope.spawn(move || pack(a)))
            .collect();
        jobs.into_iter()
            .map(|j| {
                j.join()
                    .unwrap_or_else(|_| Err(crate::model::invalid("Cluster build panicked")))
            })
            .collect()
    });
    let document = std::sync::Arc::make_mut(lods);
    document.generated.retain(|p| keep(p));
    let mut errors = vec![];
    for (a, result) in missing.iter().zip(built) {
        match result {
            Ok(p) => document.generated.push(std::sync::Arc::new(p)),
            Err(e) => errors.push(format!("{}: {}", a.id, e.message)),
        }
    }
    if !missing.is_empty() {
        eprintln!(
            "Horizon clusters built for {} assets in {:.1} s",
            missing.len(),
            started.elapsed().as_secs_f64()
        );
    }
    errors
}

fn pack(asset: &crate::meshes::Asset) -> crate::model::Result<super::generated::Pack> {
    let g = &asset.geometry;
    let dag = build(&g.positions, &g.triangles);
    if dag.clusters.is_empty() {
        return Err(crate::model::invalid("No clusters"));
    }
    let (center, _) = sphere(g.positions.iter().copied());
    let pack = super::generated::Pack {
        owner: format!("{OWNER}{}", asset.id),
        source: vec![(asset.id.clone(), g.clone())],
        source_triangles: g.triangles.len(),
        center,
        half_extents: None,
        hysteresis: 0.,
        // Clusters choose their own detail at every distance.
        levels: vec![super::generated::Level {
            distance_m: 1e-3,
            assets: vec![],
        }],
        clusters: Some(std::sync::Arc::new(dag)),
    };
    pack.validate()?;
    Ok(pack)
}
