//! A force-controlled spherical indenter with one translational degree
//! of freedom. The stops are unilateral, rigid and perfectly inelastic.
use super::*;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Press {
    /// Centre at the retracted stop. Start clear of the surface.
    pub start_m: [f64; 3],
    /// Centre at full travel. Positive drive points towards this stop.
    pub stop_m: [f64; 3],
    pub radius_m: f64,
    pub mass_kg: f64,
    /// Viscous drag along the guide, in N s/m.
    pub drag_ns_m: f64,
}

pub(super) struct Slider {
    start: V,
    axis: V,
    span: f64,
    pub radius: f64,
    mass: f64,
    drag: f64,
    travel: f64,
    speed: f64,
    previous: f64,
}

impl Press {
    pub fn slider(&self) -> Result<Slider> {
        let start = V::from(self.start_m);
        let end = V::from(self.stop_m);
        let span = start.distance(end);
        if start.length() > 10.
            || end.length() > 10.
            || !(0.0001..=0.25).contains(&span)
            || !(0.002..=0.15).contains(&self.radius_m)
            || !(0.01..=10.).contains(&self.mass_kg)
            || !(0.0..=500.).contains(&self.drag_ns_m)
        {
            return Err(invalid(
                "Press requires travel 0.1..250 mm, radius 2..150 mm, mass 0.01..10 kg and drag 0..500 N s/m",
            ));
        }
        Ok(Slider {
            start,
            axis: (end - start) / span,
            span,
            radius: self.radius_m,
            mass: self.mass_kg,
            drag: self.drag_ns_m,
            travel: 0.,
            speed: 0.,
            previous: 0.,
        })
    }
}

impl Slider {
    pub fn center(&self) -> V {
        self.start + self.axis * self.travel
    }
    pub fn predict(&mut self, h: f64, drive: f64, accel: V) -> Result<()> {
        self.previous = self.travel;
        // Dampen incoming momentum only. Applied force and contact use
        // the same inverse mass so a static load balances its reaction.
        let retained = self.mass / (self.mass + h * self.drag);
        let speed = retained * self.speed + h * (drive / self.mass + accel.dot(self.axis));
        self.travel = (self.travel + h * speed).clamp(0., self.span);
        if (self.travel - self.previous).abs() > self.radius * 0.25 {
            return Err(invalid(
                "Press exceeds a quarter radius per substep. Reduce drive or increase mass or drag",
            ));
        }
        Ok(())
    }
    /// Include the projected inverse mass in the same normal solve as the
    /// face. If a stop is hit, only the remaining gap moves the solid.
    pub fn resolve(&mut self, normal: V, depth: f64, face_w: f64) -> Result<f64> {
        let a = normal.dot(self.axis);
        let w = face_w + a * a / self.mass;
        if w < 1e-12 {
            return Err(invalid("Press blocked against fixed solid"));
        }
        let lambda = depth / w;
        let target = self.travel - a * lambda / self.mass;
        let next = target.clamp(0., self.span);
        let shift = next - self.travel;
        self.travel = next;
        if next == target {
            Ok(lambda)
        } else if face_w < 1e-12 {
            Err(invalid("Press stop conflicts with a fixed anchor"))
        } else {
            Ok((depth + a * shift) / face_w)
        }
    }
    pub fn finish(&mut self, h: f64) {
        self.speed = if self.travel == 0. || self.travel == self.span {
            0.
        } else {
            (self.travel - self.previous) / h
        };
    }
    pub fn report(&self) -> Value {
        json!({"center_m":self.center(),"travel_mm":self.travel*1000.,"speed_m_s":self.speed,
            "at_start":self.travel==0.,"at_stop":self.travel==self.span})
    }
}

/// One rigid track under the same scene edit and playback clock as the sample.
pub(super) fn asset(parent: &str, clip_id: &str, radius: f64, centers: &[V]) -> Result<Asset> {
    let (vertices, triangles) = crate::rocks::icosphere(3);
    let weights = vec![
        Weight {
            joints: [0; 4],
            weights: [1., 0., 0., 0.],
            extra: None
        };
        vertices.len()
    ];
    let rotation = Quat::IDENTITY.to_array();
    let keys = centers
        .iter()
        .enumerate()
        .map(|(tick, p)| Keyframe {
            tick: tick as u32,
            translation: p.as_vec3().to_array(),
            rotation,
        })
        .collect();
    let asset = Asset {
        id: format!("{parent}_press"),
        geometry: Arc::new(Geometry {
            positions: vertices
                .into_iter()
                .map(|v| (v * radius as f32 + centers[0].as_vec3()).to_array())
                .collect(),
            triangles,
            material_coordinates: None,
            material_edge: None,
        }),
        shading: Shading::Smooth,
        material: Default::default(),
        rig: Some(Arc::new(Rig {
            bones: vec![Bone {
                name: "guide".into(),
                parent: None,
                translation: centers[0].as_vec3().to_array(),
                rotation,
            }],
            weights,
        })),
        clips: vec![Arc::new(Clip {
            id: clip_id.into(),
            duration_ticks: centers.len() as u32 - 1,
            tracks: vec![Track { bone: 0, keys }],
        })],
    };
    asset.validate()?;
    Ok(asset)
}
