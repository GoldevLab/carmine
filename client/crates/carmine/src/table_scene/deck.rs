//! The motor's textured mesh pass takes a joint palette. Each card is one
//! rigid part, so dealing only changes matrices, never the texture or UVs.
use std::io::Cursor;

use anyhow::{ensure, Context, Result};
use glam::{Mat4, Quat, Vec3};
use motor_core::{
    AlphaMode, Avatar, HumanBone, Image, Skeleton, SkinMaterial, SkinPart, SkinVertex, Transform,
};

use super::{round_outline, FELT_Y};
use crate::rules::Snapshot;

const BACK: usize = 52;
const BACKS: usize = crate::rules::MAX_SEATS * 2;
const SHOE: usize = BACK + BACKS;
const PARTS: usize = SHOE + 1;
const HX: f32 = 0.28;
const HZ: f32 = HX * 1.4;
const RADIUS: f32 = 0.032;
const THICKNESS: f32 = 0.009;
const PILE_HEIGHT: f32 = 0.105;
/// Larger than the close camera, so the wider nine-seat shot keeps the faces readable.
const HOLE_SCALE: f32 = 0.94;
const BOARD_SCALE: f32 = 1.08;

fn hidden() -> Mat4 {
    Mat4::from_translation(Vec3::NEG_Y * 100.)
}

fn atlas() -> Result<Image> {
    let mut reader =
        png::Decoder::new(Cursor::new(include_bytes!("../../art/deck.png"))).read_info()?;
    let mut rgba = vec![
        0;
        reader
            .output_buffer_size()
            .context("Card atlas is too large")?
    ];
    let info = reader.next_frame(&mut rgba)?;
    ensure!(
        (info.width, info.height) == (2048, 2464)
            && info.color_type == png::ColorType::Rgba
            && info.bit_depth == png::BitDepth::Eight,
        "Expected an 8 × 7 RGBA8 card atlas"
    );
    Ok(Image {
        width: info.width,
        height: info.height,
        rgba,
    })
}

pub(crate) fn mesh() -> Result<Avatar> {
    let image = atlas()?;
    let outline = round_outline(HX, HZ, RADIUS, 18);
    let count = outline.len() as u32;
    let mut vertices = Vec::with_capacity(PARTS * (1 + 3 * outline.len()));
    let mut indices = Vec::with_capacity(PARTS * 9 * outline.len());
    for part in 0..PARTS {
        // Same tile for both hidden hands and the top of the draw pile.
        let tile = part.min(BACK);
        let cx = (tile % 8) as f32 * 256.0 + 128.0;
        let cy = (tile / 8) as f32 * 352.0 + 176.0;
        let vertex = |position: Vec3, normal: Vec3| SkinVertex {
            position: position.to_array(),
            normal: normal.to_array(),
            uv: [
                (cx + position.x * 120.0 / HX) / image.width as f32,
                (cy + position.z * 168.0 / HZ) / image.height as f32,
            ],
            joints: [part as u16, 0, 0, 0],
            weights: [1., 0., 0., 0.],
        };
        let center = vertices.len() as u32;
        vertices.push(vertex(Vec3::ZERO, Vec3::Y));
        let depth = if part == SHOE {
            PILE_HEIGHT + THICKNESS
        } else {
            THICKNESS
        };
        for &[x, z] in &outline {
            let p = Vec3::new(x, 0., z);
            let inner = Vec3::new(HX - RADIUS, 0., HZ - RADIUS);
            let normal = (p - p.clamp(-inner, inner)).normalize();
            vertices.push(vertex(p, Vec3::Y));
            vertices.push(vertex(p, normal));
            vertices.push(vertex(p - Vec3::Y * depth, normal));
        }
        for i in 0..count {
            let a = center + 1 + i * 3;
            let b = center + 1 + ((i + 1) % count) * 3;
            indices.extend([center, b, a, a + 1, b + 1, b + 2, a + 1, b + 2, a + 2]);
        }
    }
    let skeleton = Skeleton::new(
        (0..PARTS).map(|i| format!("card-{i}")).collect(),
        vec![None; PARTS],
        vec![Transform::IDENTITY; PARTS],
    )
    .map_err(anyhow::Error::msg)?;
    Ok(Avatar {
        name: "Carmine".into(),
        skeleton,
        humanoid: [None; HumanBone::COUNT],
        faces_negative_z: false,
        joints: (0..PARTS).collect(),
        inverse_bind: vec![Mat4::IDENTITY; PARTS],
        parts: vec![SkinPart {
            first_index: 0,
            index_count: indices.len() as u32,
            material: 0,
        }],
        vertices,
        indices,
        images: vec![image],
        materials: vec![SkinMaterial {
            name: "Printed stock".into(),
            base_color: [0.60, 0.68, 0.78, 1.],
            shade_color: [0.78, 0.78, 0.82],
            texture: Some(0),
            // The atlas corners are transparent. Cutout coverage keeps the
            // printed edge smooth instead of stair-stepping the felt.
            alpha: AlphaMode::Mask(0.42),
            double_sided: false,
            order: 0,
            #[cfg(feature = "extended-lighting")]
            shade_shift: 0.,
            #[cfg(feature = "extended-lighting")]
            outline_width: 0.,
            #[cfg(feature = "extended-lighting")]
            outline_color: [0.; 3],
        }],
        bounds_min: Vec3::new(-HX, -PILE_HEIGHT - THICKNESS, -HZ),
        bounds_max: Vec3::new(HX, 0., HZ),
        springs: Vec::new(),
        collider_groups: Vec::new(),
        blink: Vec::new(),
        mouth: Vec::new(),
    })
}

fn hole_at(seat: usize, i: usize) -> (f32, f32, f32) {
    let angle = seat as f32 * std::f32::consts::TAU / crate::rules::MAX_SEATS as f32;
    let side = if i == 0 { -1.0 } else { 1.0 };
    let reach = if seat == 0 { 0.46 } else { 0.74 };
    let x = angle.sin() * 1.58 + angle.cos() * side * 0.15;
    let z = angle.cos() * reach - angle.sin() * side * 0.15;
    (x, z, angle)
}

fn pose(x: f32, z: f32, yaw: f32, lift: f32, scale: f32) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        Vec3::splat(scale),
        Quat::from_rotation_y(-yaw),
        Vec3::new(x, FELT_Y + THICKNESS + 0.009 + lift, z),
    )
}

pub(crate) fn poses(snap: &Snapshot) -> [Mat4; PARTS] {
    let mut cards = [hidden(); PARTS];
    let lift = if snap.turn == 0 && !snap.done && !snap.dealing {
        0.012
    } else {
        0.
    };
    for seat in 0..crate::rules::MAX_SEATS {
        if !snap.live[seat] || snap.folded[seat] {
            continue;
        }
        for i in 0..2 {
            let (x, z, yaw) = hole_at(seat, i);
            let part = if seat == 0 || snap.open[seat] {
                snap.holes[seat][i].id() as usize
            } else {
                BACK + seat * 2 + i
            };
            let card_lift = if seat == 0 { lift } else { 0.0 };
            cards[part] = pose(x, z, yaw, card_lift, HOLE_SCALE);
        }
    }
    for (i, card) in snap.board.iter().enumerate() {
        let x = (i as f32 - (snap.board.len() - 1) as f32 * 0.5) * 0.42;
        cards[card.id() as usize] = pose(x, -0.02, 0., 0., BOARD_SCALE);
    }
    cards[SHOE] = pose(1.9, -0.09, 0.18, PILE_HEIGHT, BOARD_SCALE);
    cards
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{Card, Table};

    #[test]
    fn all_faces_have_distinct_art_and_all_backs_share_one_tile() {
        let deck = mesh().unwrap();
        let image = &deck.images[0];
        let mut tiles = std::collections::HashSet::new();
        let stride = deck.vertices.len() / PARTS;
        for (id, part) in deck.vertices.chunks_exact(stride).enumerate() {
            let [u, v] = part[0].uv;
            let x = (u * image.width as f32).round() as usize - 120;
            let y = (v * image.height as f32).round() as usize - 168;
            let tile_id = if id >= BACK { BACK } else { id };
            assert_eq!((y / 352) * 8 + x / 256, tile_id);
            let tile: Vec<_> = image
                .rgba
                .chunks_exact(image.width as usize * 4)
                .skip(y)
                .take(336)
                .map(|row| &row[x * 4..(x + 240) * 4])
                .collect();
            if id < BACK {
                let card = Card::from_id(id as u8);
                // Sample the printed suit below the top-left index.
                let ink = &tile[84][27 * 4..][..3];
                assert!(ink[1] < 50 && ink[2] < 80, "missing suit: {card:?}");
                assert_eq!(ink[0] > 100, card.red(), "wrong ink: {card:?}");
                assert!(tile[0][3] < 8, "hard corner on {}", card.label());
                assert_eq!(tile[168][120 * 4 + 3], 255, "face alpha: {}", card.label());
                if card.rank() <= 8 {
                    assert_eq!(count_pips(&tile), card.rank() + 2, "{}", card.label());
                }
            }
            assert_eq!(tiles.insert(tile), id <= BACK);
        }
    }

    // Count connected ink regions in the actual print, excluding the two
    // index columns. This also catches touching or clipped pips.
    fn count_pips(tile: &[&[u8]]) -> u8 {
        const WIDTH: usize = 140;
        let mut ink: Vec<bool> = tile
            .iter()
            .flat_map(|row| {
                row[50 * 4..190 * 4]
                    .chunks_exact(4)
                    .map(|pixel| pixel[1] < 128)
            })
            .collect();
        let mut count = 0;
        let mut pending = Vec::new();
        for start in 0..ink.len() {
            if !ink[start] {
                continue;
            }
            count += 1;
            ink[start] = false;
            pending.push(start);
            while let Some(i) = pending.pop() {
                assert!(
                    i >= WIDTH && i + WIDTH < ink.len() && i % WIDTH != 0 && i % WIDTH != WIDTH - 1
                );
                for j in [i - 1, i + 1, i - WIDTH, i + WIDTH] {
                    if std::mem::take(&mut ink[j]) {
                        pending.push(j);
                    }
                }
            }
        }
        count
    }

    #[test]
    fn reveal_replaces_only_the_two_hidden_cards() {
        let mut snap = Table::new().snapshot();
        let card = Card::from_id;
        snap.hero = [card(0), card(25)];
        snap.holes[0] = snap.hero;
        snap.board = [8, 9, 10, 11, 12].map(card).to_vec();
        let down = poses(&snap);
        assert_eq!(down[..BACK].iter().filter(|&&p| p != hidden()).count(), 7);
        snap.open[1] = true;
        snap.holes[1] = [card(26), card(51)];
        let up = poses(&snap);
        assert_eq!([up[26], up[51]], [down[BACK + 2], down[BACK + 3]]);
        assert_eq!([up[BACK + 2], up[BACK + 3]], [hidden(); 2]);
        for id in [0, 25, 8, 9, 10, 11, 12, SHOE] {
            assert_ne!(up[id], hidden());
            assert_eq!(up[id], down[id]);
        }
    }

    #[test]
    fn hole_cards_stay_inside_the_gold_line() {
        let snap = Table::new().snapshot();
        let cards = poses(&snap);
        let reach = HOLE_SCALE * HZ;
        for seat in 0..crate::rules::MAX_SEATS {
            for i in 0..2 {
                let part = if seat == 0 {
                    snap.hero[i].id() as usize
                } else {
                    BACK + seat * 2 + i
                };
                let at = cards[part].w_axis;
                let x = at.x.abs() + reach;
                let z = at.z.abs() + reach;
                assert!(x < 2.18 && z < 1.18, "seat {seat} card at {}, {}", at.x, at.z);
            }
        }
    }
}
