//! A moving Earthwork site. Only the terrain adapter knows about planet
//! anchors. Pipe flux, fluid inventory, exclusion and evaporation stay in Water.
use super::{N, SIDE, SPACING, Site};
use crate::earthwork::{
    self, Grid,
    water::{self, Water},
};
use glam::{Vec2, Vec3};

pub(super) struct Flow {
    pub grid: Grid,
    params: Water,
}

impl Flow {
    pub fn new(origin: Vec2, cells: &[Site], previous: Option<&Self>) -> Self {
        let site = earthwork::Site {
            origin: [origin.x, 0., origin.y],
            cell_size: SPACING,
            cells: [SIDE as u32; 2],
            id: "rain".into(),
            landscape: None,
            walls: false,
            layers: vec![],
            chunks: Default::default(),
            water: Default::default(),
        };
        let params = Water {
            metering: true,
            open_edges: true,
            damping: 0.85,
            ..Default::default()
        };
        let document = earthwork::Document {
            water: Some(params.clone()),
            ..Default::default()
        };
        let mut grid = Grid::new(&site, &document).expect("empty in-memory water site");
        grid.water.excluded.resize(N, 0.);
        for (i, c) in cells.iter().enumerate() {
            // Unknown terrain is an impermeable limit, never a drain into a hole.
            if !c.height.is_finite() {
                grid.columns[i].height = 1e5;
                continue;
            }
            grid.columns[i].height = c.height;
            let x = (i % SIDE) as i32;
            let z = (i / SIDE) as i32;
            if let Some(old) = previous {
                let shift = (grid.origin - old.grid.origin) / SPACING;
                let a = x + shift.x.round() as i32;
                let b = z + shift.z.round() as i32;
                if (0..SIDE as i32).contains(&a) && (0..SIDE as i32).contains(&b) {
                    grid.water
                        .copy_flow(i, &old.grid.water, b as usize * SIDE + a as usize);
                    continue;
                }
            }
            grid.water.depth[i] = c.film.pool_mm * 0.001;
        }
        Self { grid, params }
    }

    pub fn advance(
        &mut self,
        cells: &mut [Site],
        runoff: &[f32; N],
        elapsed: f32,
        loss_mm_h: f32,
        body: Option<(Vec3, f32)>,
    ) {
        let grid = &mut self.grid;
        // A preview prescribes the accumulated dose. Do not take a hydraulic
        // timestep hundreds of seconds long or fast-forward the game.
        let settle = elapsed.min(4.);
        let prior_loss = (elapsed - settle) * loss_mm_h / 3600.;
        self.params.evaporation_mm_h = loss_mm_h;
        grid.begin_balance();
        for (i, &mm) in runoff.iter().enumerate() {
            let depth = (mm - prior_loss).max(0.) * 0.001;
            if depth > 0. {
                grid.water.depth[i] += depth;
                grid.record_source(depth * SPACING * SPACING);
            }
        }
        if settle > 0. && grid.water.depth.iter().any(|&d| d > 0.) {
            let steps = (settle / 0.1).ceil() as usize;
            for _ in 0..steps {
                grid.water.wet.fill(true);
                water::displace(grid, body.as_slice());
                water::step(grid, &self.params, &[], settle / steps as f32);
            }
        }
        grid.finish_balance();
        for (site, d) in cells.iter_mut().zip(&grid.water.depth) {
            site.film.pool_mm = d * 1000.;
        }
    }
}
