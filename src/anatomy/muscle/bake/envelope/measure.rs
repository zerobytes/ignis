//! Bind-space outlines for agent authoring. Follow the connected contour
//! through shared mesh edges so a separate arm cannot widen the trunk.
use super::*;

pub(in crate::anatomy::muscle::bake) fn outlines(mesh: &Geometry, recipe: &Recipe) -> Value {
    let mut out = json!({});
    for (name, level) in [
        ("lower_chest", 0.706),
        ("waist", super::contour::waist_level(recipe.hip_ratio)),
        ("hips", recipe.hip_ratio),
    ] {
        let height = recipe.scale_m * level;
        out[name] = outline(mesh, height).unwrap_or(Value::Null);
    }
    out
}

fn outline(mesh: &Geometry, height: f32) -> Option<Value> {
    type Edge = (u32, u32);
    let mut adjacent = BTreeMap::<Edge, Vec<Edge>>::new();
    let point = |id: u32| Vec3::from(mesh.positions[id as usize]);
    let cut = |(i, j): Edge| {
        let a = point(i);
        let b = point(j);
        a.lerp(b, (height - a.y) / (b.y - a.y))
    };
    for &[a, b, c] in &mesh.triangles {
        let mut first = None;
        for (i, j) in [(a, b), (b, c), (c, a)] {
            // Exact vertices belong to the upper half-space.
            if (point(i).y < height) == (point(j).y < height) {
                continue;
            }
            let edge = (i.min(j), i.max(j));
            if let Some(other) = first {
                adjacent.entry(other).or_default().push(edge);
                adjacent.entry(edge).or_default().push(other);
                break;
            }
            first = Some(edge);
        }
    }
    // Use the anterior crossing of the sagittal plane. Other loops can
    // belong to free limbs or a small concavity in the same surface.
    let mut start = None;
    let mut front = f32::INFINITY;
    for (&edge, next) in &adjacent {
        let a = cut(edge);
        for &other in next {
            let b = cut(other);
            if (a.x < 0.) != (b.x < 0.) {
                let z = a.lerp(b, a.x / (a.x - b.x)).z;
                if z < front {
                    start = Some(edge);
                    front = z;
                }
            }
        }
    }
    let start = start?;
    let mut current = start;
    let mut prior = None;
    let mut lo = cut(start);
    let mut hi = lo;
    let mut perimeter = 0.;
    for _ in 0..adjacent.len() {
        let &[a, b] = adjacent.get(&current)?.as_slice() else {
            return None;
        };
        let next = if Some(a) == prior { b } else { a };
        let p = cut(next);
        perimeter += p.distance(cut(current));
        lo = lo.min(p);
        hi = hi.max(p);
        if next == start {
            return Some(json!({"height_m":height,"width_m":hi.x-lo.x,
                "depth_m":hi.z-lo.z,"perimeter_m":perimeter}));
        }
        prior = Some(current);
        current = next;
    }
    None
}
