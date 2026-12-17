//! Ignis Director. Integer time, independently keyed channels and hard cuts.
//! Evaluating a shot never edits a Scene or advances its simulation clock.
use crate::model::{Camera, Light, Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Curve {
    Hold,
    #[default]
    Linear,
    Smooth,
    Cubic,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Key<T> {
    pub frame: u32,
    pub value: T,
    /// Interpolation from this key to the next.
    #[serde(default)]
    pub curve: Curve,
}

pub type Track<T> = Vec<Key<T>>;

pub fn put<T>(track: &mut Track<T>, key: Key<T>) {
    match track.binary_search_by_key(&key.frame, |k| k.frame) {
        Ok(i) => track[i] = key,
        Err(i) => track.insert(i, key),
    }
}

pub trait Channel: Copy {
    fn mix(a: Self, b: Self, c: Self, d: Self, weights: [f32; 4]) -> Self;
    fn finite(self) -> bool;
}
impl Channel for f32 {
    fn mix(a: Self, b: Self, c: Self, d: Self, [w, x, y, z]: [f32; 4]) -> Self {
        a * w + b * x + c * y + d * z
    }
    fn finite(self) -> bool {
        self.is_finite()
    }
}
impl Channel for [f32; 3] {
    fn mix(a: Self, b: Self, c: Self, d: Self, weights: [f32; 4]) -> Self {
        std::array::from_fn(|i| f32::mix(a[i], b[i], c[i], d[i], weights))
    }
    fn finite(self) -> bool {
        self.into_iter().all(f32::is_finite)
    }
}

/// Constant extrapolation. Cubic tangents use the actual time spans of the
/// surrounding keys, so unequal key spacing doesn't change speed at a join.
pub(crate) fn sample<T: Channel>(track: &[Key<T>], frame: u32) -> T {
    let next = track.partition_point(|k| k.frame <= frame);
    if next == 0 {
        return track[0].value;
    }
    let b = &track[next - 1];
    if next == track.len() || frame == b.frame || b.curve == Curve::Hold {
        return b.value;
    }
    let c = &track[next];
    let span = (c.frame - b.frame) as f32;
    let t = (frame - b.frame) as f32 / span;
    let smooth = t * t * (3. - 2. * t);
    if b.curve == Curve::Cubic {
        let a = &track[next.saturating_sub(2)];
        let d = &track[(next + 1).min(track.len() - 1)];
        let m = t * (1. - t) * (1. - t) * span / (c.frame - a.frame) as f32;
        let n = -t * t * (1. - t) * span / (d.frame - b.frame) as f32;
        T::mix(
            a.value,
            b.value,
            c.value,
            d.value,
            [-m, 1. - smooth - n, smooth + m, n],
        )
    } else {
        let u = if b.curve == Curve::Smooth { smooth } else { t };
        T::mix(b.value, b.value, c.value, c.value, [0., 1. - u, u, 0.])
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rig {
    pub id: String,
    pub position: Track<[f32; 3]>,
    pub target: Track<[f32; 3]>,
    pub fov_degrees: Track<f32>,
}

impl Rig {
    pub fn new(id: String, camera: &Camera) -> Self {
        let mut rig = Self {
            id,
            position: vec![],
            target: vec![],
            fov_degrees: vec![],
        };
        rig.record(0, camera, Curve::Smooth);
        rig
    }
    pub fn record(&mut self, frame: u32, camera: &Camera, curve: Curve) {
        put(
            &mut self.position,
            Key {
                frame,
                value: camera.position,
                curve,
            },
        );
        put(
            &mut self.target,
            Key {
                frame,
                value: camera.target,
                curve,
            },
        );
        put(
            &mut self.fov_degrees,
            Key {
                frame,
                value: camera.fov_degrees,
                curve,
            },
        );
    }
    pub(crate) fn at(&self, frame: u32) -> Camera {
        Camera {
            position: sample(&self.position, frame),
            target: sample(&self.target, frame),
            fov_degrees: sample(&self.fov_degrees, frame),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Lighting {
    pub direction: Track<[f32; 3]>,
    pub direct_color: Track<[f32; 3]>,
    pub direct_intensity: Track<f32>,
    pub ambient: Track<f32>,
}
impl Lighting {
    pub fn at(&self, frame: u32, base: &Light) -> Light {
        let mut light = base.clone();
        if !self.direction.is_empty() {
            light.direction = sample(&self.direction, frame);
        }
        if !self.direct_color.is_empty() {
            light.direct_color = sample(&self.direct_color, frame);
        }
        if !self.direct_intensity.is_empty() {
            light.direct_intensity = sample(&self.direct_intensity, frame);
        }
        if !self.ambient.is_empty() {
            light.ambient = sample(&self.ambient, frame);
        }
        light
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub frame: u32,
    pub camera: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sequence {
    pub version: u32,
    pub name: String,
    pub fps: u32,
    pub frames: u32,
    pub cameras: Vec<Rig>,
    pub cuts: Vec<Cut>,
    #[serde(default)]
    pub light: Lighting,
    /// Advance only the rendered wind field from the paused tick.
    #[serde(default)]
    pub animate_wind: bool,
}

fn check<T: Channel>(keys: &[Key<T>], frames: u32, required: bool) -> Result<()> {
    if (required && keys.is_empty())
        || keys.iter().any(|k| k.frame >= frames || !k.value.finite())
        || keys.windows(2).any(|w| w[0].frame >= w[1].frame)
    {
        return Err(invalid(
            "Each camera channel needs a key. Use finite values and unique ascending frames inside the sequence",
        ));
    }
    Ok(())
}

impl Sequence {
    pub fn new(camera: &Camera) -> Self {
        Self {
            version: 1,
            name: "Sequence 01".into(),
            fps: 24,
            frames: 120,
            cameras: vec![Rig::new("A".into(), camera)],
            cuts: vec![Cut {
                frame: 0,
                camera: "A".into(),
            }],
            light: Lighting::default(),
            animate_wind: false,
        }
    }
    pub fn validate(&self, base: &Light) -> Result<()> {
        if self.version != 1
            || self.name.trim().is_empty()
            || self.name.len() > 128
            || !(1..=120).contains(&self.fps)
            || !(1..=21600).contains(&self.frames)
            || !(1..=32).contains(&self.cameras.len())
        {
            return Err(invalid(
                "Director v1 requires a name (1–128 bytes), 1–120 fps, 1–21600 frames and 1–32 cameras",
            ));
        }
        let mut ids = BTreeSet::new();
        for c in &self.cameras {
            if c.id.trim().is_empty() || c.id.len() > 64 || !ids.insert(&c.id) {
                return Err(invalid("Camera IDs must be unique, 1–64 bytes"));
            }
            check(&c.position, self.frames, true)?;
            check(&c.target, self.frames, true)?;
            check(&c.fov_degrees, self.frames, true)?;
        }
        if self.cuts.first().map(|c| c.frame) != Some(0)
            || self
                .cuts
                .iter()
                .any(|c| c.frame >= self.frames || !ids.contains(&c.camera))
            || self.cuts.windows(2).any(|w| w[0].frame >= w[1].frame)
        {
            return Err(invalid(
                "Cuts must start at zero, reference existing cameras and increase strictly within duration",
            ));
        }
        let l = &self.light;
        check(&l.direction, self.frames, false)?;
        check(&l.direct_color, self.frames, false)?;
        check(&l.direct_intensity, self.frames, false)?;
        check(&l.ambient, self.frames, false)?;
        // Even valid endpoints can interpolate through a singular look direction,
        // or overshoot a bounded channel. Reject before replacing the document.
        for frame in 0..self.frames {
            for rig in &self.cameras {
                let camera = rig.at(frame);
                camera
                    .validate()
                    .map_err(|e| invalid(format!("Camera {} frame {frame}: {e}", rig.id)))?;
                if !(glam::Vec3::from(camera.position) - glam::Vec3::from(camera.target))
                    .length_squared()
                    .is_finite()
                {
                    return Err(invalid("Camera distance overflow"));
                }
            }
            let light = l.at(frame, base);
            light
                .validate()
                .map_err(|e| invalid(format!("Light frame {frame}: {e}")))?;
            if !glam::Vec3::from(light.direction)
                .length_squared()
                .is_finite()
            {
                return Err(invalid("Light direction overflow"));
            }
        }
        Ok(())
    }
    pub(crate) fn wind_offset(&self, frame: u32) -> f64 {
        if self.animate_wind {
            frame as f64 / self.fps as f64
        } else {
            0.
        }
    }
    pub(crate) fn active(&self, frame: u32) -> &Rig {
        let cut = &self.cuts[self.cuts.partition_point(|c| c.frame <= frame) - 1];
        self.cameras
            .iter()
            .find(|r| r.id == cut.camera)
            .expect("validated cut")
    }
    pub fn cut(&mut self, frame: u32, camera: String) {
        let cut = Cut { frame, camera };
        match self.cuts.binary_search_by_key(&frame, |c| c.frame) {
            Ok(i) => self.cuts[i] = cut,
            Err(i) => self.cuts.insert(i, cut),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Inspect,
    Open {
        open: bool,
    },
    /// Move the independent trajectory view. Null follows the current scene view.
    Stage {
        camera: Option<Camera>,
    },
    New,
    Replace {
        sequence: Box<Sequence>,
    },
    PutCamera {
        camera: Rig,
    },
    Cut {
        frame: u32,
        camera: String,
    },
    /// Project world landmarks into the active shot. Optional opaque mesh/box ray checks.
    Compose {
        frame: u32,
        width: u32,
        height: u32,
        points: Vec<[f32; 3]>,
        #[serde(default)]
        occlusion: bool,
    },
    Sample {
        frame: u32,
    },
    Play {
        playing: bool,
    },
    Seek {
        frame: u32,
        preview: bool,
    },
    Undo,
    Redo,
    Save {
        path: String,
    },
    Load {
        path: String,
    },
    Capture {
        frame: u32,
        path: String,
        width: u32,
        height: u32,
    },
    /// New directory of PNGs or H.264 .mp4. End is exclusive.
    Export {
        path: String,
        width: u32,
        height: u32,
        start: Option<u32>,
        end: Option<u32>,
    },
}

#[derive(Default)]
pub(crate) struct State {
    pub sequence: Option<Sequence>,
    pub revision: u64,
    pub frame: u32,
    pub preview: bool,
    pub stage: Option<Camera>,
    pub play: Option<std::time::Instant>,
    pub open: bool,
    pub undo: std::collections::VecDeque<Sequence>,
    pub redo: Vec<Sequence>,
    pub saved: Option<String>,
}
impl State {
    pub fn dirty(&self) -> bool {
        self.sequence.is_some() && self.saved.is_none()
    }
    pub fn cursor(&self) -> u32 {
        match (&self.sequence, self.play) {
            (Some(s), Some(start)) => {
                ((self.frame as u128 + start.elapsed().as_nanos() * s.fps as u128 / 1_000_000_000)
                    % s.frames as u128) as u32
            }
            _ => self.frame,
        }
    }
    pub fn sequence(&self) -> Result<&Sequence> {
        self.sequence
            .as_ref()
            .ok_or_else(|| invalid("Create or load a Director sequence first"))
    }
    pub fn changed(&mut self) {
        self.revision += 1;
        self.saved = None;
        self.frame = self.frame.min(self.sequence.as_ref().unwrap().frames - 1);
    }
}
