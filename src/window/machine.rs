//! Local controls for tracked assemblies and an optional free-flight earthwork tool.
//! The profile is a launch option. The scene and simulation only see normal
//! mechanics and earthwork commands, exactly as they would from a game client.
use super::*;
use crate::{
    mechanics::{Action, Operation},
    model::{Result, invalid},
};
use glam::Vec3;
use serde::Deserialize;

mod iris;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Axis {
    link: String,
    min: f32,
    max: f32,
    speed: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    iris: Option<iris::Profile>,
    #[serde(default)]
    cab: Option<[f32; 3]>,
    #[serde(default)]
    render_width: Option<u32>,
    assembly: String,
    spawn: [f32; 3],
    tracks: [String; 2],
    speed: f32,
    pivot: String,
    tip: String,
    axes: Vec<Axis>,
    #[serde(default)]
    alternate: Option<Box<Profile>>,
    #[serde(default)]
    poses: Vec<[Option<f32>; 4]>,
}

pub(super) struct Pilot {
    iris: Option<iris::Iris>,
    flying: bool,
    alternate: bool,
    profile: Profile,
    parked: Option<(Profile, [f32; 4])>,
    targets: [f32; 4],
    goal: [Option<f32>; 4],
    tracks: [f32; 2],
    view: usize,
    orbit: f32,
    pitch: f32,
    zoom: f32,
    pub dragging: bool,
}

fn act(service: &mut Service, actions: Vec<Action>) -> Result<()> {
    service.execute(
        Command::Mechanics {
            operation: Box::new(Operation::Act { actions }),
        }
        .into(),
    )?;
    Ok(())
}

impl Pilot {
    pub fn load(service: &mut Service, path: &str) -> anyhow::Result<Self> {
        let mut primary: Profile =
            serde_json::from_reader(std::fs::File::open(service.resolve(path)?)?)?;
        let iris = primary
            .iris
            .take()
            .map(|cfg| iris::Iris::new(cfg, service))
            .transpose()?;
        let parked = primary.alternate.take().map(|p| (*p, [0.; 4]));
        for profile in std::iter::once(&primary).chain(parked.iter().map(|p| &p.0)) {
            anyhow::ensure!(
                matches!(profile.axes.len(), 1 | 4)
                    && profile
                        .cab
                        .is_none_or(|p| p.iter().all(|v| v.abs() <= 100.))
                    && profile
                        .render_width
                        .is_none_or(|w| (640..=8192).contains(&w))
                    && profile.iris.is_none()
                    && profile.alternate.is_none()
                    && profile.poses.len() <= 9
                    && (0.01..=50.).contains(&profile.speed)
                    && profile.tracks[0] != profile.tracks[1],
                "Invalid track speed, tracks or pose count"
            );
            for (i, a) in profile.axes.iter().enumerate() {
                anyhow::ensure!(
                    (-10000.0..=0.).contains(&a.min)
                        && (0.0..=10000.).contains(&a.max)
                        && a.min < a.max
                        && (0.001..=10000.).contains(&a.speed)
                        && profile.axes[..i].iter().all(|b| b.link != a.link)
                        && profile
                            .poses
                            .iter()
                            .all(|p| p[i].is_none_or(|x| (a.min..=a.max).contains(&x))),
                    "Invalid motor limits, binding or pose for {}",
                    a.link
                );
            }
        }
        let mut pilot = Self {
            flying: iris.is_some(),
            iris,
            alternate: false,
            profile: primary,
            parked,
            targets: [0.; 4],
            goal: [None; 4],
            tracks: [0.; 2],
            view: 0,
            orbit: 0.,
            pitch: 0.,
            zoom: 1.,
            dragging: false,
        };
        pilot.start(service)?;
        Ok(pilot)
    }

    fn start(&mut self, service: &mut Service) -> Result<()> {
        if let Some(iris) = self.iris.as_mut() {
            iris.home();
        }
        if let Some((_, targets)) = self.parked.as_mut() {
            *targets = [0.; 4];
        }
        let profiles = std::iter::once(&self.profile).chain(self.parked.iter().map(|p| &p.0));
        service.execute(Command::Play.into())?;
        act(
            service,
            profiles
                .clone()
                .map(|p| Action::Spawn {
                    id: p.assembly.clone(),
                    assembly: p.assembly.clone(),
                    position: p.spawn,
                    rotation: [0.; 3],
                    velocity: [0.; 3],
                    instigator: None,
                })
                .collect(),
        )?;
        service.advance(1)?;
        let mut actions = Vec::new();
        for p in profiles {
            if [&p.pivot, &p.tip]
                .into_iter()
                .any(|id| service.engine.simulation.tool_pose(id).is_none())
            {
                return Err(invalid("Machine camera body not found"));
            }
            actions.extend(initial_drives(p));
            actions.extend(stop_tracks(p));
        }
        self.targets = [0.; 4];
        self.tracks = [0.; 2];
        self.cancel();
        self.view = 0;
        self.reset_camera();
        act(service, actions)?;
        service.advance(1)
    }

    pub fn cancel(&mut self) {
        if let Some(iris) = self.iris.as_mut() {
            iris.stop();
        }
        self.goal = [None; 4];
        self.dragging = false;
    }

    pub fn key(
        &mut self,
        service: &mut Service,
        code: KeyCode,
        keys: &mut BTreeSet<KeyCode>,
    ) -> Result<()> {
        use KeyCode::*;
        match code {
            KeyV if self.parked.is_some() || self.iris.is_some() => {
                if self.flying {
                    self.flying = false;
                } else {
                    act(service, stop_tracks(&self.profile).collect())?;
                    if let Some((p, t)) = self.parked.as_mut() {
                        std::mem::swap(p, &mut self.profile);
                        std::mem::swap(t, &mut self.targets);
                        self.alternate = !self.alternate;
                    }
                    self.flying = !self.alternate && self.iris.is_some();
                }
                keys.clear();
                self.cancel();
                self.tracks = [0.; 2];
                self.view = 0;
                self.reset_camera();
            }
            KeyP => {
                self.cancel();
                keys.clear();
                let cmd = if service.engine.playing {
                    Command::Pause
                } else {
                    Command::Play
                };
                service.execute(cmd.into())?;
            }
            KeyR => {
                keys.clear();
                service.execute(Command::Reset.into())?;
                self.start(service)?;
            }
            Tab if self.flying => {
                self.view = (self.view + 1) % 3;
                self.reset_camera();
            }
            _ if self.flying => {
                if let Some(iris) = self.iris.as_mut() {
                    iris.key(code);
                }
            }
            Space => {
                keys.clear();
                self.cancel();
            }
            KeyF if self.profile.cab.is_some() => {
                self.view = if self.view == 4 { 0 } else { 4 };
                self.reset_camera();
            }
            Tab => {
                self.view = (self.view + 1) % if self.profile.cab.is_some() { 5 } else { 4 };
                self.reset_camera();
            }
            _ => {
                if let Some(i) = [
                    Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
                ]
                .iter()
                .position(|&k| k == code)
                    && let Some(pose) = self.profile.poses.get(i)
                {
                    self.goal = *pose;
                }
            }
        }
        Ok(())
    }

    // Sample held keys once per physics step. On release hold the last
    // angle instead of leaving a drive running towards a distant stop.
    pub fn tick(&mut self, service: &mut Service, keys: &BTreeSet<KeyCode>) -> Result<()> {
        use KeyCode::*;
        let axis = |a, b| f32::from(keys.contains(&a) as u8) - f32::from(keys.contains(&b) as u8);
        let scale = if keys.contains(&ShiftLeft) || keys.contains(&ShiftRight) {
            0.3
        } else {
            1.
        };
        if self.flying
            && let Some(iris) = self.iris.as_mut()
        {
            return iris.tick(service, keys, self.orbit, scale);
        }
        let forward = axis(KeyW, KeyS);
        let turn = axis(KeyA, KeyD) * 0.68;
        let mut actions = Vec::new();
        for (i, rate) in [forward - turn, forward + turn].into_iter().enumerate() {
            let speed = -rate.clamp(-1., 1.) * self.profile.speed * scale;
            if self.tracks[i] != speed {
                self.tracks[i] = speed;
                actions.push(Action::Belt {
                    body: self.profile.tracks[i].clone(),
                    speed,
                });
            }
        }
        let directions = [
            axis(ArrowLeft, ArrowRight),
            axis(ArrowUp, ArrowDown),
            axis(KeyK, KeyI),
            axis(KeyL, KeyJ),
        ];
        for (i, motor) in self.profile.axes.iter().enumerate() {
            let direction = directions[if self.profile.axes.len() == 1 { 1 } else { i }];
            let step = motor.speed * scale * FIXED_DT;
            let old = self.targets[i];
            let target = if direction != 0. {
                self.goal[i] = None;
                (old + direction * step).clamp(motor.min, motor.max)
            } else if let Some(goal) = self.goal[i] {
                if (goal - old).abs() <= step {
                    self.goal[i] = None;
                    goal
                } else {
                    old + (goal - old).signum() * step
                }
            } else {
                continue;
            };
            if old != target {
                self.targets[i] = target;
                actions.push(Action::Drive {
                    link: motor.link.clone(),
                    position: Some(target),
                    velocity: None,
                });
            }
        }
        if !actions.is_empty() {
            act(service, actions)?;
        }
        Ok(())
    }

    fn reset_camera(&mut self) {
        self.orbit = 0.;
        self.pitch = 0.;
        self.zoom = 1.;
    }
    pub fn drag(&mut self, dx: f32, dy: f32) {
        self.orbit += dx * 0.006;
        self.pitch = (self.pitch + dy * 0.004).clamp(-1.3, 1.3);
    }
    pub fn zoom(&mut self, amount: f32) {
        self.zoom = (self.zoom * (-0.09 * amount).exp()).clamp(0.35, 2.2);
    }
    pub(super) fn has_flight_tool(&self) -> bool {
        self.iris.is_some()
    }
    pub fn render_size(&self, width: u32, height: u32) -> (u32, u32) {
        let w = self.profile.render_width.unwrap_or(width).min(width);
        (
            w,
            ((height as u64 * w as u64 / width.max(1) as u64) as u32).max(1),
        )
    }
    pub fn overlay(&self, service: &Service, frame: &mut RenderFrame) {
        if self.flying
            && let Some(iris) = &self.iris
        {
            iris.draw(service, frame);
        }
    }
    pub fn camera(&self, service: &Service, frame: &mut RenderFrame) {
        frame.meshes.camera_cutaway.clear();
        if self.flying
            && let Some(iris) = &self.iris
        {
            iris.camera(frame, self);
            return;
        }
        let sim = &service.engine.simulation;
        let (Some((base, rot)), Some((tip, _))) = (
            sim.tool_pose(&self.profile.pivot),
            sim.tool_pose(&self.profile.tip),
        ) else {
            return;
        };
        let forward = rot * Vec3::X;
        if self.view == 4
            && let Some(cab) = self.profile.cab
        {
            let eye = base + rot * Vec3::from(cab);
            let aim = (tip - eye).normalize_or_zero();
            let yaw = aim.z.atan2(aim.x) + self.orbit;
            let pitch = (aim.y.asin() - self.pitch).clamp(-1.48, 1.48);
            let dir = Vec3::new(
                yaw.cos() * pitch.cos(),
                pitch.sin(),
                yaw.sin() * pitch.cos(),
            );
            frame.camera.position = eye.to_array();
            frame.camera.target = (eye + dir).to_array();
            frame.camera.fov_degrees = 67.;
            return;
        }
        let (weight, angle, elevation, radius) = match self.view {
            0 if self.profile.axes.len() == 1 => (0.85, 2.34, 0.68, 12.),
            0 if self.profile.cab.is_some() => (0.49, 2.10, 0.43, 18.0),
            0 => (0.47, 1.95, 0.56, 15.5),
            1 if self.profile.axes.len() == 1 => (1., 0.96, 0.48, 7.8),
            1 => (1., 1.94, 0.73, 4.7),
            2 => (0.64, 2.85, 0.54, 14.0),
            _ => (0.30, 1.57, 1.42, 26.0),
        };
        let offset = if self.view == 1 && self.profile.axes.len() == 4 {
            0.23
        } else {
            -0.45
        };
        let center = base.lerp(tip, weight) + Vec3::Y * offset;
        let yaw = forward.z.atan2(forward.x) + angle + self.orbit;
        let tilt = (elevation + self.pitch).clamp(0.18, 1.50);
        let dir = Vec3::new(yaw.cos() * tilt.cos(), tilt.sin(), yaw.sin() * tilt.cos());
        frame.camera.target = center.to_array();
        frame.camera.position = (center + dir * radius * self.zoom).to_array();
        frame.camera.fov_degrees = 49.;
    }
    pub fn title(&self, service: &Service, status: &str, metrics: &str) -> String {
        if self.flying
            && let Some(iris) = &self.iris
        {
            return iris.title(service, status, metrics);
        }
        let [a, b, c, d] = self.targets;
        let swap = if self.parked.is_some() {
            "V trocar   "
        } else {
            ""
        };
        let controls = if self.profile.axes.len() == 1 {
            format!("↑↓ lâmina {a:.0}°   1 cortar   2 raspar   3 levantar")
        } else {
            format!("←→ giro {a:.0}°   ↑↓ lança {b:.0}°   I/K braço {c:.0}°   J/L concha {d:.0}°")
        };
        format!(
            "Ignis  ·  {}  ·  {status}  ·  {swap}WASD esteiras   {controls}   Tab câmera   P pausa   R reiniciar   |  {metrics}",
            self.profile.assembly
        )
    }
}

fn initial_drives(profile: &Profile) -> impl Iterator<Item = Action> + '_ {
    profile.axes.iter().map(|a| Action::Drive {
        link: a.link.clone(),
        position: Some(0.),
        velocity: None,
    })
}

fn stop_tracks(profile: &Profile) -> impl Iterator<Item = Action> + '_ {
    profile.tracks.iter().map(|body| Action::Belt {
        body: body.clone(),
        speed: 0.,
    })
}
