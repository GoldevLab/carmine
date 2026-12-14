//! Static Kenney Furniture Kit models, CC0. The renderer draws vertex colors,
//! so each material's base color is baked into the mesh.

use std::sync::OnceLock;

use anyhow::{bail, Context, Result};
use glam::{Mat4, Quat, Vec3};
use motor_assets::Glb;
use motor_core::{Mesh, Vertex};
use serde_json::Value;

pub(crate) struct Prop {
    pub mesh: Mesh,
    /// Seat cushion height after the model is stood on y = 0. Zero when the model has no seat.
    pub seat_y: f32,
    /// +1 when the backrest sits on +Z, -1 when it sits on -Z.
    pub back_z: f32,
    pub height: f32,
}

pub(crate) struct BarProps {
    pub chair: Prop,
    pub counter: Prop,
    pub cabinet: Prop,
    pub shelf: Prop,
    pub stool: Prop,
    pub floor_lamp: Prop,
    pub wall_lamp: Prop,
}

static PROPS: OnceLock<BarProps> = OnceLock::new();

pub(crate) fn bar_props() -> &'static BarProps {
    PROPS.get_or_init(|| {
        load_all().unwrap_or_else(|error| {
            log::warn!("muebles: {error:#}");
            BarProps {
                chair: empty_prop(),
                counter: empty_prop(),
                cabinet: empty_prop(),
                shelf: empty_prop(),
                stool: empty_prop(),
                floor_lamp: empty_prop(),
                wall_lamp: empty_prop(),
            }
        })
    })
}

fn empty_prop() -> Prop {
    Prop {
        mesh: Mesh {
            vertices: Vec::new(),
            indices: Vec::new(),
        },
        seat_y: 0.0,
        back_z: 1.0,
        height: 1.0,
    }
}

fn load_all() -> Result<BarProps> {
    Ok(BarProps {
        chair: load(include_bytes!("../../../web/models/loungeChair.glb"), true)?,
        counter: load(include_bytes!("../../../web/models/kitchenBar.glb"), false)?,
        cabinet: load(include_bytes!("../../../web/models/kitchenCabinet.glb"), false)?,
        shelf: load(
            include_bytes!("../../../web/models/kitchenCabinetUpper.glb"),
            false,
        )?,
        stool: load(include_bytes!("../../../web/models/stoolBar.glb"), true)?,
        floor_lamp: load(include_bytes!("../../../web/models/lampRoundFloor.glb"), false)?,
        wall_lamp: load(include_bytes!("../../../web/models/lampWall.glb"), false)?,
    })
}

fn load(bytes: &[u8], seat: bool) -> Result<Prop> {
    let glb = Glb::parse(bytes).context("GLB")?;
    let mut mesh = Mesh {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    let mut seat_max = 0.0_f32;
    let mut back_sum = 0.0_f32;
    let mut back_n = 0.0_f32;
    let roots = scene_roots(&glb);
    for node in roots {
        walk(&glb, node, Mat4::IDENTITY, &mut mesh, seat, &mut seat_max, &mut back_sum, &mut back_n)?;
    }
    if mesh.vertices.is_empty() {
        bail!("el modelo no tiene malla");
    }
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    for vertex in &mesh.vertices {
        let p = Vec3::from_array(vertex.position);
        min = min.min(p);
        max = max.max(p);
    }
    let center = Vec3::new((min.x + max.x) * 0.5, min.y, (min.z + max.z) * 0.5);
    for vertex in &mut mesh.vertices {
        let p = Vec3::from_array(vertex.position) - center;
        vertex.position = p.to_array();
    }
    let height = (max.y - min.y).max(0.01);
    let mut cushion = 0.0_f32;
    if seat {
        for vertex in &mesh.vertices {
            let y = vertex.position[1] - min.y;
            if vertex.normal[1] > 0.55 && y > height * 0.25 && y < height * 0.72 {
                cushion = cushion.max(y);
            }
        }
    }
    let seat_y = if cushion > 0.05 { cushion } else { height * 0.48 };
    let back_z = if back_n > 0.0 && back_sum < 0.0 {
        -1.0
    } else {
        1.0
    };
    Ok(Prop {
        height,
        seat_y,
        back_z,
        mesh,
    })
}

fn scene_roots(glb: &Glb) -> Vec<usize> {
    let scenes = glb.array("scenes");
    let scene = glb.json["scene"].as_u64().unwrap_or(0) as usize;
    scenes
        .get(scene)
        .and_then(|scene| scene["nodes"].as_array())
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|node| node.as_u64().map(|id| id as usize))
                .collect()
        })
        .unwrap_or_else(|| (0..glb.array("nodes").len()).collect())
}

fn walk(
    glb: &Glb,
    index: usize,
    parent: Mat4,
    mesh: &mut Mesh,
    seat: bool,
    seat_max: &mut f32,
    back_sum: &mut f32,
    back_n: &mut f32,
) -> Result<()> {
    let node = glb
        .array("nodes")
        .get(index)
        .with_context(|| format!("nodo {index}"))?;
    let world = parent * node_matrix(node);
    if let Some(mesh_index) = node["mesh"].as_u64() {
        push_mesh(glb, mesh_index as usize, world, mesh, seat, seat_max, back_sum, back_n)?;
    }
    if let Some(children) = node["children"].as_array() {
        for child in children {
            if let Some(child) = child.as_u64() {
                walk(
                    glb,
                    child as usize,
                    world,
                    mesh,
                    seat,
                    seat_max,
                    back_sum,
                    back_n,
                )?;
            }
        }
    }
    Ok(())
}

fn node_matrix(node: &Value) -> Mat4 {
    if let Some(values) = node["matrix"].as_array() {
        let mut cols = [0.0_f32; 16];
        for (slot, value) in cols.iter_mut().zip(values) {
            *slot = value.as_f64().unwrap_or(0.0) as f32;
        }
        return Mat4::from_cols_array(&cols);
    }
    let translation = vec3(node.get("translation"), Vec3::ZERO);
    let scale = vec3(node.get("scale"), Vec3::ONE);
    let rotation = node["rotation"]
        .as_array()
        .map(|q| {
            Quat::from_xyzw(
                q.first().and_then(Value::as_f64).unwrap_or(0.0) as f32,
                q.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                q.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                q.get(3).and_then(Value::as_f64).unwrap_or(1.0) as f32,
            )
        })
        .unwrap_or(Quat::IDENTITY);
    Mat4::from_scale_rotation_translation(scale, rotation, translation)
}

fn vec3(value: Option<&Value>, fallback: Vec3) -> Vec3 {
    let Some(values) = value.and_then(Value::as_array) else {
        return fallback;
    };
    Vec3::new(
        values.first().and_then(Value::as_f64).unwrap_or(fallback.x as f64) as f32,
        values.get(1).and_then(Value::as_f64).unwrap_or(fallback.y as f64) as f32,
        values.get(2).and_then(Value::as_f64).unwrap_or(fallback.z as f64) as f32,
    )
}

fn push_mesh(
    glb: &Glb,
    index: usize,
    world: Mat4,
    mesh: &mut Mesh,
    seat: bool,
    seat_max: &mut f32,
    back_sum: &mut f32,
    back_n: &mut f32,
) -> Result<()> {
    let model = glb
        .array("meshes")
        .get(index)
        .with_context(|| format!("malla {index}"))?;
    let Some(primitives) = model["primitives"].as_array() else {
        return Ok(());
    };
    let normal_matrix = world.inverse().transpose();
    for primitive in primitives {
        let position = primitive["attributes"]["POSITION"]
            .as_u64()
            .context("POSITION")? as usize;
        let positions = glb.floats(position, 3)?;
        let normals = match primitive["attributes"]["NORMAL"].as_u64() {
            Some(index) => glb.floats(index as usize, 3)?,
            None => Vec::new(),
        };
        let indices = match primitive["indices"].as_u64() {
            Some(index) => glb.uints(index as usize, 1)?,
            None => (0..positions.len() as u32 / 3).collect(),
        };
        let material = primitive["material"].as_u64().unwrap_or(u64::MAX) as usize;
        let (color, name) = material_color(glb, material);
        let cushion = seat && name.contains("carpet");
        let base = mesh.vertices.len() as u32;
        for (i, chunk) in positions.chunks_exact(3).enumerate() {
            let local = Vec3::new(chunk[0], chunk[1], chunk[2]);
            let point = world.transform_point3(local);
            let normal = if normals.len() >= (i + 1) * 3 {
                let n = Vec3::new(normals[i * 3], normals[i * 3 + 1], normals[i * 3 + 2]);
                normal_matrix.transform_vector3(n).normalize_or_zero()
            } else {
                Vec3::Y
            };
            if cushion {
                *seat_max = seat_max.max(point.y);
            }
            if point.y > 0.28 {
                *back_sum += point.z;
                *back_n += 1.0;
            }
            mesh.vertices.push(Vertex {
                position: point.to_array(),
                normal: normal.to_array(),
                uv: [0.0, 0.0],
                color,
            });
        }
        mesh.indices
            .extend(indices.into_iter().map(|index| base + index));
    }
    Ok(())
}

fn material_color(glb: &Glb, index: usize) -> ([f32; 4], String) {
    let Some(material) = glb.array("materials").get(index) else {
        return ([0.72, 0.68, 0.6, 0.45], String::new());
    };
    let name = material["name"].as_str().unwrap_or("").to_ascii_lowercase();
    let factor = material["pbrMetallicRoughness"]["baseColorFactor"]
        .as_array()
        .map(|values| {
            [
                values.first().and_then(Value::as_f64).unwrap_or(1.0) as f32,
                values.get(1).and_then(Value::as_f64).unwrap_or(1.0) as f32,
                values.get(2).and_then(Value::as_f64).unwrap_or(1.0) as f32,
                values.get(3).and_then(Value::as_f64).unwrap_or(1.0) as f32,
            ]
        })
        .unwrap_or([1.0, 1.0, 1.0, 1.0]);
    // Kenney stores display colors. The vertex path wants a linear-ish albedo
    // and a roughness in w, the same packing the table already uses.
    let roughness = if name.contains("metal") {
        0.35
    } else if name.contains("lamp") {
        0.2
    } else {
        0.55
    };
    let color = if name.contains("lamp") {
        [1.0, 0.82, 0.45, 1.35]
    } else {
        [
            factor[0] * factor[0],
            factor[1] * factor[1],
            factor[2] * factor[2],
            roughness,
        ]
    };
    (color, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lounge_chair_has_a_seat_and_a_back() {
        let chair = load(include_bytes!("../../../web/models/loungeChair.glb"), true).unwrap();
        assert!(chair.mesh.indices.len() > 30);
        assert!(chair.height > 0.3, "height {}", chair.height);
        assert!(
            chair.seat_y > 0.12 && chair.seat_y < chair.height * 0.8,
            "seat {} height {}",
            chair.seat_y,
            chair.height
        );
        assert!(chair.back_z == 1.0 || chair.back_z == -1.0);
    }
}
