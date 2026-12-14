//! Seated VRM players. The deck stays a separate skinned mesh.

use anyhow::{Context, Result};
use glam::{Mat4, Quat, Vec3};
use motor_assets::{parse_fbx_clip, parse_vrm, ClipOptions};
use motor_core::{Avatar, HumanBone, HumanoidClip, HumanoidPose, Rig, Transform};

pub(crate) const HERO_FILE: &str = "hero.vrm";
pub(crate) const NOIR_FILE: &str = "noir.vrm";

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

    pub(crate) fn palette(&mut self, time: f32, lean: f32, sit: Option<&HumanoidClip>) -> &[Mat4] {
        let mut pose = match sit {
            Some(clip) => {
                let mut pose = HumanoidPose::rest();
                clip.sample(time, &mut pose);
                pose
            }
            None => seated_pose(time, lean),
        };
        if lean.abs() > 0.0 {
            let spine = HumanBone::Spine.index();
            pose.rotations[spine] *= Quat::from_rotation_x(lean);
        }
        self.rig
            .apply(&self.avatar.skeleton, &pose, &mut self.locals);
        self.avatar
            .skeleton
            .world_matrices(&self.locals, self.root, &mut self.world);
        self.avatar.palette(&self.world, &mut self.palette);
        &self.palette
    }
}

pub(crate) struct Cast {
    pub hero: Seated,
    pub noir: Seated,
    pub(crate) sit: Option<HumanoidClip>,
}

impl Cast {
    pub(crate) fn hero_avatar(&self) -> &Avatar {
        &self.hero.avatar
    }

    pub(crate) fn noir_avatar(&self) -> &Avatar {
        &self.noir.avatar
    }

    pub(crate) fn from_bytes(hero: &[u8], noir: &[u8]) -> Result<Self> {
        let hero = parse_vrm(hero, "hero").context("no pude leer el VRM de tu asiento")?;
        let noir = parse_vrm(noir, "noir").context("no pude leer el VRM de Noir")?;
        let hero_seat = seat_matrix(&hero, 0.0, SEAT_Z, std::f32::consts::PI);
        let noir_seat = seat_matrix(&noir, 0.0, -SEAT_Z + 0.1, 0.0);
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
        Ok(Self {
            hero: Seated::new(hero, hero_seat)?,
            noir: Seated::new(noir, noir_seat)?,
            sit,
        })
    }
}

/// Distance from the table center to each player's hips.
pub(crate) const SEAT_Z: f32 = 3.18;

fn adult_scale(avatar: &Avatar) -> f32 {
    let height = (avatar.bounds_max.y - avatar.bounds_min.y).max(0.2);
    // The sit clip drops the head to about a meter at life size. Scale past
    // standing height so the seated head and shoulders clear the rail.
    (2.24 / height).clamp(0.8, 1.6)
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
    let hero = read_avatar(HERO_FILE).await?;
    let noir = read_avatar(NOIR_FILE).await?;
    Cast::from_bytes(&hero, &noir)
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
    fn seated_pose_drops_the_hips_and_folds_the_legs() {
        let bytes = std::fs::read(native_path(HERO_FILE)).expect("hero vrm");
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
        for file in [HERO_FILE, NOIR_FILE] {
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
}
