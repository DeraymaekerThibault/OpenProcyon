//! Typed descriptions of two scenery tables a mod writes, for their JSON Schemas (`collision.schema.json`, `docks.schema.json`):
//! `data/collision.json` (what a scenery type collides with, `collision::Shapes`) and `data/docks.json` (the dock points of bases,
//! islands and tenders, `docking::dockable_for`). The game reads `data/docks.json` (and each ship's `docks.json`) as [`DocksDoc`];
//! like [`super::MissionDoc`], `CollisionDoc` is a description only (the game reads that file as `serde_json::Value`), so a key the
//! game starts to read must be added here too. Both files are objects keyed by scenery (or ship)
//! type; a mod's file adds or replaces whole entries (`modding::MERGED`). Every key is optional in the schema, unknown keys allowed.
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

/// One entry of `data/collision.json`: the shape a scenery type collides with. Every vector is in Bevy axes (x starboard, y up,
/// z = -forward), not the game axes of the other files, in the frame the model is drawn in. `--scenery-collision` writes `min`, `max`,
/// `vertices` and `indices` from a model; the importer also writes the retail box tree (`layers`).
#[derive(Deserialize, JsonSchema)]
pub struct CollisionDoc {
    /// The lower corner of the shape's bounds (Bevy axes); must not exceed `max`.
    pub min: Option<[f64; 3]>,
    /// The upper corner of the shape's bounds (Bevy axes).
    pub max: Option<[f64; 3]>,
    /// The triangle corners (Bevy axes), each written once. Without triangles the type collides by its bounds.
    pub vertices: Option<Vec<[f64; 3]>>,
    /// The triangles, three indices into `vertices` each.
    pub indices: Option<Vec<[u64; 3]>>,
    /// Retail: the tree of oriented boxes of each mesh layer, what ships touch land with. A type without it is touched by its triangles.
    pub layers: Option<Vec<CollisionLayerDoc>>,
    /// Retail exporter: the original's detection kind (`OBBTree`, `BoundingRenderEntity`, ...). Not read.
    pub detection: Option<String>,
    /// Retail exporter: the original's collision response kind. Not read.
    pub response: Option<String>,
}

/// One mesh layer's box tree.
#[derive(Deserialize, JsonSchema)]
pub struct CollisionLayerDoc {
    /// Where the layer sits relative to the object's origin (Bevy axes).
    pub offset: Option<[f64; 3]>,
    /// The boxes, in pre-order: node 0 is the root.
    pub nodes: Option<Vec<BoxNodeDoc>>,
}

/// One box of a layer's tree, in the layer's frame.
#[derive(Deserialize, JsonSchema)]
pub struct BoxNodeDoc {
    /// The box centre.
    pub c: Option<[f64; 3]>,
    /// The three axes of the box (normalised when read).
    pub a: Option<[[f64; 3]; 3]>,
    /// The half extents along those axes (not negative).
    pub h: Option<[f64; 3]>,
    /// The depth in the tree (root 0).
    pub l: Option<u64>,
    /// The child nodes' indices (at most two).
    pub k: Option<Vec<u64>>,
    /// Retail exporter: the triangles under this box. Not read.
    pub t: Option<Vec<Value>>,
}

/// One entry of `data/docks.json`: where ships dock at a base, an island or (by ship id) a tender.
#[derive(Deserialize, JsonSchema, Clone, Debug, Default)]
pub struct DocksDoc {
    /// The dock points. A type with none is not dockable.
    pub points: Option<Vec<DockPointDoc>>,
    /// A ship type (`Ship_...`) takes docking ships only when true; bases and islands always do.
    pub tender: Option<bool>,
}

/// One dock point.
#[derive(Deserialize, JsonSchema, Clone, Debug, Default)]
pub struct DockPointDoc {
    /// The point's name; the digits in it number the dock (`Dock_Point2` is dock 2, none is 0).
    pub label: Option<String>,
    /// Where the docked ship sits, in the object's frame, game axes (x starboard, y forward, z up).
    pub pos: Option<[f64; 3]>,
    /// The docked ship's heading, radians about the up axis; 0 faces the object's forward.
    pub yaw: Option<f64>,
    /// The model layer the point moves with, or null.
    pub layer: Option<String>,
}

/// The schema of `data/collision.json`: an object of shapes by scenery type.
pub fn collision_schema() -> Value {
    super::weapons::table_schema::<CollisionDoc>("data/collision.json")
}

/// The schema of `data/docks.json`: an object of dock entries by type.
pub fn docks_schema() -> Value {
    super::weapons::table_schema::<DocksDoc>("data/docks.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_entry_written_by_scenery_collision_and_a_dock_entry_have_no_unknown_key() {
        let collision = json!({"$schema": "x", "Rock": {"min": [0, 0, 0], "max": [1, 1, 1], "vertices": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "indices": [[0, 1, 2]],
            "detection": "OBBTree", "response": "Island", "layers": [{"offset": [0, 0, 0], "nodes": [{"c": [0, 0, 0], "a": [[1, 0, 0], [0, 1, 0], [0, 0, 1]], "h": [1, 1, 1], "l": 0, "k": [], "t": [0]}]}]}});
        assert_eq!(crate::authoring::unknown_keys(&collision_schema(), &collision), vec![]);
        let docks = json!({"Base_X": {"points": [{"label": "Dock_Point", "pos": [0, 0, 0], "yaw": 0.5, "layer": null}], "tender": false}});
        assert_eq!(crate::authoring::unknown_keys(&docks_schema(), &docks), vec![]);
        let typo: Vec<String> = crate::authoring::unknown_keys(&docks_schema(), &json!({"B": {"point": [], "tender": true}})).into_iter().map(|(p, _)| p).collect();
        assert_eq!(typo, ["B.point"]);
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn the_imported_tables_have_no_unknown_key() {
        let root = crate::authoring::base_assets().expect("imported assets");
        for (file, schema) in [("data/collision.json", collision_schema()), ("data/docks.json", docks_schema())] {
            let doc = crate::data::try_json(&root.join(file)).expect(file);
            assert_eq!(crate::authoring::unknown_keys(&schema, &doc), vec![], "{file}");
        }
    }
}
