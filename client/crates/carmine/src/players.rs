//! Seated VRM players. The deck stays a separate skinned mesh.

use anyhow::{Context, Result};
use glam::{Mat4, Quat, Vec3};
use motor_assets::{parse_fbx_clip, parse_vrm, ClipOptions};
use motor_core::{Avatar, HumanBone, HumanoidClip, HumanoidPose, Rig, Transform};

/// Sample of the VRMedia cast. Each table draws nine of these at random.
pub(crate) const POOL: [&str; 12] = [
    "cast/avatar1.vrm",
    "cast/avatar6.vrm",
    "cast/avatar8.vrm",
    "cast/avatar9.vrm",
    "cast/avatar11.vrm",
    "cast/avatar13.vrm",
    "cast/avatar16.vrm",
    "cast/avatar19.vrm",
    "cast/avatar21.vrm",
    "cast/avatar23.vrm",
    "cast/avatar25.vrm",
    "cast/avatar34.vrm",
];

pub(crate) struct Seated {
    avatar: Avatar,
    rig: Rig,
    root: Mat4,
    locals: Vec<Transform>,
    world: Vec<Mat4>,
    palette: Vec<Mat4>,
}

impl Seated {
    fn new(avatar: Avatar, seat: Mat4) -> Result<Self> {
        let rig = Rig::new(&avatar.skeleton, &avatar.humanoid, avatar.faces_negative_z)
            .context("el VRM no tiene caderas")?;
        let root = seat * rig.facing_fix();
        Ok(Self {
            avatar,
            rig,
            root,
            locals: Vec::new(),
            world: Vec::new(),
            palette: Vec::new(),
        })
    }

    pub(crate) fn palette(
        &mut self,
        time: f32,
        sit: Option<&HumanoidClip>,
        act: Act,
        gain: f32,
    ) -> &[Mat4] {
        let mut pose = match sit {
            Some(clip) => {
                let mut pose = HumanoidPose::rest();
                clip.sample(time, &mut pose);
                pose
            }
            None => seated_pose(time, 0.0),
        };
        apply_act(&mut pose, act, gain);
        self.rig
            .apply(&self.avatar.skeleton, &pose, &mut self.locals);
        self.avatar
            .skeleton
            .world_matrices(&self.locals, self.root, &mut self.world);
        self.avatar.palette(&self.world, &mut self.palette);
        &self.palette
    }

    pub(crate) fn head(&self) -> Vec3 {
        let Some(node) = self.avatar.humanoid[HumanBone::Head.index()] else {
            return self.root.transform_point3(Vec3::new(0.0, 1.2, 0.0));
        };
        self.world
            .get(node)
            .map(|matrix| matrix.transform_point3(Vec3::ZERO))
            .unwrap_or(Vec3::new(0.0, 1.2, 0.0))
    }
}

pub(crate) struct Cast {
    pub seats: Vec<Seated>,
    pub files: Vec<&'static str>,
    pub(crate) sit: Option<HumanoidClip>,
}

impl Cast {
    pub(crate) fn avatar(&self, seat: usize) -> &Avatar {
        &self.seats[seat].avatar
    }

    pub(crate) fn from_files(files: Vec<&'static str>, bodies: &[Vec<u8>]) -> Result<Self> {
        anyhow::ensure!(files.len() == crate::rules::MAX_SEATS && bodies.len() == files.len());
        let mut seats = Vec::with_capacity(files.len());
        for (seat, (file, bytes)) in files.iter().zip(bodies).enumerate() {
            let avatar = parse_vrm(bytes, file).with_context(|| format!("no pude leer {file}"))?;
            let (x, z, yaw) = seat_spot(seat);
            let model = seat_matrix(&avatar, x, z, yaw);
            seats.push(Seated::new(avatar, model)?);
        }
        let sit = match parse_fbx_clip(
            include_bytes!("../../../web/avatars/sit.fbx"),
            "sit",
            &ClipOptions {
                looping: true,
                in_place: true,
                hold_height: false,
                range: None,
            },
        ) {
            Ok(clip) => Some(clip),
            Err(error) => {
                log::warn!("pose sentada: {error:#}");
                None
            }
        };
        Ok(Self { seats, files, sit })
    }
}

/// Distance from the table center to each player's hips.
#[allow(dead_code)]
pub(crate) const SEAT_Z: f32 = 3.18;

/// Chair and avatar share this seat. Yaw faces the felt.
pub(crate) fn seat_spot(seat: usize) -> (f32, f32, f32) {
    let angle = seat as f32 * std::f32::consts::TAU / crate::rules::MAX_SEATS as f32;
    (angle.sin() * 3.22, angle.cos() * 2.08, angle + std::f32::consts::PI)
}

/// A short VRM blink. `delay` keeps the two players from closing their eyes together.
pub(crate) fn blink_weight(time: f32, delay: f32) -> f32 {
    let period = 3.6;
    let t = (time + delay).rem_euclid(period);
    let start = 2.85;
    if t < start {
        return 0.0;
    }
    let u = t - start;
    if u < 0.07 {
        u / 0.07
    } else if u < 0.15 {
        1.0 - (u - 0.07) / 0.08
    } else {
        0.0
    }
}

/// What a seated player is doing with their body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gesture {
    Idle,
    Deal,
    Think,
    Check,
    Call,
    Raise,
    AllIn,
    Fold,
    Win,
}

/// One gesture in progress. `variant` stays fixed until the next action.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Act {
    pub kind: Gesture,
    pub age: f32,
    pub variant: u8,
}

impl Act {
    pub(crate) fn idle() -> Self {
        Self {
            kind: Gesture::Idle,
            age: 0.0,
            variant: 0,
        }
    }
}

/// Seconds the gesture stays in motion. Think loops for as long as the seat acts.
pub(crate) fn gesture_span(kind: Gesture) -> f32 {
    match kind {
        Gesture::Idle | Gesture::Think => f32::INFINITY,
        Gesture::Deal | Gesture::Check => 1.05,
        Gesture::Call => 1.15,
        Gesture::Raise => 1.25,
        Gesture::Fold => 1.2,
        Gesture::AllIn => 1.45,
        Gesture::Win => 1.7,
    }
}

/// Smooth rise, hold, and a quicker settle. Zero outside the gesture.
pub(crate) fn gesture_weight(kind: Gesture, age: f32) -> f32 {
    let span = gesture_span(kind);
    if !span.is_finite() || age < 0.0 || age >= span {
        return 0.0;
    }
    let rise = 0.2;
    let fall = 0.26;
    if age < rise {
        smooth(age / rise)
    } else if age > span - fall {
        smooth((span - age) / fall)
    } else {
        1.0
    }
}

/// Fold and all-in leave a quieter rest so the seat still reads after the motion.
pub(crate) fn hold_weight(kind: Gesture, age: f32) -> f32 {
    if age < gesture_span(kind) {
        return 0.0;
    }
    match kind {
        Gesture::Fold => 0.62,
        Gesture::AllIn => 0.4,
        _ => 0.0,
    }
}

/// Seat, avatar, and action count pick a variant. The previous one is skipped.
pub(crate) fn pick_variant(seat: usize, salt: u8, kind: Gesture, serial: u32, last: u8) -> u8 {
    let mix = seat as u32 * 31 + u32::from(salt) * 7 + kind as u32 * 13 + serial.wrapping_mul(17);
    let mut variant = (mix % 4) as u8;
    if variant == last % 4 {
        variant = (variant + 1 + (seat as u8 % 3)) % 4;
    }
    variant
}

pub(crate) fn file_salt(file: &str) -> u8 {
    file.bytes().fold(0u8, |sum, byte| sum.wrapping_add(byte))
}

fn smooth(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

fn add(pose: &mut HumanoidPose, bone: HumanBone, rotation: Quat, weight: f32) {
    if weight.abs() < 0.001 {
        return;
    }
    let index = bone.index();
    pose.rotations[index] *= Quat::IDENTITY.slerp(rotation, weight.clamp(0.0, 1.0));
}

fn apply_act(pose: &mut HumanoidPose, act: Act, gain: f32) {
    let gain = gain.clamp(0.0, 1.0);
    if gain <= 0.0 || act.kind == Gesture::Idle {
        return;
    }
    if act.kind == Gesture::Think {
        apply_variant(pose, act.kind, act.variant, think_pulse(act), gain);
        return;
    }
    let moving = gesture_weight(act.kind, act.age) * gain;
    if moving > 0.0 {
        apply_variant(pose, act.kind, act.variant, 1.0, moving);
        return;
    }
    let held = hold_weight(act.kind, act.age) * gain;
    if held > 0.0 {
        apply_hold(pose, act.kind, act.variant, held);
    }
}

fn think_pulse(act: Act) -> f32 {
    0.55 + 0.45 * (act.age * (1.7 + act.variant as f32 * 0.35)).sin()
}

fn apply_hold(pose: &mut HumanoidPose, kind: Gesture, variant: u8, weight: f32) {
    let side = if variant % 2 == 0 { 1.0 } else { -1.0 };
    match kind {
        Gesture::Fold => {
            add(pose, HumanBone::Spine, Quat::from_rotation_x(-0.14), weight);
            add(pose, HumanBone::Head, Quat::from_rotation_y(0.42 * side), weight);
            add(pose, HumanBone::Head, Quat::from_rotation_x(0.18), weight);
            add(
                pose,
                HumanBone::LeftUpperArm,
                Quat::from_rotation_z(-0.18),
                weight,
            );
            add(
                pose,
                HumanBone::RightUpperArm,
                Quat::from_rotation_z(0.18),
                weight,
            );
        }
        Gesture::AllIn => {
            add(pose, HumanBone::Spine, Quat::from_rotation_x(0.08), weight);
            add(
                pose,
                HumanBone::LeftUpperArm,
                Quat::from_rotation_z(-0.28),
                weight,
            );
            add(
                pose,
                HumanBone::RightUpperArm,
                Quat::from_rotation_z(0.28),
                weight,
            );
        }
        _ => {}
    }
}

fn apply_variant(pose: &mut HumanoidPose, kind: Gesture, variant: u8, pulse: f32, weight: f32) {
    let w = weight * pulse;
    let v = variant % 4;
    // Lower-arm X only twists the forearm. Y and Z are the bends that move the hand.
    match kind {
        Gesture::Idle => {}
        Gesture::Deal => match v {
            0 => {
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.34), w);
                add(pose, HumanBone::Neck, Quat::from_rotation_x(0.12), w);
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_z(-0.28),
                    w,
                );
            }
            1 => {
                add(pose, HumanBone::Head, Quat::from_rotation_y(0.4), w);
                add(pose, HumanBone::Spine, Quat::from_rotation_y(0.1), w);
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_y(0.28),
                    w,
                );
            }
            2 => {
                add(pose, HumanBone::Head, Quat::from_rotation_y(-0.38), w);
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_y(-0.42),
                    w,
                );
            }
            _ => {
                add(pose, HumanBone::Chest, Quat::from_rotation_x(0.14), w);
                add(
                    pose,
                    HumanBone::LeftLowerArm,
                    Quat::from_rotation_y(0.4),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_y(-0.4),
                    w,
                );
            }
        },
        Gesture::Think => match v {
            0 => {
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.16), weight);
                add(
                    pose,
                    HumanBone::Spine,
                    Quat::from_rotation_x(0.05 + 0.06 * pulse),
                    weight,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_z(-0.22 * pulse),
                    weight,
                );
            }
            1 => {
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(0.7),
                    weight,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_z(-0.85 * (0.7 + 0.3 * pulse)),
                    weight,
                );
                add(pose, HumanBone::Head, Quat::from_rotation_y(-0.16), weight);
            }
            2 => {
                add(
                    pose,
                    HumanBone::Spine,
                    Quat::from_rotation_z(0.12 * pulse),
                    weight,
                );
                add(
                    pose,
                    HumanBone::Head,
                    Quat::from_rotation_y(0.22 * pulse),
                    weight,
                );
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_y(0.18 * pulse),
                    weight,
                );
            }
            _ => {
                add(
                    pose,
                    HumanBone::LeftLowerArm,
                    Quat::from_rotation_y(0.28 + 0.22 * pulse),
                    weight,
                );
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_z(-0.2),
                    weight,
                );
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.12), weight);
            }
        },
        Gesture::Check => match v {
            0 => {
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.38), w);
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_z(-0.55),
                    w,
                );
            }
            1 => {
                add(
                    pose,
                    HumanBone::LeftLowerArm,
                    Quat::from_rotation_z(0.55),
                    w,
                );
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.16), w);
            }
            2 => {
                add(
                    pose,
                    HumanBone::LeftShoulder,
                    Quat::from_rotation_z(-0.34),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightShoulder,
                    Quat::from_rotation_z(0.34),
                    w,
                );
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_z(-0.22),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(0.22),
                    w,
                );
            }
            _ => {
                add(pose, HumanBone::Head, Quat::from_rotation_y(0.36), w);
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_y(-0.32),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_y(-0.35),
                    w,
                );
            }
        },
        Gesture::Call => match v {
            0 => {
                add(pose, HumanBone::Spine, Quat::from_rotation_x(0.12), w);
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_y(-0.55),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_y(-0.28),
                    w,
                );
            }
            1 => {
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_y(0.58),
                    w,
                );
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.14), w);
            }
            2 => {
                add(
                    pose,
                    HumanBone::LeftLowerArm,
                    Quat::from_rotation_y(0.62),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_y(-0.62),
                    w,
                );
                add(pose, HumanBone::Chest, Quat::from_rotation_x(0.08), w);
            }
            _ => {
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.18), w);
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(0.48),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_z(-0.32),
                    w,
                );
            }
        },
        Gesture::Raise => match v {
            0 => {
                add(pose, HumanBone::Spine, Quat::from_rotation_x(0.08), w);
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(1.15),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_z(-0.35),
                    w,
                );
            }
            1 => {
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_z(-1.15),
                    w,
                );
                add(pose, HumanBone::Head, Quat::from_rotation_x(-0.12), w);
            }
            2 => {
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_y(0.85),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_y(-0.85),
                    w,
                );
                add(pose, HumanBone::Chest, Quat::from_rotation_x(0.12), w);
            }
            _ => {
                add(pose, HumanBone::Spine, Quat::from_rotation_y(0.22), w);
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_y(-0.95),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_z(-0.4),
                    w,
                );
                add(pose, HumanBone::Head, Quat::from_rotation_y(-0.24), w);
            }
        },
        Gesture::AllIn => match v {
            0 => {
                add(pose, HumanBone::Chest, Quat::from_rotation_x(-0.1), w);
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_z(-1.15),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(1.15),
                    w,
                );
            }
            1 => {
                add(pose, HumanBone::Spine, Quat::from_rotation_x(-0.18), w);
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_z(-1.2),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(1.2),
                    w,
                );
                add(pose, HumanBone::Head, Quat::from_rotation_x(-0.16), w);
            }
            2 => {
                add(pose, HumanBone::Spine, Quat::from_rotation_x(0.16), w);
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_y(0.7),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_y(-0.7),
                    w,
                );
                add(
                    pose,
                    HumanBone::LeftLowerArm,
                    Quat::from_rotation_y(0.35),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_y(-0.35),
                    w,
                );
            }
            _ => {
                add(pose, HumanBone::Hips, Quat::from_rotation_x(-0.08), w);
                add(pose, HumanBone::Head, Quat::from_rotation_x(-0.2), w);
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(1.2),
                    w,
                );
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_y(0.4),
                    w,
                );
            }
        },
        Gesture::Fold => match v {
            0 => {
                add(pose, HumanBone::Spine, Quat::from_rotation_y(-0.28), w);
                add(pose, HumanBone::Head, Quat::from_rotation_y(-0.55), w);
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.14), w);
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_y(0.45),
                    w,
                );
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_z(-0.35),
                    w,
                );
            }
            1 => {
                add(pose, HumanBone::Spine, Quat::from_rotation_x(-0.22), w);
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.28), w);
                add(
                    pose,
                    HumanBone::LeftLowerArm,
                    Quat::from_rotation_z(0.35),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_z(-0.35),
                    w,
                );
            }
            2 => {
                add(pose, HumanBone::Spine, Quat::from_rotation_y(0.26), w);
                add(pose, HumanBone::Head, Quat::from_rotation_y(0.55), w);
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_z(-0.7),
                    w,
                );
                add(
                    pose,
                    HumanBone::LeftLowerArm,
                    Quat::from_rotation_y(0.45),
                    w,
                );
            }
            _ => {
                add(pose, HumanBone::Chest, Quat::from_rotation_x(-0.16), w);
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_y(-0.35),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_y(0.35),
                    w,
                );
                add(pose, HumanBone::Head, Quat::from_rotation_y(-0.22), w);
            }
        },
        Gesture::Win => match v {
            0 => {
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_z(-1.25),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(1.25),
                    w,
                );
                add(pose, HumanBone::Head, Quat::from_rotation_x(-0.12), w);
            }
            1 => {
                add(pose, HumanBone::Spine, Quat::from_rotation_x(-0.2), w);
                add(pose, HumanBone::Head, Quat::from_rotation_x(-0.32), w);
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_z(-0.4),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(0.4),
                    w,
                );
            }
            2 => {
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_y(0.55),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_y(-0.55),
                    w,
                );
                add(
                    pose,
                    HumanBone::LeftLowerArm,
                    Quat::from_rotation_y(0.4),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightLowerArm,
                    Quat::from_rotation_y(-0.4),
                    w,
                );
            }
            _ => {
                add(pose, HumanBone::Head, Quat::from_rotation_x(0.22), w);
                add(
                    pose,
                    HumanBone::LeftUpperArm,
                    Quat::from_rotation_y(0.48),
                    w,
                );
                add(
                    pose,
                    HumanBone::RightUpperArm,
                    Quat::from_rotation_z(0.7),
                    w,
                );
            }
        },
    }
}

/// Mouth opens and closes while a line is on screen, then rests shut.
pub(crate) fn mouth_weight(age: f32, hold: f32) -> f32 {
    if hold <= 0.0 || age < 0.0 || age >= hold {
        return 0.0;
    }
    let flap = (age * 13.5).sin().abs();
    let open = 0.28 + flap * 0.72;
    let fade = ((hold - age) / 0.16).clamp(0.0, 1.0);
    open * fade
}

fn adult_scale(avatar: &Avatar) -> f32 {
    let height = (avatar.bounds_max.y - avatar.bounds_min.y).max(0.2);
    // The sit clip drops the head to about a meter at life size. Nine seats
    // need a shorter figure so the heads stay inside the rail and the frame.
    (1.76 / height).clamp(0.64, 1.28)
}

fn seat_matrix(avatar: &Avatar, x: f32, z: f32, yaw: f32) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        Vec3::splat(adult_scale(avatar)),
        Quat::from_rotation_y(yaw),
        Vec3::new(x, -avatar.bounds_min.y * adult_scale(avatar), z),
    )
}

/// Identity is the T-pose. Legs fold onto the chair and the hands rest toward the rail.
pub(crate) fn seated_pose(time: f32, lean: f32) -> HumanoidPose {
    let mut pose = HumanoidPose::rest();
    let breath = (time * 1.6).sin() * 0.03;
    pose.hips = Vec3::new(0.0, 0.56, 0.02);
    let set = |pose: &mut HumanoidPose, bone: HumanBone, rotation: Quat| {
        pose.rotations[bone.index()] = rotation;
    };
    set(
        &mut pose,
        HumanBone::Hips,
        Quat::from_rotation_x(-0.08 + lean * 0.04),
    );
    set(
        &mut pose,
        HumanBone::Spine,
        Quat::from_rotation_x(0.16 + lean + breath),
    );
    set(&mut pose, HumanBone::Chest, Quat::from_rotation_x(0.08));
    set(
        &mut pose,
        HumanBone::Head,
        Quat::from_rotation_x(-0.12 - lean * 0.4),
    );
    set(
        &mut pose,
        HumanBone::LeftUpperLeg,
        Quat::from_rotation_x(-1.42),
    );
    set(
        &mut pose,
        HumanBone::RightUpperLeg,
        Quat::from_rotation_x(-1.42),
    );
    set(
        &mut pose,
        HumanBone::LeftLowerLeg,
        Quat::from_rotation_x(1.48),
    );
    set(
        &mut pose,
        HumanBone::RightLowerLeg,
        Quat::from_rotation_x(1.48),
    );
    set(&mut pose, HumanBone::LeftFoot, Quat::from_rotation_x(-0.12));
    set(&mut pose, HumanBone::RightFoot, Quat::from_rotation_x(-0.12));
    set(
        &mut pose,
        HumanBone::LeftUpperArm,
        Quat::from_rotation_z(-1.28) * Quat::from_rotation_x(-0.95),
    );
    set(
        &mut pose,
        HumanBone::RightUpperArm,
        Quat::from_rotation_z(1.28) * Quat::from_rotation_x(-0.95),
    );
    set(
        &mut pose,
        HumanBone::LeftLowerArm,
        Quat::from_rotation_y(0.35) * Quat::from_rotation_x(-0.85),
    );
    set(
        &mut pose,
        HumanBone::RightLowerArm,
        Quat::from_rotation_y(-0.35) * Quat::from_rotation_x(-0.85),
    );
    pose
}

pub(crate) async fn load_cast() -> Result<Cast> {
    let files = pick_files(fresh_pick());
    let mut bodies = Vec::with_capacity(files.len());
    for (i, file) in files.iter().enumerate() {
        let _ = i;
        #[cfg(target_arch = "wasm32")]
        crate::report_web_progress(
            0.45 + 0.4 * (i as f32 / files.len() as f32),
            "Sentando a los jugadores…",
        );
        bodies.push(read_avatar(file).await?);
    }
    let cast = Cast::from_files(files, &bodies)?;
    log::info!("avatares {}", cast.files.join(", "));
    Ok(cast)
}

fn fresh_pick() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
    }
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
}

fn pick_files(seed: u64) -> Vec<&'static str> {
    let mut order: Vec<usize> = (0..POOL.len()).collect();
    let mut state = seed.max(1);
    for i in (1..order.len()).rev() {
        state = crate::rules::splitmix(state);
        let j = (state as usize) % (i + 1);
        order.swap(i, j);
    }
    order.into_iter().take(crate::rules::MAX_SEATS).map(|i| POOL[i]).collect()
}

async fn read_avatar(name: &str) -> Result<Vec<u8>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = native_path(name);
        std::fs::read(&path).with_context(|| format!("no encuentro {}", path.display()))
    }
    #[cfg(target_arch = "wasm32")]
    {
        fetch_avatar(name).await
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn native_path(name: &str) -> std::path::PathBuf {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let candidates = [
        manifest.join("../../web/avatars").join(name),
        std::path::PathBuf::from("client/web/avatars").join(name),
        std::path::PathBuf::from("avatars").join(name),
    ];
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| manifest.join("../../web/avatars").join(name))
}

#[cfg(target_arch = "wasm32")]
async fn fetch_avatar(name: &str) -> Result<Vec<u8>> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window().context("sin ventana")?;
    let url = format!("./avatars/{name}");
    let response = JsFuture::from(window.fetch_with_str(&url))
        .await
        .map_err(|error| anyhow::anyhow!("no bajó {name}: {error:?}"))?;
    let response: web_sys::Response = response
        .dyn_into()
        .map_err(|_| anyhow::anyhow!("respuesta inválida de {name}"))?;
    anyhow::ensure!(response.ok(), "no encontré {url}");
    let buffer = JsFuture::from(
        response
            .array_buffer()
            .map_err(|_| anyhow::anyhow!("no pude leer {name}"))?,
    )
    .await
    .map_err(|error| anyhow::anyhow!("no pude leer {name}: {error:?}"))?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_avatars_have_an_open_mouth() {
        for name in POOL {
            let bytes = std::fs::read(native_path(name)).expect(name);
            let avatar = parse_vrm(&bytes, name).expect(name);
            assert_eq!(avatar.mouth.len(), avatar.vertices.len(), "{name}");
            let moved = avatar
                .mouth
                .iter()
                .filter(|delta| delta[0].abs() + delta[1].abs() + delta[2].abs() > 1.0e-4)
                .count();
            assert!(moved > 20, "{name} mouth moved {moved}");
        }
    }

    #[test]
    fn seated_pose_drops_the_hips_and_folds_the_legs() {
        let bytes = std::fs::read(native_path(POOL[0])).expect("hero vrm");
        let avatar = parse_vrm(&bytes, "hero").expect("parse");
        let rig = Rig::new(&avatar.skeleton, &avatar.humanoid, avatar.faces_negative_z).unwrap();
        let hips = avatar.humanoid[HumanBone::Hips.index()].unwrap();
        let knee = avatar.humanoid[HumanBone::LeftLowerLeg.index()].unwrap();

        let height = |pose: &HumanoidPose, node: usize| {
            let mut locals = Vec::new();
            let mut world = Vec::new();
            rig.apply(&avatar.skeleton, pose, &mut locals);
            avatar
                .skeleton
                .world_matrices(&locals, rig.facing_fix(), &mut world);
            world[node].w_axis.truncate()
        };

        let stand = HumanoidPose::rest();
        let clip = parse_fbx_clip(
            include_bytes!("../../../web/avatars/sit.fbx"),
            "sit",
            &ClipOptions {
                looping: true,
                in_place: true,
                hold_height: false,
                range: None,
            },
        )
        .expect("sit clip");
        let mut sit = HumanoidPose::rest();
        clip.sample(0.0, &mut sit);
        let stand_hips = height(&stand, hips);
        let sit_hips = height(&sit, hips);
        let sit_knee = height(&sit, knee);
        assert!(
            sit_hips.y < stand_hips.y - 0.08,
            "hips stand {} sit {}",
            stand_hips.y,
            sit_hips.y
        );
        assert!(
            (sit_knee.z - sit_hips.z).abs() > 0.08,
            "the knee should leave the hip line, hips {:?} knee {:?}",
            sit_hips,
            sit_knee
        );
        assert!(avatar.bounds_max.y - avatar.bounds_min.y > 0.8);
    }

    #[test]
    fn measure_seats() {
        for file in [POOL[0], POOL[1]] {
            let bytes = std::fs::read(native_path(file)).unwrap();
            let avatar = parse_vrm(&bytes, file).unwrap();
            let scale = adult_scale(&avatar);
            let rig = Rig::new(&avatar.skeleton, &avatar.humanoid, avatar.faces_negative_z).unwrap();
            let clip = parse_fbx_clip(
                include_bytes!("../../../web/avatars/sit.fbx"),
                "sit",
                &ClipOptions {
                    looping: true,
                    in_place: true,
                    hold_height: false,
                    range: None,
                },
            )
            .unwrap();
            let mut pose = HumanoidPose::rest();
            clip.sample(0.0, &mut pose);
            let mut locals = Vec::new();
            let mut world = Vec::new();
            let root = seat_matrix(&avatar, 0.0, SEAT_Z, std::f32::consts::PI) * rig.facing_fix();
            rig.apply(&avatar.skeleton, &pose, &mut locals);
            avatar.skeleton.world_matrices(&locals, root, &mut world);
            let bone = |b: HumanBone| {
                let node = avatar.humanoid[b.index()].unwrap();
                world[node].w_axis.truncate()
            };
            eprintln!(
                "{file} bounds {:?}..{:?} scale {scale:.3} hips {:?} knee {:?} head {:?} hips_pose {:?}",
                avatar.bounds_min,
                avatar.bounds_max,
                bone(HumanBone::Hips),
                bone(HumanBone::LeftLowerLeg),
                bone(HumanBone::Head),
                pose.hips
            );
        }
    }

    #[test]
    fn vrm_blink_moves_the_eyelids() {
        for file in [POOL[0], POOL[1]] {
            let bytes = std::fs::read(native_path(file)).unwrap();
            let avatar = parse_vrm(&bytes, file).unwrap();
            assert_eq!(avatar.blink.len(), avatar.vertices.len(), "{file}");
            let moved = avatar
                .blink
                .iter()
                .filter(|delta| delta[0].abs() + delta[1].abs() + delta[2].abs() > 0.0005)
                .count();
            assert!(moved > 20, "{file} blink moved {moved} vertices");
        }
        assert_eq!(blink_weight(0.0, 0.0), 0.0);
        assert!(blink_weight(2.92, 0.0) > 0.9);
        assert_eq!(blink_weight(3.2, 0.0), 0.0);
    }

    #[test]
    fn a_gesture_rises_holds_and_settles() {
        assert_eq!(gesture_weight(Gesture::Raise, -0.1), 0.0);
        assert!(gesture_weight(Gesture::Raise, 0.08) > 0.2);
        assert_eq!(gesture_weight(Gesture::Raise, 0.5), 1.0);
        assert!(gesture_weight(Gesture::Raise, 1.15) < 0.6);
        assert_eq!(gesture_weight(Gesture::Raise, gesture_span(Gesture::Raise)), 0.0);
        assert_eq!(gesture_weight(Gesture::Think, 4.0), 0.0);
        assert!(hold_weight(Gesture::Fold, 2.0) > 0.4);
        assert_eq!(hold_weight(Gesture::Check, 2.0), 0.0);
    }

    #[test]
    fn variants_differ_across_seats_and_do_not_repeat() {
        let mut seen = [false; 4];
        let mut last = 9;
        for seat in 0..crate::rules::MAX_SEATS {
            let variant = pick_variant(seat, file_salt(POOL[seat]), Gesture::Fold, 3, last);
            seen[variant as usize] = true;
            assert_ne!(variant, last % 4);
            last = variant;
        }
        let used = seen.iter().filter(|on| **on).count();
        assert!(used >= 3, "nine folds used {used} variants");
        for last in 0..4 {
            assert_ne!(pick_variant(4, 20, Gesture::Call, 8, last), last);
        }
    }

    #[test]
    fn two_variants_move_the_sit_pose_apart() {
        let clip = parse_fbx_clip(
            include_bytes!("../../../web/avatars/sit.fbx"),
            "sit",
            &ClipOptions {
                looping: true,
                in_place: true,
                hold_height: false,
                range: None,
            },
        )
        .unwrap();
        let mut base = HumanoidPose::rest();
        clip.sample(0.0, &mut base);
        let mut left = base.clone();
        let mut right = base.clone();
        apply_act(
            &mut left,
            Act {
                kind: Gesture::Raise,
                age: 0.5,
                variant: 0,
            },
            1.0,
        );
        apply_act(
            &mut right,
            Act {
                kind: Gesture::Raise,
                age: 0.5,
                variant: 1,
            },
            1.0,
        );
        let arm = HumanBone::RightUpperArm.index();
        let other = HumanBone::LeftUpperArm.index();
        assert_ne!(left.rotations[arm], base.rotations[arm]);
        assert_ne!(right.rotations[other], base.rotations[other]);
        assert_ne!(left.rotations[arm], right.rotations[arm]);
        let mut quiet = base.clone();
        apply_act(
            &mut quiet,
            Act {
                kind: Gesture::Raise,
                age: 0.5,
                variant: 0,
            },
            0.3,
        );
        let full = left.rotations[arm].angle_between(base.rotations[arm]);
        let soft = quiet.rotations[arm].angle_between(base.rotations[arm]);
        assert!(soft < full * 0.6, "reduced motion {soft} full {full}");
    }

    #[test]
    fn gestures_move_a_hand_off_the_sit_pose() {
        let bytes = std::fs::read(native_path(POOL[0])).unwrap();
        let avatar = parse_vrm(&bytes, POOL[0]).unwrap();
        let rig = Rig::new(&avatar.skeleton, &avatar.humanoid, avatar.faces_negative_z).unwrap();
        let clip = parse_fbx_clip(
            include_bytes!("../../../web/avatars/sit.fbx"),
            "sit",
            &ClipOptions {
                looping: true,
                in_place: true,
                hold_height: false,
                range: None,
            },
        )
        .unwrap();
        let right = avatar.humanoid[HumanBone::RightHand.index()].unwrap();
        let left = avatar.humanoid[HumanBone::LeftHand.index()].unwrap();
        let head = avatar.humanoid[HumanBone::Head.index()].unwrap();
        let point = |pose: &HumanoidPose, node: usize| {
            let mut locals = Vec::new();
            let mut world = Vec::new();
            rig.apply(&avatar.skeleton, pose, &mut locals);
            avatar
                .skeleton
                .world_matrices(&locals, rig.facing_fix(), &mut world);
            world[node].w_axis.truncate()
        };
        let mut sit = HumanoidPose::rest();
        clip.sample(0.0, &mut sit);
        let sit_right = point(&sit, right);
        let sit_left = point(&sit, left);
        let sit_head = point(&sit, head);
        for kind in [
            Gesture::Deal,
            Gesture::Think,
            Gesture::Check,
            Gesture::Call,
            Gesture::Raise,
            Gesture::AllIn,
            Gesture::Fold,
            Gesture::Win,
        ] {
            for variant in 0..4 {
                let mut pose = sit.clone();
                apply_act(
                    &mut pose,
                    Act {
                        kind,
                        age: if kind == Gesture::Think { 0.4 } else { 0.45 },
                        variant,
                    },
                    1.0,
                );
                let travel = point(&pose, right).distance(sit_right)
                    + point(&pose, left).distance(sit_left)
                    + point(&pose, head).distance(sit_head);
                let turn = pose.rotations[HumanBone::Head.index()]
                    .angle_between(sit.rotations[HumanBone::Head.index()]);
                assert!(
                    travel > 0.04 || turn > 0.12,
                    "{kind:?} v{variant} travel {travel:.3} turn {turn:.3}"
                );
            }
        }
    }
}
