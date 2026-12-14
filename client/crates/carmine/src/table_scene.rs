//! The table uses vertex colors. The printed deck uses the textured mesh pass.

pub(crate) mod deck;

use std::f32::consts::{PI, TAU};

use glam::{Mat4, Quat, Vec3, Vec4};
#[cfg(feature = "extended-lighting")]
use motor_core::FillLight;
use motor_core::{
    empty_mesh, mesh_instance, Emitter, Instance, Mesh, MeshBatch, Scene, SkyStyle, Sun, Vertex,
};

use crate::rules::Snapshot;

const FELT: [f32; 4] = [0.035, 0.30, 0.13, 0.08];
const FELT_DEEP: [f32; 4] = [0.02, 0.22, 0.095, 0.08];
const FELT_RIM: [f32; 4] = [0.012, 0.15, 0.065, 0.1];
const LEATHER: [f32; 4] = [0.025, 0.022, 0.02, 0.42];
const LEATHER_TOP: [f32; 4] = [0.045, 0.038, 0.032, 0.46];
const STITCH: [f32; 4] = [0.72, 0.56, 0.26, 0.4];
const WOOD: [f32; 4] = [0.22, 0.11, 0.045, 0.3];
const WOOD_DARK: [f32; 4] = [0.09, 0.042, 0.018, 0.26];
const LINE: [f32; 4] = [0.82, 0.68, 0.32, 0.58];
const INK: [f32; 4] = [0.06, 0.055, 0.06, 0.97];
const GOLD: [f32; 4] = [0.8, 0.62, 0.26, 0.74];
const SHADOW: [f32; 4] = [0.02, 0.03, 0.02, 0.08];
const IVORY: [f32; 4] = [0.9, 0.86, 0.74, 0.42];
const WALL: [f32; 4] = [0.07, 0.038, 0.024, 0.22];
const FLOOR: [f32; 4] = [0.08, 0.042, 0.022, 0.28];
const FLOOR_DARK: [f32; 4] = [0.045, 0.024, 0.014, 0.3];
const CARPET: [f32; 4] = [0.12, 0.035, 0.03, 0.16];
const CEILING: [f32; 4] = [0.03, 0.02, 0.016, 0.18];
const BOTTLE: [[f32; 4]; 4] = [
    [0.08, 0.22, 0.1, 0.2],
    [0.42, 0.22, 0.06, 0.22],
    [0.55, 0.48, 0.16, 0.18],
    [0.18, 0.08, 0.06, 0.24],
];

const FELT_Y: f32 = 0.812;
const PRINT_Y: f32 = 0.84;

pub fn build_scene(snap: &Snapshot) -> Scene {
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(32_768),
        indices: Vec::with_capacity(49_152),
    };
    push_room(&mut mesh);
    push_table(&mut mesh);
    push_bottles(&mut mesh);
    push_bank(&mut mesh, 1.58, 0.92, snap.stacks[0], 0.0);
    push_bank(&mut mesh, -1.68, -0.78, snap.stacks[1], PI);
    if snap.bets[0] > 0 {
        push_bet(&mut mesh, 0.88, 0.83, snap.bets[0]);
    }
    if snap.bets[1] > 0 {
        push_bet(&mut mesh, -0.86, -0.79, snap.bets[1]);
    }
    if snap.pot > 0 {
        push_pot(&mut mesh, snap.pot);
    }
    let button_at = if snap.button == 0 {
        (1.08, 0.68)
    } else {
        (-1.08, -0.58)
    };
    push_button(&mut mesh, button_at.0, button_at.1);

    // Overhead lamp meshes would block the portrait camera and shadow the cards.
    Scene {
        cube: empty_mesh(),
        ground: empty_mesh(),
        instances: Vec::new(),
        batches: {
            let mut batches = vec![MeshBatch {
                instances: vec![mesh_instance(&mesh, Mat4::IDENTITY, Vec4::ONE)],
                mesh,
            }];
            batches.extend(prop_batches());
            batches
        },
        sun: Sun {
            direction: Vec3::new(-0.22, 0.92, 0.3).normalize(),
            color: Vec3::new(1.0, 0.95, 0.84),
            intensity: 1.85,
        },
        sky: SkyStyle {
            horizon: Vec3::new(0.16, 0.07, 0.035),
            zenith: Vec3::new(0.035, 0.02, 0.014),
            abyss: Vec3::new(0.012, 0.008, 0.006),
            sun_glow: 0.12,
            floor_fog: true,
            fog_start: 12.0,
        },
        emitters: vec![Emitter::motes(
            Vec3::new(0.0, 1.45, 0.05),
            2.6,
            Vec3::new(0.78, 0.62, 0.32),
            18,
        )],
        shadow_bounds: Some(Vec4::new(0.0, 1.1, -0.4, 7.6)),
        #[cfg(feature = "extended-lighting")]
        fill_lights: [
            FillLight {
                position: Vec3::new(0.0, 2.7, 0.1),
                color: Vec3::new(1.0, 0.9, 0.68),
                intensity: 2.0,
            },
            FillLight {
                position: Vec3::new(0.0, 1.7, -1.6),
                color: Vec3::new(0.95, 0.55, 0.28),
                intensity: 1.15,
            },
        ],
    }
}

fn push_room(mesh: &mut Mesh) {
    flat(mesh, 0.0, 0.0, 0.0, 12.0, 12.0, FLOOR);
    for i in -8..8 {
        let z = i as f32 * 0.72;
        flat(mesh, 0.0, 0.004, z, 11.5, 0.03, FLOOR_DARK);
    }
    push_disc(mesh, 0.0, 0.014, 0.08, 5.2, 3.7, CARPET, 64);
    wall(mesh, 0.0, 2.15, -5.15, 8.8, 2.15, WALL);
    wall(mesh, -6.4, 2.15, 0.0, 2.15, 8.4, [0.055, 0.03, 0.02, 0.2]);
    wall(mesh, 6.4, 2.15, 0.0, 2.15, 8.4, [0.055, 0.03, 0.02, 0.2]);
    flat(mesh, 0.0, 4.35, 0.0, 12.0, 12.0, CEILING);
    // A warm band behind the bar, so the back wall reads as a lit shelf line.
    wall(mesh, 0.0, 2.55, -5.08, 7.4, 0.08, [0.42, 0.24, 0.08, 1.2]);
}

fn push_bottles(mesh: &mut Mesh) {
    let props = crate::props::bar_props();
    let counter_h = 1.12;
    let shelf_y = 2.05;
    for row in 0..2 {
        let y = if row == 0 { counter_h } else { shelf_y };
        let z = if row == 0 { -4.05 } else { -4.72 };
        for i in 0..14 {
            let x = -3.6 + i as f32 * 0.55;
            let color = BOTTLE[(i + row) % BOTTLE.len()];
            let h = 0.22 + (i % 3) as f32 * 0.05;
            push_bottle(mesh, x, y, z, h, color);
        }
    }
    let _ = props;
}

fn push_bottle(mesh: &mut Mesh, x: f32, y: f32, z: f32, h: f32, color: [f32; 4]) {
    push_ring(mesh, y, y + h * 0.72, 0.045, 0.045, 0.045, 0.045, color, x, z);
    push_disc(mesh, x, y + h * 0.72, z, 0.045, 0.045, color, 10);
    push_ring(
        mesh,
        y + h * 0.72,
        y + h,
        0.016,
        0.016,
        0.016,
        0.016,
        [0.75, 0.7, 0.55, 0.3],
        x,
        z,
    );
}

fn prop_batches() -> Vec<MeshBatch> {
    let props = crate::props::bar_props();
    let mut batches = Vec::new();
    let chair_scale = 0.70 / props.chair.seat_y.max(0.08);
    let chair_lift = 0.0;
    let seats = [
        (0.0, crate::players::SEAT_Z + 0.06, 0.0),
        (0.0, -crate::players::SEAT_Z + 0.04, PI),
        (4.15, 1.05, -1.2),
        (4.15, -1.05, -1.9),
        (-4.15, 1.05, 1.2),
        (-4.15, -1.05, 1.9),
    ];
    let mut chairs = Vec::new();
    for (x, z, yaw) in seats {
        let turn = if props.chair.back_z < 0.0 { yaw + PI } else { yaw };
        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(chair_scale),
            Quat::from_rotation_y(turn),
            Vec3::new(x, chair_lift, z),
        );
        chairs.push(mesh_instance(&props.chair.mesh, model, Vec4::ONE));
    }
    if !chairs.is_empty() && !props.chair.mesh.vertices.is_empty() {
        batches.push(MeshBatch {
            mesh: props.chair.mesh.clone(),
            instances: chairs,
        });
    }

    let counter_scale = 1.12 / props.counter.height;
    let mut counters = Vec::new();
    let span = 0.43 * counter_scale;
    for i in -3..=3 {
        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(counter_scale),
            Quat::from_rotation_y(PI),
            Vec3::new(i as f32 * span, 0.0, -4.15),
        );
        counters.push(mesh_instance(&props.counter.mesh, model, Vec4::ONE));
    }
    push_batch(&mut batches, &props.counter.mesh, counters);

    let cabinet_scale = 1.05 / props.cabinet.height;
    let mut cabinets = Vec::new();
    for i in -3..=3 {
        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(cabinet_scale),
            Quat::from_rotation_y(PI),
            Vec3::new(i as f32 * 0.43 * cabinet_scale, 0.0, -4.62),
        );
        cabinets.push(mesh_instance(&props.cabinet.mesh, model, Vec4::ONE));
    }
    push_batch(&mut batches, &props.cabinet.mesh, cabinets);

    let shelf_scale = 0.72 / props.shelf.height;
    let mut shelves = Vec::new();
    for i in -4..=4 {
        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(shelf_scale),
            Quat::from_rotation_y(PI),
            Vec3::new(i as f32 * 0.9, 1.85, -4.85),
        );
        shelves.push(mesh_instance(&props.shelf.mesh, model, Vec4::ONE));
    }
    push_batch(&mut batches, &props.shelf.mesh, shelves);

    let stool_scale = 0.78 / props.stool.height;
    let mut stools = Vec::new();
    for x in [-2.4, -1.2, 0.0, 1.2, 2.4] {
        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(stool_scale),
            Quat::IDENTITY,
            Vec3::new(x, 0.0, -3.72),
        );
        stools.push(mesh_instance(&props.stool.mesh, model, Vec4::ONE));
    }
    push_batch(&mut batches, &props.stool.mesh, stools);

    let lamp_scale = 1.65 / props.floor_lamp.height;
    let mut lamps = Vec::new();
    for x in [-4.6, 4.6] {
        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(lamp_scale),
            Quat::IDENTITY,
            Vec3::new(x, 0.0, -2.4),
        );
        lamps.push(mesh_instance(&props.floor_lamp.mesh, model, Vec4::ONE));
    }
    push_batch(&mut batches, &props.floor_lamp.mesh, lamps);

    let wall_span = props
        .wall_lamp
        .mesh
        .vertices
        .iter()
        .map(|vertex| vertex.position[0].abs().max(vertex.position[1].abs()).max(vertex.position[2].abs()))
        .fold(0.05_f32, f32::max);
    let wall_scale = 0.28 / wall_span;
    let mut sconces = Vec::new();
    for x in [-3.2, 0.0, 3.2] {
        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(wall_scale),
            Quat::from_rotation_y(PI),
            Vec3::new(x, 2.35, -5.02),
        );
        sconces.push(mesh_instance(&props.wall_lamp.mesh, model, Vec4::ONE));
    }
    push_batch(&mut batches, &props.wall_lamp.mesh, sconces);
    batches
}

fn push_batch(batches: &mut Vec<MeshBatch>, mesh: &Mesh, instances: Vec<Instance>) {
    if mesh.vertices.is_empty() || instances.is_empty() {
        return;
    }
    batches.push(MeshBatch {
        mesh: mesh.clone(),
        instances,
    });
}

fn push_table(mesh: &mut Mesh) {
    // Pedestal, then the wooden apron, leather rail, and felt.
    push_ring(mesh, 0.02, 0.42, 0.62, 0.48, 0.5, 0.38, WOOD_DARK, 0.0, 0.0);
    push_disc(mesh, 0.0, 0.42, 0.0, 0.52, 0.4, WOOD, 32);
    push_disc(mesh, 0.0, 0.455, 0.0, 3.38, 2.12, WOOD_DARK, 96);
    push_ring(mesh, 0.455, 0.62, 3.38, 2.12, 3.22, 2.0, WOOD, 0.0, 0.0);
    push_annulus(mesh, 0.622, 3.18, 1.96, 3.3, 2.06, WOOD, 96, 0.0, 0.0);
    // Grain bands on the apron.
    for i in 0..3 {
        let band = 3.26 - i as f32 * 0.12;
        let tone = if i % 2 == 0 { WOOD } else { WOOD_DARK };
        push_annulus(
            mesh,
            0.624,
            band - 0.03,
            (band - 0.03) * 0.63,
            band,
            band * 0.63,
            tone,
            80,
            0.0,
            0.0,
        );
    }
    push_ring(mesh, 0.62, 0.96, 3.22, 1.98, 2.62, 1.5, LEATHER, 0.0, 0.0);
    push_annulus(mesh, 0.962, 2.64, 1.52, 3.16, 1.92, LEATHER_TOP, 96, 0.0, 0.0);
    push_stitches(mesh, 0.968, 2.9, 1.72, 96);
    push_annulus(mesh, 0.966, 2.6, 1.5, 2.66, 1.54, GOLD, 96, 0.0, 0.0);
    push_disc(mesh, 0.0, FELT_Y, 0.0, 2.66, 1.54, FELT_RIM, 96);
    push_disc(mesh, 0.0, FELT_Y + 0.002, 0.0, 2.52, 1.44, FELT_DEEP, 96);
    push_disc(mesh, 0.0, FELT_Y + 0.004, 0.0, 2.28, 1.28, FELT, 96);
    // Soft pool of lamp light on the cloth. Still geometry: a paler inner oval.
    push_disc(mesh, 0.0, FELT_Y + 0.005, 0.04, 1.55, 0.82, [0.05, 0.36, 0.16, 0.1], 64);
    push_annulus(mesh, FELT_Y + 0.007, 2.18, 1.18, 2.24, 1.22, LINE, 96, 0.0, 0.0);
    push_annulus(mesh, FELT_Y + 0.007, 2.26, 1.24, 2.29, 1.265, [0.55, 0.42, 0.16, 0.4], 96, 0.0, 0.0);
}

fn push_stitches(mesh: &mut Mesh, y: f32, rx: f32, rz: f32, n: u32) {
    for i in 0..n {
        if i % 2 == 1 {
            continue;
        }
        let a = i as f32 / n as f32 * TAU;
        let (s, c) = a.sin_cos();
        let x = c * rx;
        let z = s * rz;
        let tx = -s * 0.035;
        let tz = c * 0.022;
        quad(
            mesh,
            Vec3::new(x - tx, y, z - tz),
            Vec3::new(x + tx, y, z + tz),
            Vec3::new(x + tx + c * 0.012, y, z + tz + s * 0.012),
            Vec3::new(x - tx + c * 0.012, y, z - tz + s * 0.012),
            STITCH,
        );
    }
}

fn chip_palette(amount: u32) -> ([f32; 4], [f32; 4]) {
    if amount >= 500 {
        ([0.42, 0.12, 0.48, 0.36], [0.78, 0.64, 0.22, 0.5])
    } else if amount >= 100 {
        ([0.08, 0.075, 0.07, 0.34], [0.72, 0.68, 0.58, 0.46])
    } else if amount >= 25 {
        ([0.07, 0.32, 0.15, 0.34], [0.78, 0.72, 0.52, 0.48])
    } else if amount >= 5 {
        ([0.58, 0.07, 0.09, 0.36], [0.82, 0.74, 0.55, 0.5])
    } else {
        ([0.78, 0.76, 0.7, 0.32], [0.16, 0.14, 0.12, 0.4])
    }
}

fn push_bank(mesh: &mut Mesh, x: f32, z: f32, amount: u32, yaw: f32) {
    let columns = [
        (amount.min(800), 3, 9, 0.15),
        (amount / 5, 2, 6, 0.13),
    ];
    let offsets = [(-0.16, 0.02), (0.14, -0.04)];
    for (i, (value, min_n, max_n, radius)) in columns.iter().enumerate() {
        let n = (*value / 20).clamp(*min_n + 1, *max_n + 6);
        let (ox, oz) = rot(offsets[i].0, offsets[i].1, yaw);
        push_stack(mesh, x + ox, z + oz, n, *radius, *value);
    }
}

fn push_bet(mesh: &mut Mesh, x: f32, z: f32, amount: u32) {
    let n = (amount / 10).clamp(1, 6);
    push_stack(mesh, x, z, n, 0.1, amount);
}

fn push_pot(mesh: &mut Mesh, amount: u32) {
    let n = (amount / 20).clamp(2, 7);
    push_stack(mesh, -1.78, 0.0, n, 0.115, amount);
    if amount >= 40 {
        push_stack(mesh, -1.96, 0.16, (n / 2).max(2), 0.1, amount / 2);
    }
}

fn push_stack(mesh: &mut Mesh, x: f32, z: f32, n: u32, radius: f32, amount: u32) {
    push_disc(mesh, x + 0.03, FELT_Y + 0.006, z + 0.02, radius * 1.15, radius * 1.05, SHADOW, 20);
    let (face, spot) = chip_palette(amount);
    let clay = [face[0] * 0.55, face[1] * 0.55, face[2] * 0.55, face[3]];
    for i in 0..n {
        let y0 = 0.822 + i as f32 * 0.028;
        let y1 = y0 + 0.022;
        push_ring(mesh, y0, y1, radius, radius, radius, radius, clay, x, z);
        push_edge_spots(mesh, x, z, y0, y1, radius, spot);
        push_disc(mesh, x, y1, z, radius, radius, clay, 28);
        push_disc(mesh, x, y1 + 0.001, z, radius * 0.78, radius * 0.78, face, 28);
        push_annulus(
            mesh,
            y1 + 0.002,
            radius * 0.76,
            radius * 0.76,
            radius * 0.88,
            radius * 0.88,
            spot,
            28,
            x,
            z,
        );
        push_face_spots(mesh, x, z, y1 + 0.002, radius, spot);
    }
}

fn push_edge_spots(mesh: &mut Mesh, x: f32, z: f32, y0: f32, y1: f32, radius: f32, color: [f32; 4]) {
    let n = 36u32;
    for i in 0..n {
        if i % 9 > 2 {
            continue;
        }
        let a0 = i as f32 / n as f32 * TAU;
        let a1 = (i + 1) as f32 / n as f32 * TAU;
        let at = |a: f32, y: f32| Vec3::new(x + a.cos() * radius, y, z + a.sin() * radius);
        quad(mesh, at(a0, y0), at(a1, y0), at(a1, y1), at(a0, y1), color);
    }
}

fn push_face_spots(mesh: &mut Mesh, x: f32, z: f32, y: f32, radius: f32, color: [f32; 4]) {
    let n = 8u32;
    let mid = radius * 0.9;
    let along = radius * 0.1;
    let radial = radius * 0.055;
    for i in 0..n {
        let a = (i as f32 + 0.5) / n as f32 * TAU;
        let (s, c) = a.sin_cos();
        let px = x + c * mid;
        let pz = z + s * mid;
        let tx = -s * along;
        let tz = c * along;
        let rx = c * radial;
        let rz = s * radial;
        quad(
            mesh,
            Vec3::new(px - tx - rx, y, pz - tz - rz),
            Vec3::new(px + tx - rx, y, pz + tz - rz),
            Vec3::new(px + tx + rx, y, pz + tz + rz),
            Vec3::new(px - tx + rx, y, pz - tz + rz),
            color,
        );
    }
}

fn push_button(mesh: &mut Mesh, x: f32, z: f32) {
    push_disc(mesh, x + 0.02, FELT_Y + 0.006, z + 0.015, 0.13, 0.12, SHADOW, 24);
    push_ring(mesh, 0.818, 0.834, 0.12, 0.12, 0.12, 0.12, IVORY, x, z);
    push_disc(mesh, x, 0.836, z, 0.12, 0.12, IVORY, 28);
    push_annulus(mesh, 0.838, 0.09, 0.09, 0.112, 0.112, GOLD, 28, x, z);
    // A block D, readable from the camera.
    let ink = INK;
    fill_quad(
        mesh,
        x,
        z,
        0.0,
        (-0.028, -0.038),
        (-0.01, -0.038),
        (-0.01, 0.038),
        (-0.028, 0.038),
        ink,
    );
    stroke(
        mesh,
        x,
        z,
        0.0,
        &[[0.0, -0.036], [0.03, -0.02], [0.03, 0.02], [0.0, 0.036]],
        0.016,
        ink,
    );
}

fn stroke(mesh: &mut Mesh, x: f32, z: f32, yaw: f32, pts: &[[f32; 2]], width: f32, color: [f32; 4]) {
    let r = width * 0.5;
    for pair in pts.windows(2) {
        let (ax, az) = (pair[0][0], pair[0][1]);
        let (bx, bz) = (pair[1][0], pair[1][1]);
        let dx = bx - ax;
        let dz = bz - az;
        let len = (dx * dx + dz * dz).sqrt();
        if len < 1.0e-5 {
            continue;
        }
        let nx = -dz / len * r;
        let nz = dx / len * r;
        fill_quad(
            mesh,
            x,
            z,
            yaw,
            (ax - nx, az - nz),
            (ax + nx, az + nz),
            (bx + nx, bz + nz),
            (bx - nx, bz - nz),
            color,
        );
        fill_disc(mesh, x, z, yaw, ax, az, r, color);
        fill_disc(mesh, x, z, yaw, bx, bz, r, color);
    }
}

fn fill_disc(mesh: &mut Mesh, x: f32, z: f32, yaw: f32, lx: f32, lz: f32, radius: f32, color: [f32; 4]) {
    let n = 22u32;
    let center = place(x, PRINT_Y, z, yaw, lx, lz);
    for i in 0..n {
        let a0 = i as f32 / n as f32 * TAU;
        let a1 = (i + 1) as f32 / n as f32 * TAU;
        let p0 = place(x, PRINT_Y, z, yaw, lx + a0.cos() * radius, lz + a0.sin() * radius);
        let p1 = place(x, PRINT_Y, z, yaw, lx + a1.cos() * radius, lz + a1.sin() * radius);
        tri(mesh, center, p1, p0, color);
    }
}

fn fill_quad(
    mesh: &mut Mesh,
    x: f32,
    z: f32,
    yaw: f32,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    d: (f32, f32),
    color: [f32; 4],
) {
    quad(
        mesh,
        place(x, PRINT_Y, z, yaw, a.0, a.1),
        place(x, PRINT_Y, z, yaw, b.0, b.1),
        place(x, PRINT_Y, z, yaw, c.0, c.1),
        place(x, PRINT_Y, z, yaw, d.0, d.1),
        color,
    );
}

fn place(x: f32, y: f32, z: f32, yaw: f32, lx: f32, lz: f32) -> Vec3 {
    let (dx, dz) = rot(lx, lz, yaw);
    Vec3::new(x + dx, y, z + dz)
}

fn round_outline(hx: f32, hz: f32, radius: f32, n: u32) -> Vec<[f32; 2]> {
    let r = radius.min(hx * 0.5).min(hz * 0.5);
    let corners = [
        (hx - r, hz - r, 0.0),
        (-(hx - r), hz - r, PI * 0.5),
        (-(hx - r), -(hz - r), PI),
        (hx - r, -(hz - r), PI * 1.5),
    ];
    let mut pts = Vec::with_capacity((n * 4) as usize);
    for (ox, oz, a0) in corners {
        for i in 0..n {
            let a = a0 + i as f32 / (n - 1) as f32 * (PI * 0.5);
            pts.push([ox + a.cos() * r, oz + a.sin() * r]);
        }
    }
    pts
}

fn rot(x: f32, z: f32, yaw: f32) -> (f32, f32) {
    let (s, c) = yaw.sin_cos();
    (x * c - z * s, x * s + z * c)
}

fn wall(mesh: &mut Mesh, x: f32, y: f32, z: f32, hx: f32, hy: f32, color: [f32; 4]) {
    // A slab facing the table. `hx` is half-width on X for the back wall; side walls
    // reuse the same call with a swapped extent by drawing two triangles as a thin box face.
    let y0 = y - hy;
    let y1 = y + hy;
    if z.abs() > x.abs() {
        quad(
            mesh,
            Vec3::new(x - hx, y0, z),
            Vec3::new(x + hx, y0, z),
            Vec3::new(x + hx, y1, z),
            Vec3::new(x - hx, y1, z),
            color,
        );
    } else {
        quad(
            mesh,
            Vec3::new(x, y0, z - hy * 4.0),
            Vec3::new(x, y0, z + hy * 4.0),
            Vec3::new(x, y1, z + hy * 4.0),
            Vec3::new(x, y1, z - hy * 4.0),
            color,
        );
    }
}

fn flat(mesh: &mut Mesh, x: f32, y: f32, z: f32, hx: f32, hz: f32, color: [f32; 4]) {
    let corners = [(-hx, hz), (hx, hz), (hx, -hz), (-hx, -hz)];
    let mut p = [Vec3::ZERO; 4];
    for (i, (lx, lz)) in corners.iter().enumerate() {
        p[i] = Vec3::new(x + lx, y, z + lz);
    }
    quad(mesh, p[0], p[1], p[2], p[3], color);
}

fn push_disc(mesh: &mut Mesh, x: f32, y: f32, z: f32, rx: f32, rz: f32, color: [f32; 4], n: u32) {
    let center = Vec3::new(x, y, z);
    for i in 0..n {
        let a0 = i as f32 / n as f32 * TAU;
        let a1 = (i + 1) as f32 / n as f32 * TAU;
        let p0 = Vec3::new(x + a0.cos() * rx, y, z + a0.sin() * rz);
        let p1 = Vec3::new(x + a1.cos() * rx, y, z + a1.sin() * rz);
        tri(mesh, center, p1, p0, color);
    }
}

fn push_annulus(
    mesh: &mut Mesh,
    y: f32,
    rx_in: f32,
    rz_in: f32,
    rx_out: f32,
    rz_out: f32,
    color: [f32; 4],
    n: u32,
    x: f32,
    z: f32,
) {
    for i in 0..n {
        let a0 = i as f32 / n as f32 * TAU;
        let a1 = (i + 1) as f32 / n as f32 * TAU;
        let p = |a: f32, rx: f32, rz: f32| Vec3::new(x + a.cos() * rx, y, z + a.sin() * rz);
        quad(
            mesh,
            p(a0, rx_in, rz_in),
            p(a1, rx_in, rz_in),
            p(a1, rx_out, rz_out),
            p(a0, rx_out, rz_out),
            color,
        );
    }
}

fn push_ring(
    mesh: &mut Mesh,
    y0: f32,
    y1: f32,
    rx: f32,
    rz: f32,
    rx_top: f32,
    rz_top: f32,
    color: [f32; 4],
    x: f32,
    z: f32,
) {
    let n = 80u32;
    for i in 0..n {
        let a0 = i as f32 / n as f32 * TAU;
        let a1 = (i + 1) as f32 / n as f32 * TAU;
        let b0 = Vec3::new(x + a0.cos() * rx, y0, z + a0.sin() * rz);
        let b1 = Vec3::new(x + a1.cos() * rx, y0, z + a1.sin() * rz);
        let t1 = Vec3::new(x + a1.cos() * rx_top, y1, z + a1.sin() * rz_top);
        let t0 = Vec3::new(x + a0.cos() * rx_top, y1, z + a0.sin() * rz_top);
        quad(mesh, b0, b1, t1, t0, color);
    }
}

fn tri(mesh: &mut Mesh, a: Vec3, b: Vec3, c: Vec3, color: [f32; 4]) {
    let normal = (b - a).cross(c - a).normalize_or_zero();
    let base = mesh.vertices.len() as u32;
    for (p, uv) in [(a, [0.0, 0.0]), (b, [1.0, 0.0]), (c, [0.5, 1.0])] {
        mesh.vertices.push(Vertex {
            position: p.to_array(),
            normal: normal.to_array(),
            uv,
            color,
        });
    }
    mesh.indices.extend([base, base + 1, base + 2]);
}

fn quad(mesh: &mut Mesh, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [f32; 4]) {
    let normal = (b - a).cross(c - a).normalize_or_zero();
    let base = mesh.vertices.len() as u32;
    for (p, uv) in [
        (a, [0.0, 0.0]),
        (b, [1.0, 0.0]),
        (c, [1.0, 1.0]),
        (d, [0.0, 1.0]),
    ] {
        mesh.vertices.push(Vertex {
            position: p.to_array(),
            normal: normal.to_array(),
            uv,
            color,
        });
    }
    mesh.indices
        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}
