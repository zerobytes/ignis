//! Noise-clipped offset surface. Derived geometry never modifies its bark support.
use super::*;
#[derive(Clone, Debug)]
pub struct Binding {
    pub organ: usize,
    pub u: f64,
    pub local: DVec3,
}
#[derive(Clone, Debug)]
pub struct Derived {
    pub asset: usize,
    pub bindings: Vec<Binding>,
}
#[derive(Clone, Copy)]
struct Node {
    p: DVec3,
    n: DVec3,
    organ: usize,
    u: f64,
}
#[derive(Clone, Copy)]
struct Point {
    w: [f64; 3],
    score: f64,
}
fn clip(poly: &[Point], cut: f64, above: bool) -> Vec<Point> {
    let mut out = vec![];
    if poly.is_empty() {
        return out;
    }
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let ina = if above {
            a.score >= cut
        } else {
            a.score <= cut
        };
        let inb = if above {
            b.score >= cut
        } else {
            b.score <= cut
        };
        if ina {
            out.push(a);
        }
        if ina != inb {
            let t = (cut - a.score) / (b.score - a.score);
            out.push(Point {
                w: std::array::from_fn(|j| a.w[j] + (b.w[j] - a.w[j]) * t),
                score: cut,
            });
        }
    }
    out
}
fn fraction(mut v: [f64; 3], t: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    let [a, b, c] = v;
    if t <= a {
        1.
    } else if t >= c {
        0.
    } else if t < b {
        1. - (t - a).powi(2) / ((b - a) * (c - a))
    } else {
        (c - t).powi(2) / ((c - a) * (c - b))
    }
}
fn triangulate(
    positions: &[[f32; 3]],
    mut ids: Vec<u32>,
    reference: DVec3,
) -> Result<Vec<[u32; 3]>> {
    ids.dedup();
    if ids.len() > 1 && ids.first() == ids.last() {
        ids.pop();
    }
    let point = |i: u32| DVec3::from_array(positions[i as usize].map(f64::from));
    let normal = reference.normalize_or_zero();
    let mut result = vec![];
    while ids.len() >= 3 {
        let mut ear = None;
        let mut collinear = None;
        for j in 0..ids.len() {
            let a = point(ids[(j + ids.len() - 1) % ids.len()]);
            let b = point(ids[j]);
            let c = point(ids[(j + 1) % ids.len()]);
            let precision = a.abs().max(b.abs()).max(c.abs()).max_element().max(1.)
                * f64::from(f32::EPSILON)
                * 2.;
            let eps = a.distance(b).max(b.distance(c)).max(c.distance(a)) * precision * 2.;
            let turn = (b - a).cross(c - a).dot(normal);
            if turn.abs() <= eps {
                collinear = Some(j);
                continue;
            }
            if turn < 0. {
                continue;
            }
            let inside = ids.iter().enumerate().any(|(k, &id)| {
                if k == j || k == (j + 1) % ids.len() || k == (j + ids.len() - 1) % ids.len() {
                    return false;
                }
                let p = point(id);
                (b - a).cross(p - a).dot(normal) >= -eps
                    && (c - b).cross(p - b).dot(normal) >= -eps
                    && (a - c).cross(p - c).dot(normal) >= -eps
            });
            if !inside {
                ear = Some(j);
                break;
            }
        }
        if let Some(j) = ear {
            result.push([
                ids[(j + ids.len() - 1) % ids.len()],
                ids[j],
                ids[(j + 1) % ids.len()],
            ]);
            ids.remove(j);
        } else if let Some(j) = collinear {
            ids.remove(j);
        } else {
            return Err(invalid(format!(
                "Moss border cannot be triangulated over its bark support near {:?}",
                point(ids[0]).to_array()
            )));
        }
    }
    Ok(result)
}
#[derive(Clone, Copy)]
struct Site {
    rest: DVec3,
    normal: DVec3,
    height: f64,
    organ: usize,
    u: f64,
}
struct Output<'a> {
    geometry: meshes::Geometry,
    bindings: Vec<Binding>,
    sites: Vec<Site>,
    site_map: BTreeMap<(u32, u32, u8), u32>,
    vertex_sites: Vec<u32>,
    vertex_normals: Vec<DVec3>,
    vertex_map: BTreeMap<(u32, [u32; 3]), u32>,
    poses: &'a [Pose],
    thickness: f64,
    threshold: f64,
    width: f64,
    edge_shading: bool,
}
impl<'a> Output<'a> {
    fn new(poses: &'a [Pose], thickness: f64, threshold: f64, width: f64, edge_shading: bool) -> Self {
        Self {
            geometry: meshes::Geometry {
                positions: vec![],
                triangles: vec![],
                material_edge: edge_shading.then(Vec::new), material_coordinates: Some(vec![]),
            },
            bindings: vec![],
            sites: vec![],
            site_map: BTreeMap::new(),
            vertex_sites: vec![],
            vertex_normals: vec![],
            vertex_map: BTreeMap::new(),
            poses,
            thickness,
            threshold,
            width,
            edge_shading,
        }
    }
    fn site(
        &mut self,
        t: &[u32; 3],
        v: Point,
        nodes: &[Node],
        scores: &[f64],
        cuts: &[f64],
    ) -> u32 {
        let dominant = (0..3).max_by(|&a, &b| v.w[a].total_cmp(&v.w[b])).unwrap();
        let (key, rest, normal, score, support) = if v.w[dominant] >= 1. - 1e-10 {
            let id = t[dominant];
            let n = nodes[id as usize];
            ((id, id, 0), n.p, n.n, scores[id as usize], n)
        } else {
            let mut order = [0, 1, 2];
            order.sort_by(|&a, &b| v.w[b].total_cmp(&v.w[a]));
            let a = t[order[0]].min(t[order[1]]);
            let b = t[order[0]].max(t[order[1]]);
            let cut = cuts
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| (**a - v.score).abs().total_cmp(&(**b - v.score).abs()))
                .unwrap()
                .0;
            let u = ((cuts[cut] - scores[a as usize]) / (scores[b as usize] - scores[a as usize]))
                .clamp(0., 1.);
            let na = nodes[a as usize];
            let nb = nodes[b as usize];
            (
                (a, b, cut as u8 + 1),
                na.p.lerp(nb.p, u),
                na.n.lerp(nb.n, u).normalize_or_zero(),
                cuts[cut],
                if u < 0.5 { na } else { nb },
            )
        };
        *self.site_map.entry(key).or_insert_with(|| {
            let id = self.sites.len() as u32;
            let u = ((score - self.threshold) / self.width).clamp(0., 1.);
            self.sites.push(Site {
                rest,
                normal,
                height: self.thickness * u * u * (3. - 2. * u),
                organ: support.organ,
                u: support.u,
            });
            id
        })
    }
    fn vertex(&mut self, site: u32, normal: DVec3) -> Result<u32> {
        let n = normal.normalize_or_zero();
        let s = self.sites[site as usize];
        let p = (s.rest + n * s.height).as_vec3().to_array();
        let key = (site, p.map(|v| if v == 0. { 0 } else { v.to_bits() }));
        if let Some(&id) = self.vertex_map.get(&key) {
            return Ok(id);
        }
        if self.geometry.positions.len() >= MAX_VERTICES {
            return Err(invalid("Moss layer exceeds derived vertex budget"));
        }
        let id = self.geometry.positions.len() as u32;
        self.geometry.positions.push(p);
        if self.edge_shading {self.geometry.material_edge.as_mut().unwrap().push((s.height/self.thickness).clamp(0.,1.) as f32);}
        self.geometry
            .material_coordinates
            .as_mut()
            .unwrap()
            .push(s.rest.as_vec3().to_array());
        if let Some(pose)=self.poses.get(s.organ) {
            let frame=pose.at(s.u);
            self.bindings.push(Binding {organ:s.organ,u:s.u,
                local:frame.local(DVec3::from_array(p.map(f64::from))-frame.p)});
        }
        self.vertex_sites.push(site);
        self.vertex_normals.push(n);
        self.vertex_map.insert(key, id);
        Ok(id)
    }
    fn triangle(&mut self, mut t: [u32; 3], outward: Option<DVec3>) -> Result<()> {
        let [a, b, c] =
            t.map(|i| DVec3::from_array(self.geometry.positions[i as usize].map(f64::from)));
        let cross = (b - a).cross(c - a);
        let precision =
            a.abs().max(b.abs()).max(c.abs()).max_element().max(1.) * f64::from(f32::EPSILON) * 2.;
        if cross.length() <= a.distance(b).max(b.distance(c)).max(c.distance(a)) * precision * 2. {
            return Ok(());
        }
        if outward.is_some_and(|n| cross.dot(n) < 0.) {
            t.swap(1, 2);
        }
        if self.geometry.triangles.len() >= MAX_TRIANGLES {
            return Err(invalid("Moss layer exceeds derived triangle budget"));
        }
        self.geometry.triangles.push(t);
        Ok(())
    }
    fn cushions(&mut self, layer: &super::super::moss_layer::Layer) -> Result<()> {
        let Some(relief) = &layer.relief else { return Ok(()); };
        if relief.strength == 0. { return Ok(()); }
        // Refine only the already clipped coating, never the bark or uncovered area.
        for _ in 0..24 {
            let mut split = BTreeMap::new();
            for t in &self.geometry.triangles {
                for j in 0..3 {
                    let a = t[j].min(t[(j+1)%3]);
                    let b = t[j].max(t[(j+1)%3]);
                    let sa = self.sites[self.vertex_sites[a as usize] as usize];
                    let sb = self.sites[self.vertex_sites[b as usize] as usize];
                    if sa.rest.distance(sb.rest) > relief.mesh_edge_m {
                        split.entry((a,b)).or_insert(0u32);
                        if self.geometry.positions.len() + split.len() > MAX_VERTICES {
                            return Err(invalid("Moss cushion refinement exceeds the derived vertex budget; increase the coating mesh edge size"));
                        }
                    }
                }
            }
            if split.is_empty() { break; }
            for (&(a,b), id) in &mut split {
                let sa = self.sites[self.vertex_sites[a as usize] as usize];
                let sb = self.sites[self.vertex_sites[b as usize] as usize];
                let n = (self.vertex_normals[a as usize]+self.vertex_normals[b as usize]).normalize_or_zero();
                let site = self.sites.len() as u32;
                self.sites.push(Site { rest:(sa.rest+sb.rest)*0.5, normal:n,
                    height:(sa.height+sb.height)*0.5, organ:sa.organ,
                    u:if sa.organ==sb.organ {(sa.u+sb.u)*0.5} else {sa.u} });
                *id = self.vertex(site,n)?;
            }
            let mut next = vec![];
            for t in &self.geometry.triangles {
                let mids = std::array::from_fn::<_,3,_>(|j| split.get(&(t[j].min(t[(j+1)%3]),t[j].max(t[(j+1)%3]))).copied());
                match mids {
                    [None,None,None] => next.push(*t),
                    [Some(a),Some(b),Some(c)] => next.extend([[t[0],a,c],[a,t[1],b],[c,b,t[2]],[a,b,c]]),
                    _ => {
                        let j=(0..3).find(|&j| mids[j].is_some() && mids[(j+1)%3].is_none()).unwrap();
                        let (a,b,c,m)=(t[j],t[(j+1)%3],t[(j+2)%3],mids[j].unwrap());
                        if let Some(n)=mids[(j+2)%3] {next.extend([[a,m,n],[m,b,c],[m,c,n]]);}
                        else {next.extend([[a,m,c],[m,b,c]]);}
                    }
                }
                if next.len()>MAX_TRIANGLES {return Err(invalid("Moss cushion refinement exceeds the derived triangle budget"));}
            }
            self.geometry.triangles=next;
        }
        if self.geometry.triangles.iter().any(|t| (0..3).any(|j| {
            let a=self.sites[self.vertex_sites[t[j] as usize] as usize].rest;
            let b=self.sites[self.vertex_sites[t[(j+1)%3] as usize] as usize].rest;
            a.distance(b)>relief.mesh_edge_m*(1.+1e-9)
        })) {return Err(invalid("Moss cushion refinement did not reach the requested mesh edge size"));}
        for i in 0..self.geometry.positions.len() {
            let s=self.sites[self.vertex_sites[i] as usize];
            let p=s.rest+self.vertex_normals[i]*(s.height*relief.sample(s.rest,layer.seed));
            if !p.is_finite() {return Err(invalid("Moss cushion displacement must stay finite"));}
            self.geometry.positions[i]=p.as_vec3().to_array();
            if let Some(pose)=self.poses.get(s.organ) {
                let f=pose.at(s.u);
                self.bindings[i].local=f.local(DVec3::from_array(self.geometry.positions[i].map(f64::from))-f.p);
            }
        }
        Ok(())
    }
    fn bevel(&mut self, repairs: &std::collections::BTreeSet<(u32, u32)>) -> Result<()> {
        if repairs.is_empty() {
            return Ok(());
        }
        let mut edges = BTreeMap::<(u32, u32), BTreeMap<(u32, u32), usize>>::new();
        for t in &self.geometry.triangles {
            for j in 0..3 {
                let mut a = t[j];
                let mut b = t[(j + 1) % 3];
                let sa = self.vertex_sites[a as usize];
                let sb = self.vertex_sites[b as usize];
                let key = (sa.min(sb), sa.max(sb));
                if !repairs.contains(&key) {
                    continue;
                }
                if sa > sb {
                    std::mem::swap(&mut a, &mut b);
                }
                *edges.entry(key).or_default().entry((a, b)).or_default() += 1;
            }
        }
        let start = self.geometry.triangles.len();
        for ((sa, sb), pairs) in edges {
            let boundary: Vec<_> = pairs
                .into_iter()
                .filter(|(_, n)| *n == 1)
                .map(|(p, _)| p)
                .collect();
            if boundary.len() != 2 {
                continue;
            }
            let [(a, b), (c, d)] = boundary[..] else {
                unreachable!()
            };
            let na = self.vertex_normals[a as usize];
            let nb = self.vertex_normals[b as usize];
            let nc = self.vertex_normals[c as usize];
            let nd = self.vertex_normals[d as usize];
            let mut prev = [a, b];
            for step in 1..=3 {
                let weights = (3 - step) as f64;
                let step = step as f64;
                let normals = [
                    (na * weights + nc * step).normalize_or_zero(),
                    (nb * weights + nd * step).normalize_or_zero(),
                ];
                let next = [self.vertex(sa, normals[0])?, self.vertex(sb, normals[1])?];
                let outward = Some((na + nb + nc + nd).normalize_or_zero());
                self.triangle([prev[0], prev[1], next[1]], outward)?;
                self.triangle([prev[0], next[1], next[0]], outward)?;
                prev = next;
            }
        }
        // Close the small corner left where three or more rounded bevels meet.
        let mut caps = BTreeMap::<u32, BTreeMap<(u32, u32), usize>>::new();
        for t in &self.geometry.triangles[start..] {
            for j in 0..3 {
                let a = t[j];
                let b = t[(j + 1) % 3];
                let site = self.vertex_sites[a as usize];
                if site == self.vertex_sites[b as usize] {
                    *caps
                        .entry(site)
                        .or_default()
                        .entry((a.min(b), a.max(b)))
                        .or_default() += 1;
                }
            }
        }
        for (site, edges) in caps {
            let edges: Vec<_> = edges
                .into_iter()
                .filter(|(_, n)| *n == 1)
                .map(|(p, _)| p)
                .collect();
            if edges.len() < 3 {
                continue;
            }
            let mut adjacency = BTreeMap::<u32, Vec<u32>>::new();
            for &(a, b) in &edges {
                adjacency.entry(a).or_default().push(b);
                adjacency.entry(b).or_default().push(a);
            }
            if adjacency.values().any(|n| n.len() != 2) {
                continue;
            }
            let n = adjacency
                .keys()
                .map(|&v| self.vertex_normals[v as usize])
                .sum::<DVec3>()
                .normalize_or_zero();
            if n.length_squared() < 0.9 {
                continue;
            }
            let center = self.vertex(site, n)?;
            for (a, b) in edges {
                self.triangle([a, b, center], Some(n))?;
            }
        }
        Ok(())
    }
}
pub(super) fn append(
    wood: &Builder,
    foliage: &Builder,
    poses: &[Pose],
    recipe: &Recipe,
    skin: Option<&super::super::wood_bundle::Skin>,
    document: &mut meshes::Document,
    detail: Option<super::Detail>,
) -> Result<Option<Derived>> {
    let tolerance = detail.map_or(0., |d| d.tolerance);
    let Some(cfg) = &recipe.settings.moss_layer else {
        return Ok(None);
    };
    let mut geometry = meshes::Geometry {
        positions: vec![],
        triangles: vec![],
        material_edge: None, material_coordinates: Some(vec![]),
    };
    let mut bindings = vec![];
    if cfg.coverage > 0. {
        let mut normals = vec![glam::Vec3::ZERO; wood.positions.len()];
        crate::mesh_normals::accumulate(&wood.triangles, &wood.positions, &mut normals);
        let mut common = std::collections::HashMap::<[u32; 3], DVec3>::new();
        let key = |p: [f32; 3]| p.map(|v| if v == 0. { 0 } else { v.to_bits() });
        for tri in &wood.triangles {
            let p = tri.map(|i| DVec3::from_array(wood.positions[i as usize].map(f64::from)));
            let face = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            for j in 0..3 {
                let a = (p[(j + 1) % 3] - p[j]).normalize_or_zero();
                let b = (p[(j + 2) % 3] - p[j]).normalize_or_zero();
                let angle = a.cross(b).length().atan2(a.dot(b));
                *common
                    .entry(key(wood.positions[tri[j] as usize]))
                    .or_default() += face * angle;
            }
        }
        let original_nodes: Vec<Node> = wood
            .positions
            .iter()
            .enumerate()
            .map(|(index, p)| {
                let (organ,u)=wood.vertices.get(index).map_or((0,0.),|v|(v.organ,v.u));
                let p64 = DVec3::from_array(p.map(f64::from));
                let actual = common.get(&key(*p)).copied().unwrap_or_default().normalize_or_zero();
                let n = if actual.length_squared() > 0.9 {
                    actual
                } else {
                    skin.filter(|s| s.axes[organ])
                        .map_or(normals[index].as_dvec3(), |s| s.normal_at(p64))
                };
                Node {
                    p: p64,
                    n,
                    organ,
                    u,
                }
            })
            .collect();
        let mut welded = std::collections::HashMap::new();
        let mut nodes: Vec<Node> = vec![];
        let mut remap = Vec::with_capacity(original_nodes.len());
        for node in original_nodes {
            let k = key(node.p.as_vec3().to_array());
            let id = *welded.entry(k).or_insert_with(|| {
                let id = nodes.len() as u32;
                nodes.push(node);
                id
            });
            remap.push(id);
        }
        let mut triangles: Vec<_> = wood
            .triangles
            .iter()
            .map(|t| t.map(|i| remap[i as usize]))
            .collect();
        // A coarser level resolves patches only as finely as its tolerance.
        let max_edge = (cfg.patch_size_m * 0.25).max(0.005).max(8. * tolerance);
        // Conforming midpoint refinement only where the substrate cannot resolve patches.
        for _ in 0..24 {
            let mut split = BTreeMap::new();
            for t in &triangles {
                for j in 0..3 {
                    let a = t[j].min(t[(j + 1) % 3]);
                    let b = t[j].max(t[(j + 1) % 3]);
                    if nodes[a as usize].p.distance(nodes[b as usize].p) > max_edge {
                        split.entry((a, b)).or_insert(0u32);
                    }
                }
            }
            if split.is_empty() {
                break;
            }
            if nodes.len() + split.len() > MAX_VERTICES {
                return Err(invalid(
                    "Moss support refinement exceeds derived vertex budget; increase patch size or refine the source differently",
                ));
            }
            for (&(a, b), id) in &mut split {
                let a = nodes[a as usize];
                let b = nodes[b as usize];
                *id = nodes.len() as u32;
                nodes.push(Node {
                    p: (a.p + b.p) * 0.5,
                    n: (a.n + b.n).normalize_or_zero(),
                    organ: a.organ,
                    u: if a.organ == b.organ {
                        (a.u + b.u) * 0.5
                    } else {
                        a.u
                    },
                });
            }
            let mut next = vec![];
            for t in &triangles {
                let mids = std::array::from_fn::<_, 3, _>(|j| {
                    split
                        .get(&(t[j].min(t[(j + 1) % 3]), t[j].max(t[(j + 1) % 3])))
                        .copied()
                });
                match mids {
                    [None, None, None] => next.push(*t),
                    [Some(a), Some(b), Some(c)] => {
                        next.extend([[t[0], a, c], [a, t[1], b], [c, b, t[2]], [a, b, c]])
                    }
                    _ => {
                        let j = (0..3)
                            .find(|&j| mids[j].is_some() && mids[(j + 1) % 3].is_none())
                            .unwrap();
                        let a = t[j];
                        let b = t[(j + 1) % 3];
                        let c = t[(j + 2) % 3];
                        let m = mids[j].unwrap();
                        if let Some(n) = mids[(j + 2) % 3] {
                            next.extend([[a, m, n], [m, b, c], [m, c, n]]);
                        } else {
                            next.extend([[a, m, c], [m, b, c]]);
                        }
                    }
                }
                if next.len() > MAX_TRIANGLES {
                    return Err(invalid(
                        "Moss support refinement exceeds derived triangle budget",
                    ));
                }
            }
            triangles = next;
        }
        let noise = cfg.noise();
        let habitat = cfg.habitat.as_ref().filter(|h| h.strength > 0. && cfg.coverage < 1. && !triangles.is_empty());
        let mut concavity = vec![];
        let occlusion = if let Some(h) = habitat {
            concavity = vec![(0f64, 0u32); nodes.len()];
            for t in &triangles {
                for j in 0..3 {
                    let a = t[j] as usize;
                    for k in [(j+1)%3, (j+2)%3] {
                        let d = nodes[t[k] as usize].p - nodes[a].p;
                        let square = d.length_squared();
                        if square > 1e-20 {
                            concavity[a].0 += d.dot(nodes[a].n) / square;
                            concavity[a].1 += 1;
                        }
                    }
                }
            }
            Some(super::moss_habitat::Habitat::new(wood, foliage, h)?)
        } else { None };
        let scores: Vec<f64> = nodes.iter().enumerate().map(|(i,n)| {
            let noise = f64::from(noise.patch_density(n.p.as_vec3()));
            let Some(h) = habitat else { return noise; };
            let bvh = occlusion.as_ref().unwrap();
            let sun = DVec3::from_array(h.sun_direction).normalize();
            let up = DVec3::from_array(h.up).normalize();
            let sun_visibility = if n.n.dot(sun) > 0. {
                bvh.visibility(n.p,n.n,sun,h.foliage_opacity)
            } else { 0. };
            let sky_visibility = bvh.visibility(n.p,n.n,up,h.foliage_opacity);
            let (curve,count) = concavity[i];
            let retention = (curve / f64::from(count.max(1)) * h.retention_scale_m).clamp(0.,1.);
            h.score(n.p,n.n,retention,sun_visibility,sky_visibility,noise)
        }).collect();
        let areas: Vec<f64> = triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| nodes[i as usize].p);
                (b - a).cross(c - a).length() * 0.5
            })
            .collect();
        let total: f64 = areas.iter().sum();
        let threshold = if cfg.coverage == 1. {
            -1.
        } else {
            let (mut lo, mut hi) = (0., 1.);
            for _ in 0..34 {
                let mid = (lo + hi) * 0.5;
                let coated: f64 = triangles
                    .iter()
                    .zip(&areas)
                    .map(|(t, a)| a * fraction(t.map(|i| scores[i as usize]), mid))
                    .sum();
                if coated > total * cfg.coverage {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            (lo + hi) * 0.5
        };
        let width = (cfg.edge_width_m / cfg.patch_size_m).clamp(1e-8, 1.);
        // The darkened rim keeps its bands only while they are wider than
        // the tolerance.
        let cuts = if tolerance * 2. > cfg.edge_width_m {
            vec![threshold, threshold + width]
        } else {
            vec![
                threshold,
                threshold + width * 0.15,
                threshold + width * 0.4,
                threshold + width * 0.7,
                threshold + width,
            ]
        };
        let mut output = Output::new(poses, cfg.thickness_m, threshold, width, cfg.edge_darkening>0.);
        let mut repairs = std::collections::BTreeSet::new();
        for t in &triangles {
            let original = std::array::from_fn::<_, 3, _>(|j| Point {
                w: std::array::from_fn(|k| if j == k { 1. } else { 0. }),
                score: scores[t[j] as usize],
            });
            if original.iter().all(|p| p.score < threshold) {
                continue;
            }
            let reference = (nodes[t[1] as usize].p - nodes[t[0] as usize].p)
                .cross(nodes[t[2] as usize].p - nodes[t[0] as usize].p);
            if reference.length_squared() < 1e-30 {
                continue;
            }
            for band in 0..cuts.len() {
                let mut poly = clip(&original, cuts[band], true);
                if band + 1 < cuts.len() {
                    poly = clip(&poly, cuts[band + 1], false);
                }
                if poly.len() < 3 {
                    continue;
                }
                let sites: Vec<_> = poly
                    .iter()
                    .map(|v| output.site(t, *v, &nodes, &scores, &cuts))
                    .collect();
                let ids: Vec<_> = sites
                    .iter()
                    .map(|&i| output.vertex(i, output.sites[i as usize].normal))
                    .collect::<Result<_>>()?;
                let tris = match triangulate(&output.geometry.positions, ids, reference) {
                    Ok(tris) => tris,
                    Err(_) => {
                        // A constant-normal offset is a height graph over this face.
                        // Join its split normals to neighbouring faces below.
                        let ids: Vec<_> = sites
                            .iter()
                            .map(|&i| output.vertex(i, reference.normalize()))
                            .collect::<Result<_>>()?;
                        let tris = triangulate(&output.geometry.positions, ids, reference)?;
                        for j in 0..sites.len() {
                            let a = sites[j];
                            let b = sites[(j + 1) % sites.len()];
                            if a != b {
                                repairs.insert((a.min(b), a.max(b)));
                            }
                        }
                        tris
                    }
                };
                for tri in tris {
                    output.triangle(tri, None)?;
                }
            }
        }
        output.bevel(&repairs)?;
        output.cushions(cfg)?;
        geometry = output.geometry;
        bindings = output.bindings;
    }
    if !geometry.triangles.is_empty() {
        let mut used = vec![false; geometry.positions.len()];
        for t in &geometry.triangles {
            for &i in t {
                used[i as usize] = true;
            }
        }
        let mut remap = vec![0u32; used.len()];
        let mut next = 0u32;
        for (i, &keep) in used.iter().enumerate() {
            if keep {
                remap[i] = next;
                next += 1;
            }
        }
        for t in &mut geometry.triangles {
            *t = t.map(|i| remap[i as usize]);
        }
        let mut i = 0;
        geometry.positions.retain(|_| {
            let keep = used[i];
            i += 1;
            keep
        });
        let mut i = 0;
        geometry.material_coordinates.as_mut().unwrap().retain(|_| {
            let keep = used[i];
            i += 1;
            keep
        });
        if let Some(edge)=&mut geometry.material_edge {
            let mut i=0;edge.retain(|_|{let keep=used[i];i+=1;keep});
        }
        let mut i = 0;
        bindings.retain(|_| {
            let keep = used[i];
            i += 1;
            keep
        });
    }
    if geometry.triangles.is_empty() {
        geometry = meshes::Geometry {
            positions: vec![[0.; 3], [0.00001, 0., 0.], [0., 0., 0.00001]],
            triangles: vec![[0, 1, 2]],
            material_edge: None, material_coordinates: None,
        };
        if cfg.coverage>0. && cfg.edge_darkening>0. {geometry.material_edge=Some(vec![1.;3]);}
        bindings.clear();
    }
    let id = format!("{}_moss_layer", recipe.prefix);
    let asset = document.assets.len();
    document.assets.push(meshes::Asset {
        id: id.clone(),
        geometry: Arc::new(geometry),
        shading: meshes::Shading::Smooth,
        material: cfg.material()?,
        rig: None,
        clips: vec![],
    });
    document.instances.push(meshes::Instance {
        id: id.clone(),
        asset: id,
        position: recipe.settings.position,
        rotation: [0., 0., 0., 1.],
        scale: 1.,
        color: [1.; 3],
        playback: None,
        attachment: None,
    });
    Ok(Some(Derived { asset, bindings }))
}
