//! [`scenery_collision`]: the `data/collision.json` entry of a scenery type made from its model, so a mod's own island, rock or base
//! blocks ships and shells without a separate tool (the importer's `tools/export_collision.py` reads only the retail files).
//!
//! What the entry holds and why it is enough (`collision.rs`): `min`/`max` and the indexed `vertices`/`indices`, in Bevy axes, in the
//! frame the model is drawn in. `Shapes::obstacle` places those triangles with the same transform `scenario::spawn` draws the scene
//! with (`scenery_transform`), and a type with no box tree (`layers`) is touched by its triangles: ships through the triangle contacts,
//! shells and the line of fire by the same triangles. So the triangles are the model's own, with every node transform of the scene
//! applied (`data::derive::read`, the reader ship models derive from), and nothing is moved. The retail entries' `detection` and
//! `response` words and the box tree are not written: nothing reads the first two, and the tree comes from the retail mesh files.
//!
//! Which meshes collide: every mesh of the model, except damaged stand-ins (`is_damage_layer`). A model may carry its own simpler
//! shape: when any mesh node's name starts with `Collision` (any case), only those meshes are used. PROVISIONAL: that naming
//! convention is this engine's, not the original's. They are still drawn; hide them in the model (or keep them under the visible
//! surface) if they should not show.

use serde_json::{Value, json};

use crate::data::derive::{self, is_damage_layer};

/// The `data/collision.json` entry for a scenery model (the bytes of its `.glb`), to store under the scenery `type`:
/// `{"min", "max", "vertices", "indices"}` in Bevy axes, four decimals, shared corners written once. An `Err` (a [`super::Finding`]
/// about no file: it has only the bytes) says why there is none: not a binary glTF, or no triangles in the meshes it would use.
pub fn scenery_collision(glb: &[u8]) -> Result<Value, super::Finding> {
    entry(glb).map_err(|e| super::failure("", e))
}

fn entry(glb: &[u8]) -> Result<Value, String> {
    let facts = derive::read(glb).ok_or("not a binary glTF (.glb) model with a scene")?;
    let own = |name: &str| name.to_ascii_lowercase().starts_with("collision");
    let chosen: Vec<&derive::Layer> = if facts.layers.iter().any(|l| own(&l.name)) {
        facts.layers.iter().filter(|l| own(&l.name)).collect()
    } else {
        facts.layers.iter().filter(|l| !is_damage_layer(&l.name)).collect()
    };
    let round = |x: f64| (x * 1e4).round() / 1e4;
    let (mut vertices, mut indices): (Vec<[f64; 3]>, Vec<[usize; 3]>) = (vec![], vec![]);
    let mut seen = std::collections::HashMap::new();
    for layer in chosen {
        for t in layer.tris.as_chunks::<9>().0 {
            let tri = [0, 1, 2].map(|k| {
                // game axes (x, y forward, z up) back to Bevy axes (x, z, -y), as the importer writes the retail entries
                let v = [round(t[3 * k]), round(t[3 * k + 2]), round(-t[3 * k + 1])].map(|c| if c == 0.0 { 0.0 } else { c });
                let key = v.map(f64::to_bits);
                *seen.entry(key).or_insert_with(|| {
                    vertices.push(v);
                    vertices.len() - 1
                })
            });
            if tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2] {
                indices.push(tri);
            }
        }
    }
    if indices.is_empty() {
        return Err("the model has no triangles to collide with".into());
    }
    let min: Vec<f64> = (0..3).map(|k| vertices.iter().map(|v| v[k]).fold(f64::MAX, f64::min)).collect();
    let max: Vec<f64> = (0..3).map(|k| vertices.iter().map(|v| v[k]).fold(f64::MIN, f64::max)).collect();
    Ok(json!({"min": min, "max": max, "vertices": vertices, "indices": indices}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::derive::tests::glb;

    /// A model of `meshes` (node name, translation in glTF axes), each one triangle (0,0,0), (2,0,0), (0,3,0) in its own frame.
    fn model(meshes: &[(&str, [f32; 3])]) -> Vec<u8> {
        let mut bin = vec![];
        for v in [[0.0f32, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 3.0, 0.0]] {
            for c in v {
                bin.extend(c.to_le_bytes());
            }
        }
        let nodes: Vec<Value> = meshes.iter().map(|(n, t)| json!({"name": n, "mesh": 0, "translation": t})).collect();
        let roots: Vec<usize> = (0..meshes.len()).collect();
        let doc = json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": roots}],
            "nodes": nodes,
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "buffers": [{"byteLength": 36}]
        });
        glb(doc, &bin)
    }

    #[test]
    fn the_triangles_are_the_models_own_in_the_frame_it_is_drawn_in() {
        let e = scenery_collision(&model(&[("Rock", [10.0, 1.0, -5.0])])).unwrap();
        // glTF axes are Bevy axes: the node's translation is applied and nothing else moves
        assert_eq!(e["vertices"], json!([[10.0, 1.0, -5.0], [12.0, 1.0, -5.0], [10.0, 4.0, -5.0]]));
        assert_eq!(e["indices"], json!([[0, 1, 2]]));
        assert_eq!((e["min"].clone(), e["max"].clone()), (json!([10.0, 1.0, -5.0]), json!([12.0, 4.0, -5.0])));
    }

    #[test]
    fn collision_meshes_win_damage_meshes_are_left_out_and_corners_are_shared() {
        let both = scenery_collision(&model(&[("Island", [0.0, 0.0, 0.0]), ("collision_low", [0.0, 0.0, 7.0])])).unwrap();
        assert_eq!(both["indices"].as_array().unwrap().len(), 1, "only the Collision mesh");
        assert_eq!(both["min"][2], 7.0);
        let damaged = scenery_collision(&model(&[("Fort", [0.0, 0.0, 0.0]), ("FortDamage_A", [0.0, 0.0, 9.0])])).unwrap();
        assert_eq!(damaged["max"][2], 0.0, "the damaged stand-in does not collide");
        let twice = scenery_collision(&model(&[("A", [0.0, 0.0, 0.0]), ("B", [0.0, 0.0, 0.0])])).unwrap();
        assert_eq!(twice["vertices"].as_array().unwrap().len(), 3, "a corner two meshes share is written once");
    }

    #[test]
    fn the_entry_loads_as_a_shape_that_ships_hit() {
        let e = scenery_collision(&model(&[("Rock", [0.0, 0.0, 0.0])])).unwrap();
        // with the editor hint `$schema`, which is no scenery type (the loader skips it; it would fail as a shape)
        let shapes = crate::collision::Shapes::from_doc(&json!({"$schema": "collision.schema.json", "Rock_Ours": e}), None);
        let tf = bevy::prelude::Transform::default();
        let obstacle = shapes.obstacle("Rock_Ours", &tf).expect("the type has a shape");
        // a ship box across the triangle's plane at z = 0 touches it; one far away does not
        let near = [bevy::prelude::Vec3::new(0.2, 0.2, -0.5), bevy::prelude::Vec3::new(0.8, 0.8, 0.5)];
        let far = [bevy::prelude::Vec3::new(50.0, 0.0, 50.0), bevy::prelude::Vec3::new(51.0, 1.0, 51.0)];
        assert!(crate::collision::in_contact(near, &tf, &obstacle));
        assert!(!crate::collision::in_contact(far, &tf, &obstacle));
    }

    #[test]
    fn a_file_that_is_no_model_or_has_no_triangles_is_an_error() {
        assert!(scenery_collision(b"not a model").is_err());
        let empty = glb(json!({"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"name": "Empty"}]}), &[]);
        assert!(scenery_collision(&empty).unwrap_err().message.contains("no triangles"));
    }
}
