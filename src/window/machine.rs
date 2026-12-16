//! Local controls for an assembly with two tracks and four powered joints.
//! The profile is a launch option. The scene and simulation only see normal
//! mechanics commands, exactly as they would from a game client.
use super::*;
use crate::{
    mechanics::{Action, Operation},
    model::{Result, invalid},
};
use glam::Vec3;
use serde::Deserialize;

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
    assembly: String,
    spawn: [f32; 3],
    tracks: [String; 2],
    speed: f32,
    pivot: String,
    tip: String,
    axes: [Axis; 4],
    #[serde(default)]
    poses: Vec<[Option<f32>; 4]>,
}

pub(super) struct Pilot {
    profile: Profile,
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
        let profile: Profile =
            serde_json::from_reader(std::fs::File::open(service.resolve(path)?)?)?;
        anyhow::ensure!(
            profile.poses.len() <= 9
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
        let mut pilot = Self {
            profile,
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
        let p = &self.profile;
        service.execute(Command::Play.into())?;
        act(
            service,
            vec![Action::Spawn {
                id: p.assembly.clone(),
                assembly: p.assembly.clone(),
                position: p.spawn,
                rotation: [0.; 3],
                velocity: [0.; 3],
                instigator: None,
            }],
        )?;
        service.advance(1)?;
        if [&p.pivot, &p.tip]
            .into_iter()
            .any(|id| service.engine.simulation.tool_pose(id).is_none())
        {
            return Err(invalid("Machine camera body not found"));
        }
        self.targets = [0.; 4];
        self.tracks = [0.; 2];
        self.cancel();
        self.view = 0;
        self.reset_camera();
        let mut actions: Vec<_> = initial_drives(&self.profile).collect();
        for body in &self.profile.tracks {
            actions.push(Action::Belt {
                body: body.clone(),
                speed: 0.,
            });
        }
        act(service, actions)?;
        service.advance(1)
    }

    pub fn cancel(&mut self) {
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
            Space => {
                keys.clear();
                self.cancel();
            }
            Tab => {
                self.view = (self.view + 1) % 4;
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
        for (i, direction) in [
            axis(ArrowLeft, ArrowRight),
            axis(ArrowUp, ArrowDown),
            axis(KeyK, KeyI),
            axis(KeyL, KeyJ),
        ]
        .into_iter()
        .enumerate()
        {
            let motor = &self.profile.axes[i];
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
    pub fn camera(&self, service: &Service, frame: &mut RenderFrame) {
        let sim = &service.engine.simulation;
        let (Some((base, rot)), Some((tip, _))) = (
            sim.tool_pose(&self.profile.pivot),
            sim.tool_pose(&self.profile.tip),
        ) else {
            return;
        };
        let forward = rot * Vec3::X;
        let (weight, angle, elevation, radius) = match self.view {
            0 => (0.47, 1.95, 0.56, 15.5),
            1 => (1., 1.35, 0.43, 6.5),
            2 => (0.64, 2.85, 0.54, 14.0),
            _ => (0.30, 1.57, 1.42, 26.0),
        };
        let center = base.lerp(tip, weight) - Vec3::Y * 0.45;
        let yaw = forward.z.atan2(forward.x) + angle + self.orbit;
        let tilt = (elevation + self.pitch).clamp(0.18, 1.50);
        let dir = Vec3::new(yaw.cos() * tilt.cos(), tilt.sin(), yaw.sin() * tilt.cos());
        frame.camera.target = center.to_array();
        frame.camera.position = (center + dir * radius * self.zoom).to_array();
        frame.camera.fov_degrees = 49.;
    }
    pub fn title(&self, status: &str, metrics: &str) -> String {
        let [a, b, c, d] = self.targets;
        format!(
            "Ignis  ·  {status}  ·  WASD esteiras   ←→ giro {a:.0}°   ↑↓ lança {b:.0}°   I/K braço {c:.0}°   J/L concha {d:.0}°   Tab câmera   P pausa   R reiniciar   |  {metrics}"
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
