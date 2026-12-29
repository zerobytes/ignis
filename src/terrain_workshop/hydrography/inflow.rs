//! Steady surface momentum in a receiving basin. A lake node still carries
//! zero channel discharge. No extra source is added to the rain inventory.
use super::*;

pub(super) struct Inlet {
    pub cell: usize,
    pub axis: DVec2,
    pub radius: f64,
    pub speed: f64,
    pub discharge: f64,
}

pub(super) fn spread(
    water: &mut [Water],
    basin: &[usize],
    width: usize,
    step: f64,
    decay: Option<f64>,
    inlets: &[Inlet],
) -> Result<()> {
    if inlets.is_empty() {
        return Ok(());
    }
    let n = water.len();
    let mut visited = vec![0; n];
    let mut weight = vec![0.; n];
    let mut front = Vec::new();
    let mut work = 0;
    let point = |i: usize| DVec2::new((i % width) as f64, (i / width) as f64) * step;
    for (id, inlet) in inlets.iter().enumerate() {
        let start = inlet.cell;
        let radius = inlet.radius.max(step * 0.8);
        let length = decay.unwrap_or(2. * radius);
        let reach = (6. * length).min(12. * radius);
        front.clear();
        front.push(start);
        visited[start] = id + 1;
        let mut next = 0;
        while next < front.len() {
            let i = front[next];
            next += 1;
            work += 1;
            if work > 32_000_000 {
                return Err(invalid(
                    "Lake inflow work exceeded 32M cells; reduce reach or inlet density",
                ));
            }
            let offset = point(i) - point(start);
            let along = inlet.axis.dot(offset);
            let downstream = along.max(0.);
            let spread = radius + 0.25 * downstream;
            let side = inlet.axis.perp_dot(offset);
            let lateral = (side * side + along.min(0.).powi(2)) / (spread * spread);
            if lateral >= 1. || downstream >= reach {
                continue;
            }
            // Dissipate squared speed as on a flat reach, diluted across
            // the widening section. Ease to zero before the finite cutoff.
            let edge = ((reach - downstream) / (0.3 * reach)).min(1.);
            let taper = edge * edge * (3. - 2. * edge);
            let profile = (1. - lateral).powi(2) * taper;
            let speed =
                inlet.speed * profile * ((-downstream / length).exp() * radius / spread).sqrt();
            let direction = (inlet.axis + inlet.axis.perp() * (0.25 * side / spread)).normalize();
            // Mix overlapping fans by incoming flux without summing speeds.
            let w = inlet.discharge * profile;
            weight[i] += w;
            let v = DVec2::from(water[i].velocity_m_s);
            water[i].velocity_m_s = v.lerp(direction * speed, w / weight[i]).to_array();

            // Walk wet faces only. A nearby bay behind a bar or another
            // lake at the same elevation cannot receive this jet through land.
            for (j, distance) in erosion::neighbors(i, width, n) {
                if distance > 1. || visited[j] == id + 1 || basin[j] != basin[start] {
                    continue;
                }
                // Walk outwards from the mouth. Requiring every grid step
                // to point downstream would clip one side of oblique jets.
                if water[j].depth_m > 0.
                    && water[j].discharge_m3_s == 0.
                    && (point(j) - point(i)).dot(offset) >= -1e-8
                {
                    visited[j] = id + 1;
                    front.push(j);
                }
            }
        }
    }
    Ok(())
}
