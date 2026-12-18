//! Wrist and digital synergies, evaluated before the skeleton and its tissue.
use super::*;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(super) struct HandPose {
    /// MCP/PIP/DIP synergy per finger, index through little, each 0..1.
    /// Omit to follow grip.
    finger_curl: Option<[f32; 4]>,
    /// Thumb opposition across the palm, 0..1. Omit to follow grip.
    #[schemars(range(min = 0, max = 1))]
    opposition: Option<f32>,
    /// Bring the thumb pad to the index pad, 0..1.
    #[schemars(range(min = 0, max = 1))]
    pinch: f32,
    /// Fan angle in degrees, attenuated as each finger closes.
    #[schemars(range(min=-3,max=18))]
    spread: f32,
    /// Positive toward the palm, degrees.
    #[schemars(range(min=-55,max=55))]
    wrist_flex: f32,
    /// Positive toward the thumb, degrees.
    #[schemars(range(min=-25,max=15))]
    deviation: f32,
}
impl HandPose {
    pub(super) fn validate(self, full: bool) -> Result<()> {
        if !full && self != Self::default() {
            return Err(invalid("Hand controls require full_body"));
        }
        if self
            .finger_curl
            .unwrap_or_default()
            .iter()
            .any(|v| !(0.0..=1.).contains(v))
            || !(0.0..=1.).contains(&self.opposition.unwrap_or_default())
            || !(0.0..=1.).contains(&self.pinch)
        {
            return Err(invalid("finger_curl, opposition and pinch must be in 0..1"));
        }
        for (name, v, min, max) in [
            ("spread", self.spread, -3., 18.),
            ("wrist_flex", self.wrist_flex, -55., 55.),
            ("deviation", self.deviation, -25., 15.),
        ] {
            if !(min..=max).contains(&v) {
                return Err(invalid(format!("hand.{name} outside {min}..{max} degrees")));
            }
        }
        Ok(())
    }
    fn fingers(self, g: f32) -> [f32; 4] {
        self.finger_curl.unwrap_or([g / 48.; 4])
    }
    fn oppose(self, g: f32) -> f32 {
        self.opposition.unwrap_or(g / 48.)
    }
    pub(super) fn blend(a: Pose, b: Pose, t: f32) -> Self {
        let mix = |x: f32, y: f32| x + (y - x) * t;
        let from = a.hand.fingers(a.grip);
        let to = b.hand.fingers(b.grip);
        Self {
            finger_curl: Some(std::array::from_fn(|i| mix(from[i], to[i]))),
            opposition: Some(mix(a.hand.oppose(a.grip), b.hand.oppose(b.grip))),
            pinch: mix(a.hand.pinch, b.hand.pinch),
            spread: mix(a.hand.spread, b.hand.spread),
            wrist_flex: mix(a.hand.wrist_flex, b.hand.wrist_flex),
            deviation: mix(a.hand.deviation, b.hand.deviation),
        }
    }
    pub(super) fn wrist(self, s: f32, share: f32) -> Quat {
        Quat::from_rotation_z(s * self.deviation.to_radians() * share)
            * Quat::from_rotation_x(self.wrist_flex.to_radians() * share)
    }
}

impl Body {
    pub(super) fn pose_hand(&self, wrist: Joint, s: f32, pose: Pose, out: &mut Vec<(Joint, Quat)>) {
        let side = if s > 0. { "left" } else { "right" };
        let hand = pose.hand;
        let mid = self.landmark(&format!("midcarpal_{side}"));
        out.push((mid, hand.wrist(s, 0.45)));
        let thumb = self.landmark(&format!("fore_{side}_digit_1_1"));
        let tip = |j| {
            self.digits
                .iter()
                .find(|d| d.joint == j)
                .expect("hand phalanx")
                .end
        };
        let mut index = Vec3::ZERO;
        for (i, c) in hand.fingers(pose.grip).into_iter().enumerate() {
            let met = self.landmark(&format!("fore_{side}_digit_{}_1", i + 2));
            let pinch = if i == 0 { hand.pinch } else { 0. };
            let fan = (hand.spread * [0.82, 0., -0.46, -1.][i] * (1. - c)
                - [4., 0., -2., -5.][i] * c)
                * (1. - pinch);
            // Cup the ulnar metacarpals. The terminal joint lags the PIP.
            let cup = Quat::from_rotation_y(-s * [0., 0., 0.13, 0.26][i] * c);
            out.push((met, cup));
            let mut frame = cup;
            let mut end = self.at(met) + cup * (self.at(met + 1) - self.at(met));
            let flex = [
                (63. + 4. * i as f32) * c,
                (91. + 2. * i as f32) * c * (1.18 - 0.18 * c),
                (49. + 2. * i as f32) * c * (0.68 + 0.32 * c),
            ];
            for (k, angle) in flex.into_iter().enumerate() {
                let j = met + 1 + k;
                let bend = angle + ([27., 69., 35.][k] - angle) * pinch;
                let q = Quat::from_rotation_x(bend.to_radians());
                let q = if k == 0 {
                    // Converge towards the palm as the knuckles bend.
                    let convergence = s * [0.13, 0., -0.045, -0.09][i] * c * (1. - pinch);
                    Quat::from_rotation_z(s * fan.to_radians())
                        * Quat::from_rotation_y(convergence)
                        * q
                } else {
                    q
                };
                out.push((j, q));
                frame *= q;
                end += frame * (tip(j) - self.at(j));
            }
            if i == 0 {
                index = end;
            }
        }
        // Solve a three-link arc in the plane of opposition. For a common
        // inter-link angle theta the squared reach is quadratic in cos(theta).
        let start = self.at(thumb);
        let unit = start.distance(self.at(wrist)) / vec3(13., 14., 8.).length();
        let opposition = hand.oppose(pose.grip);
        let strength = opposition + (1. - opposition) * hand.pinch;
        let cross = self.at(wrist) + vec3(-s * 2., -51., -44.) * unit;
        let pad = index + vec3(s * 2., 6.8, 2.) * unit;
        let target = cross.lerp(pad, hand.pinch / strength.max(1e-6)) - start;
        let axis = target.normalize();
        let radial = vec3(s, 0., -0.65).reject_from_normalized(axis).normalize();
        let links = [
            self.at(thumb + 1) - start,
            self.at(thumb + 2) - self.at(thumb + 1),
            tip(thumb + 2) - self.at(thumb + 2),
        ];
        let [a, b, c] = links.map(|v| v.length() / unit);
        let qa = 4. * a * c;
        let qb = 2. * b * (a + c);
        let qc = (a - c).powi(2) + b * b - target.length_squared() / unit.powi(2);
        let theta = (((qb * qb - 4. * qa * qc).max(0.).sqrt() - qb) / (2. * qa))
            .clamp(0., 1.)
            .acos();
        let first = (b * theta.sin() + c * (2. * theta).sin())
            .atan2(a + b * theta.cos() + c * (2. * theta).cos());
        let mut prev = Quat::IDENTITY;
        for (i, v) in links.into_iter().enumerate() {
            let (sin, cos) = (first - i as f32 * theta).sin_cos();
            let dir = axis * cos + radial * sin;
            let desired =
                Quat::from_axis_angle(dir, -s * 1.05) * Quat::from_rotation_arc(v.normalize(), dir);
            let abs = Quat::IDENTITY.slerp(desired, strength).normalize();
            out.push((thumb + i, prev.conjugate() * abs));
            prev = abs;
        }
    }
}
