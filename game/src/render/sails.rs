//! Not retail: sails of the render profile (part of render/mod.rs's look). glTF materials whose name contains one of
//! `sails.match` get a material of their own: the retail StandardMaterial (made solid with `opaque`) extended by the shader
//! `shaders/sail.wesl`, which the mod ships. The engine feeds it the profile's numbers, the sun, the sail's UV
//! stretch and its ship's speed (see `SailGlowUniform` for the contract); with `billow` the mesh is cut finer and bellies
//! out between its edges, more with speed; with `furl` each sail folds up to its top edge (the yard) while its ship is
//! ordered to All Stop, as the film's solar sails fold away. A cut sail keeps the welded shading normal across adjacent
//! triangles of one layer, the back layer facing the other way. The billow and the pleats still tilt that normal, and
//! shared edges of a layer are cut to the same count and carry one fold, so the panels cannot part along a crease. The
//! outline and the hub stay. With `fan` a Navy sail does not fold like a roller blind but
//! like a hand fan: its ribs swing in from both sides and up onto the mast while its hub slides onto the mast, so the shut sail
//! lies against it (side sails close flat), and the cloth between the ribs pleats.
//! Not retail: with `glow_strength` (or `line_width`) the bolt pattern is replaced by a thin energy line in the sail's colour
//! (a race in `colors`, else `glow`). Unset, the bolts stay as they are. Not retail: `motion` adds a slow ripple that only
//! lifts the cloth outward and eases out as it furls; unset, the fold is unchanged.
//!
//! The bellying and folding run on the GPU: the engine's vertex stage (`sail_vertex.wesl`, `sail_prepass.wesl` for depth and shadows,
//! both through `sail_fold.wesl`) moves the cut mesh from per-vertex data baked once into the mesh itself (`fold_rows`, attributes
//! `FOLD_ATTRIBUTES`), so the mesh is never rebuilt (on the CPU that cost about 1 to 1.7 ms a ship a frame). `belly`, `furled` and
//! `fanned` here are the reference the shader repeats, and give the sail's bounds.
//!
//! Batching: what differs from sail to sail is in its mesh (the fold data) and in two shared buffers indexed by the sail's row, which
//! the sail carries as its `MeshTag`: `STATE` (what moves) and `INFO` (its phase, size and pattern scale). So the sails of one retail
//! texture and one glow colour share one material and draw as one batch in every pass. With a material of their own (their fold data in it) each
//! sail was a batch of its own in the main pass and again in every shadow cascade: 2.2 ms a frame on a port with 27 ships.

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoAutoAabb;
use bevy::gltf::GltfMaterialName;
use bevy::light::NotShadowCaster;
use bevy::math::ops;
use bevy::mesh::{Indices, MeshTag, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexAttributeValues, VertexFormat};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use serde_json::Value;

use super::kit::Names;
use super::surfaces::Restyled;
use super::{Look, names, num, rgb};

/// The sail shader's asset path; the mod ships it.
pub const SHADER: &str = "shaders/sail.wesl";

/// The sails' look: which materials are sails, the glow the shader draws and the cloth's motion.
#[derive(Clone, Debug, PartialEq)]
pub struct Sails {
    /// glTF material name fragments of the sails; default `["sail"]`.
    pub matching: Names,
    /// Sails whose material name contains one of these billow but get glow colour 0 (patched pirate cloth, civilian canvas).
    pub plain: Names,
    /// Glow colour (linear); black = no glow. A race in `colors` uses that colour instead.
    pub glow: Vec3,
    /// Not retail: glow colour per ship race (the class's `race`). A race with no entry keeps `glow`. Empty unless the
    /// profile sets `colors`.
    pub colors: std::collections::HashMap<String, Vec3>,
    /// Not retail: cells from one energy crest to the next. 0 unless `wave` is set beside a `params` array; without that
    /// array `wave` stays the shader alias (`params.y`) and the shader uses its own spacing of 5.
    pub crest: f32,
    /// Not retail: additive energy on the honeycomb edge. 0 unless the profile sets `glow_strength`.
    pub glow_strength: f32,
    /// Not retail: how far each sail's energy may differ from `glow_strength`, as a share (0.25 is ±25%). 0 unless the
    /// profile sets `glow_vary`. Stable per sail, from its entity index.
    pub glow_vary: f32,
    /// Not retail: how far into a cell the energy line reaches (the centre is 0.5). 0 unless the profile sets `line_width`.
    pub line_width: f32,
    /// Not retail: travelling ripple as a share of the sail's size. 0 unless the profile sets `motion`. It only lifts the
    /// cloth outward, and it eases out as the sail furls.
    pub motion: f32,
    /// Not retail: how fast that ripple advances, in radians per second of the sail clock. 0 unless the profile sets
    /// `motion_speed`.
    pub motion_speed: f32,
    /// How fast the sail's clock runs at full speed.
    pub speed: f32,
    /// Pattern cells across the sail's longer side; the shader gets cells per UV unit, kept regular however the texture is
    /// stretched.
    pub cells: f32,
    /// Four numbers for the shader, whose meaning is the shader's (aliases `line`, `wave`, `steady`, `fill`).
    pub params: Vec4,
    /// Extra glow when the sun shines through the sail from behind.
    pub backlit: f32,
    /// Sunlight passing through the cloth (StandardMaterial diffuse_transmission).
    pub transmission: f32,
    /// How far the cloth bellies out, as a share of the sail's size; 0 = rigid as in classic.
    pub billow: f32,
    /// Solid cloth instead of retail's see-through sails (they then also cast shadows).
    pub opaque: bool,
    /// Share of a sail's height folded away while its ship is ordered to stop; 0 = never, as in classic.
    pub furl: f32,
    /// Sails that fold like a hand fan instead of a roller blind.
    pub fan: Option<Fan>,
}

/// The `fan` part of the `sails` block.
#[derive(Clone, Debug, PartialEq)]
pub struct Fan {
    /// glTF material name fragments of the sails that fan; none by default.
    pub matching: Names,
    /// Ship races (lower case) whose sails all fan (the Navy's sail materials share names with other fleets' canvas).
    pub races: Vec<String>,
    /// Ribs the cloth pleats into.
    pub pleats: f32,
    /// How far the pleats zig-zag out of the sail's plane, a share of the sail's size.
    pub depth: f32,
}

impl Fan {
    fn applies(&self, material: &GltfMaterialName, race: Option<&str>) -> bool {
        self.matching.matches(&material.0) || race.is_some_and(|r| self.races.iter().any(|x| x.eq_ignore_ascii_case(r)))
    }
}

impl Sails {
    pub fn matches(&self, name: &GltfMaterialName) -> bool {
        self.matching.matches(&name.0)
    }
    fn is_plain(&self, name: &GltfMaterialName) -> bool {
        self.plain.matches(&name.0)
    }

    /// The energy colour for a ship's race: its `colors` entry, or `glow` when the race is missing or unknown.
    fn glow_for(&self, race: Option<&str>) -> Vec3 {
        let Some(race) = race else { return self.glow };
        self.colors.iter().find(|(k, _)| k.eq_ignore_ascii_case(race)).map(|(_, c)| *c).unwrap_or(self.glow)
    }

    /// Not retail: the energy line replaces the bolt pattern. Off unless `glow_strength` or `line_width` is set.
    fn energy_on(&self) -> bool {
        self.glow_strength > 0.0 || self.line_width > 0.0
    }
}

/// The `sails` block. The shader's four numbers are `params`, or one by one `line`, `wave`, `steady` and `fill`.
pub fn parse(s: &Value) -> Option<Sails> {
    let params = match s["params"].as_array() {
        Some(a) => Vec4::from_array(std::array::from_fn(|i| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32)),
        None => Vec4::new(num(&s["line"], 0.06), num(&s["wave"], 12.0), num(&s["steady"], 0.05), num(&s["fill"], 0.25)),
    };
    s.is_object().then(|| Sails {
        matching: Names::parse_or(&s["match"], &["sail"]),
        plain: Names::parse(&s["plain"]),
        glow: rgb(&s["glow"]).unwrap_or(Vec3::ZERO),
        colors: s["colors"].as_object().into_iter().flatten().filter_map(|(k, c)| Some((k.clone(), rgb(c)?))).collect(),
        // Not retail: `wave` beside a `params` array is the crest spacing. Without that array `wave` is the shader
        // alias above, and the crest spacing stays 0 so the shader keeps its own.
        crest: if s["params"].is_array() { num(&s["wave"], 0.0).clamp(0.0, 64.0) } else { 0.0 },
        glow_strength: num(&s["glow_strength"], 0.0).clamp(0.0, 2.0),
        glow_vary: num(&s["glow_vary"], 0.0).clamp(0.0, 1.0),
        line_width: num(&s["line_width"], 0.0).clamp(0.0, 0.2),
        motion: num(&s["motion"], 0.0).clamp(0.0, 0.15),
        motion_speed: num(&s["motion_speed"], 0.0).clamp(0.0, 12.0),
        speed: num(&s["speed"], 0.6),
        cells: num(&s["cells"], 16.0),
        params,
        backlit: num(&s["backlit"], 1.5),
        transmission: num(&s["transmission"], 0.0),
        billow: num(&s["billow"], 0.0),
        opaque: s["opaque"].as_bool().unwrap_or(false),
        furl: num(&s["furl"], 0.0).clamp(0.0, 1.0),
        fan: s["fan"].is_object().then(|| Fan {
            matching: Names::parse(&s["fan"]["match"]),
            races: names(&s["fan"]["races"], &["navy"]),
            pleats: num(&s["fan"]["pleats"], 6.0).clamp(1.0, 24.0),
            depth: num(&s["fan"]["depth"], 0.02).clamp(0.0, 0.2),
        }),
    })
}

/// The engine's vertex stages of a sail (they move the mesh the engine cut; the mod's shader only draws the cloth).
const VERTEX_SHADER: &str = "embedded://openprocyon/render/sail_vertex.wesl";
const PREPASS_SHADER: &str = "embedded://openprocyon/render/sail_prepass.wesl";

pub fn plugin(app: &mut App, look: &Look) {
    if look.sails.is_some() {
        bevy::shader::load_shader_library!(app, "sail_fold.wesl");
        bevy::asset::embedded_asset!(app, "sail_vertex.wesl");
        bevy::asset::embedded_asset!(app, "sail_prepass.wesl");
        app.add_plugins(MaterialPlugin::<SailMaterial>::default())
            .add_systems(Startup, make_state)
            .add_systems(Update, (sails, sail_motion, super::surfaces::cloaked::<SailMaterial>).chain());
    }
}

/// What moves on a sail, for every sail at once: one row each (x the ship's smoothed share of full speed 0..1, y the sail's
/// clock in seconds, running faster with speed, z how far the cloth bellies in mesh units, eased out while folding, w how far it
/// is folded, 0 open .. `furl`), bound at `@binding(102)` of every sail material; the sail's row is its `MeshTag`.
/// Written once a frame at a fixed size (so Bevy rewrites it in place), which leaves the sail materials untouched after they are
/// made: a material that changes is prepared again by Bevy, and doing that for every sail every frame cost 4.6 ms on a busy port.
pub const STATE: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("2d9a6c1f-3b58-4e7a-8c21-7f4e0a9b6d35");

/// Rows in `STATE`.
// Rows are handed out round-robin, so sails share a row only once more than this many are alive at once; give a
// despawned sail's row back if a battle ever gets there.
const MAX_SAILS: usize = 1024;

/// What stays the same on a sail, two rows a sail (row `2 r` and `2 r + 1` for the sail of row `r`), bound at `@binding(103)`:
/// (phase in radians, size in mesh units, 1 when the mesh carries fold data, Not retail: this sail's energy strength, else 0),
/// (pattern cells per UV unit along u and v, pleats,
/// pleat depth in mesh units). Written when a sail is made, at a fixed size like `STATE`.
pub const INFO: Handle<ShaderBuffer> = bevy::asset::uuid_handle!("8b1f4c2e-6d3a-4f59-9e70-2c5a8d1b7e46");

fn make_state(mut buffers: ResMut<Assets<ShaderBuffer>>) {
    let _ = buffers.insert(&STATE, ShaderBuffer::new(vec![Vec4::ZERO; MAX_SAILS], default()));
    let _ = buffers.insert(&INFO, ShaderBuffer::new(vec![Vec4::ZERO; 2 * MAX_SAILS], default()));
}

/// The per-sail numbers `INFO` holds for a sail.
fn info(phase: f32, cut: Option<&Billow>, cells: Vec2, strength: f32) -> [Vec4; 2] {
    let (size, data, pleats, depth) = cut.map_or((0.0, 0.0, 0.0, 0.0), |b| (b.size, 1.0, b.pleats, b.depth * b.size));
    [Vec4::new(phase, size, data, strength), Vec4::new(cells.x, cells.y, pleats, depth)]
}

/// Bits of a glow colour, so sails of one texture and one colour still share a material.
fn color_key(c: Vec3) -> [u32; 3] {
    [c.x.to_bits(), c.y.to_bits(), c.z.to_bits()]
}

/// Not retail: this sail's energy strength. `glow_vary` 0 is `glow_strength` on every sail. A positive vary shifts each sail
/// by up to that share, from a stable hash of its entity index.
fn glow_strength_for(s: &Sails, index: u32) -> f32 {
    let signed = (index as f32 * 0.754_877_7).fract() * 2.0 - 1.0;
    (s.glow_strength * (1.0 + s.glow_vary * signed)).max(0.0)
}

/// What the sail shader gets at `@group(MATERIAL_BIND_GROUP) @binding(100)`, besides the StandardMaterial bindings: the same for
/// every sail of a texture. The sail's own numbers are in `INFO` and `STATE`, at its row (`mesh_functions::get_tag`).
#[derive(Clone, Copy, Default, Debug, ShaderType)]
pub struct SailGlowUniform {
    /// rgb: `glow` (0 for a plain sail)
    pub color: Vec4,
    /// the profile's four `params`
    pub params: Vec4,
    /// w: `backlit` (the sun's direction is the frame data's)
    pub sun: Vec4,
    /// Not retail: x `line_width` (0 = no energy line), y cells from one crest to the next (0 = the shader's 5).
    /// z: the profile's `furl` (a gathered sail fades the line against it; the ripple eases out against it too).
    /// w: 1 when the energy line replaces the bolts.
    pub energy: Vec4,
    /// Not retail: x `motion` as a share of the sail's size (0 = no ripple), y `motion_speed`. zw unused.
    pub ripple: Vec4,
}

/// The sail extension; see `SailGlowUniform`. A cut sail's mesh (`billow` or `furl` on) also carries `uv_b`, the cloth from where
/// its light gathers: x 0 at a fan's hub .. 1 at its rim, else 0 along the sail's bottom edge .. 1 at its top; y 0..1 across (a
/// fan's span, else the sail's width).
#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct SailGlow {
    #[uniform(100)]
    pub u: SailGlowUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
    /// Every sail's moving numbers (`STATE`) at `@binding(102)`.
    #[storage(102, read_only)]
    pub state: Handle<ShaderBuffer>,
    /// Every sail's fixed numbers (`INFO`) at `@binding(103)`.
    #[storage(103, read_only)]
    pub info: Handle<ShaderBuffer>,
}

impl MaterialExtension for SailGlow {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn vertex_shader() -> ShaderRef {
        VERTEX_SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        PREPASS_SHADER.into()
    }
    /// The fold data rides in the sail's vertex buffer next to Bevy's attributes, at `FOLD_LOCATION` and on, in every pass.
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let rows: Vec<_> = FOLD_ATTRIBUTES.iter().zip(FOLD_LOCATION..).map(|(a, at)| a.at_shader_location(at)).collect();
        let fold = layout.0.get_layout(&rows)?;
        if let Some(buffer) = descriptor.vertex.buffers.first_mut() {
            buffer.attributes.extend(fold.attributes);
        }
        Ok(())
    }
}

pub type SailMaterial = ExtendedMaterial<StandardMaterial, SailGlow>;

/// One sail mesh (with a material of its own) and the ship whose speed drives its glow and billowing.
#[derive(Component)]
struct Sail {
    ship: Option<Entity>,
    /// Smoothed share of the ship's full speed.
    wind: f32,
    clock: f32,
    /// Its row in `STATE`.
    row: usize,
    /// 0 = set, 1 = furled (eased in `fold`).
    furl: f32,
    /// The cut sail's size, pleats and pleat depth (shares of the size); size 0 = not cut, drawn as it is.
    size: f32,
    pleats: f32,
    depth: f32,
}

impl Sail {
    /// The vertex stage's `fold` numbers now: the bulge eased out as the sail folds and how far it is folded (both go to the
    /// sail's `STATE` row), then the pleats and their depth (the uniform's, set once).
    fn fold(&self, s: &Sails) -> Vec4 {
        let f = self.furl * self.furl * (3.0 - 2.0 * self.furl); // smoothstep
        Vec4::new(s.billow * self.size * (1.0 - f), s.furl * f, self.pleats, self.depth * self.size)
    }
}

/// A sail cut into a finer mesh of its own, with the rest shape it bellies out from and folds up from.
struct Billow {
    rest: Vec<Vec3>,
    normal: Vec<Vec3>,
    /// 0 at the sail's edges (held by yards and lines), 1 in its middle.
    pin: Vec<f32>,
    /// Height (mesh up, +Y) of the top edge of the sail each vertex belongs to; one mesh holds several sails.
    top: Vec<f32>,
    size: f32,
    /// For a fan sail, each vertex's place in its fan (None where the sail is too small to have one); empty otherwise.
    fan: Vec<Option<FanPoint>>,
    pleats: f32,
    depth: f32,
    /// For each vertex, the vertex it moves exactly as: itself, or the same place on its twin triangle in the layer facing the
    /// way the sail bellies (`subdivide`).
    leader: Vec<usize>,
    /// The cut cloth's triangles (vertex indices over all its parts).
    tris: Vec<[usize; 3]>,
    /// Each part's vertices (the cut meshes `subdivide` returns, in order).
    parts: Vec<std::ops::Range<usize>>,
}

/// One vertex of a fan sail: where it sits about the fan's pivot, in the sail's plane.
#[derive(Clone, Copy, Debug)]
struct FanPoint {
    pivot: Vec3,
    /// The sail's normal (the pleats zig-zag along it).
    n: Vec3,
    /// This point's place across the fan's span (0..1), for the pleats.
    span: f32,
    /// This radius over the sail's longest rib (pleats are deepest at the rim).
    rim: f32,
    /// The point from the pivot at rest.
    rest: Vec3,
    /// The turn that swings it, about the pivot, onto the line the fan closes onto (the mast, or the spar's line).
    shut: Quat,
    /// Where the pivot goes when the fan is shut, from where it is (onto the mast).
    to_mast: Vec3,
}

/// Materials named like retail sail textures ("sail.tga", "square sails orange.tga") become sail materials, one per retail
/// material (and plain or glowing), shared by every sail that wears it; each sail follows its own ship's speed through its row
/// (`MeshTag`). The sail meshes of one model node that are layers of one cloth (`layer_groups`:
/// the emblem on one, the plain cloth behind it on another) are cut together and share their motion, so they move as one.
pub(super) fn sails(
    mut commands: Commands,
    look: Res<Look>,
    new: Query<(Entity, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>, &Mesh3d), (Added<MeshMaterial3d<StandardMaterial>>, Without<Restyled<SailMaterial>>)>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    siblings: Query<(&Mesh3d, &GltfMaterialName)>,
    ships: Query<&crate::Ship>,
    lib: Option<Res<crate::combat::Library>>,
    standard: Res<Assets<StandardMaterial>>,
    mut sail_mats: ResMut<Assets<SailMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut next_row: Local<usize>,
    mut shared: Local<std::collections::HashMap<(AssetId<StandardMaterial>, bool, [u32; 3]), Handle<SailMaterial>>>,
) {
    let Some(s) = &look.sails else { return };
    // the new sail meshes by model node
    let mut nodes: Vec<(Option<Entity>, Vec<(Entity, &GltfMaterialName, Handle<StandardMaterial>, Handle<Mesh>)>)> = vec![];
    for (e, name, mat, mesh) in &new {
        if !s.matches(name) || !standard.contains(&mat.0) {
            continue;
        }
        let node = parents.get(e).ok().map(|p| p.parent());
        let item = (e, name, mat.0.clone(), mesh.0.clone());
        match nodes.iter_mut().find(|n| n.0.is_some() && n.0 == node) {
            Some(n) => n.1.push(item),
            None => nodes.push((node, vec![item])),
        }
    }
    for (node, items) in nodes {
        let ship = parents.iter_ancestors(items[0].0).find(|a| ships.contains(*a));
        // a ship that starts stopped starts with its sails folded
        let furl = ship.and_then(|e| ships.get(e).ok()).map_or(0.0, |sh| f32::from(u8::from(sh.ordered() == 0.0)));
        let race = ship.and_then(|e| ships.get(e).ok()).and_then(|sh| lib.as_ref().map(|l| l.classes[sh.class].race.as_str()));
        // the mast the fans fold onto: the centre-line geometry of the other parts of this sail's model node
        let fans = items.iter().any(|i| s.fan.as_ref().is_some_and(|f| f.applies(i.1, race)));
        let mast: Vec<Vec3> = match (fans, node) {
            (true, Some(parent)) => children
                .get(parent)
                .into_iter()
                .flat_map(|c| c.iter())
                .filter_map(|c| siblings.get(c).ok())
                .filter(|(_, n)| !s.matches(n))
                .filter_map(|(m, _)| meshes.get(&m.0))
                .flat_map(|m| match m.attribute(Mesh::ATTRIBUTE_POSITION) {
                    Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|&q| Vec3::from(q)).filter(|q| q.x.abs() < MAST_HALF_WIDTH).collect(),
                    _ => vec![],
                })
                .collect(),
            _ => vec![],
        };
        let groups = {
            let all: Vec<Option<&Mesh>> = items.iter().map(|i| meshes.get(&i.3)).collect();
            let found: Vec<usize> = (0..items.len()).filter(|&k| all[k].is_some()).collect();
            let mut groups: Vec<Vec<usize>> =
                layer_groups(&found.iter().map(|&k| all[k].unwrap()).collect::<Vec<_>>()).into_iter().map(|g| g.into_iter().map(|k| found[k]).collect()).collect();
            groups.extend((0..items.len()).filter(|k| all[*k].is_none()).map(|k| vec![k]));
            groups
        };
        for group in groups {
            let parts: Vec<_> = group.iter().map(|&k| &items[k]).collect();
            // one row and phase for the layers of a cloth, so they breathe and fold together
            let phase = (parts[0].0.index().index() as f32 * 0.618).fract() * std::f32::consts::TAU;
            let strength = glow_strength_for(s, parts[0].0.index().index());
            let row = *next_row;
            *next_row = (row + 1) % MAX_SAILS;
            let fan = s.fan.as_ref().filter(|f| parts.iter().any(|p| f.applies(p.1, race)));
            let cut = if s.billow > 0.0 || s.furl > 0.0 || s.motion > 0.0 {
                let found: Option<Vec<&Mesh>> = parts.iter().map(|p| meshes.get(&p.3)).collect();
                found.and_then(|m| subdivide(&m, fan, &mast))
            } else {
                None
            };
            // the fold data rides in the cut meshes, made once. Edge copies share a gradient too, so the
            // tilt does not draw a line where the panels meet.
            let rows = cut.as_ref().map(|(_, b)| {
                let mut rows = fold_rows(b);
                weld_fold_edges(&mut rows, b);
                rows
            });
            for (k, (e, name, mat, mesh)) in parts.iter().enumerate() {
                let Some(base) = standard.get(mat) else { continue };
                let span = meshes.get(mesh).and_then(uv_world_scale).unwrap_or(Vec2::ONE);
                let cells = span / span.max_element().max(1e-6) * s.cells;
                let plain = s.is_plain(name);
                let tint = if plain { Vec3::ZERO } else { s.glow_for(race) };
                let handle = shared
                    .entry((mat.id(), plain, color_key(tint)))
                    .or_insert_with(|| {
                        let mut base = StandardMaterial { diffuse_transmission: s.transmission, reflectance: 0.25, ..base.clone() };
                        base.perceptual_roughness = base.perceptual_roughness.max(0.7);
                        if s.opaque {
                            base.alpha_mode = AlphaMode::Opaque;
                            base.base_color = base.base_color.with_alpha(1.0);
                        }
                        let u = SailGlowUniform {
                            color: tint.extend(0.0),
                            params: s.params,
                            sun: Vec4::new(0.0, 0.0, 0.0, s.backlit),
                            energy: Vec4::new(s.line_width, s.crest, s.furl, if s.energy_on() { 1.0 } else { 0.0 }),
                            ripple: Vec4::new(s.motion, s.motion_speed, 0.0, 0.0),
                        };
                        sail_mats.add(SailMaterial { base, extension: SailGlow { u, frame: default(), state: STATE, info: INFO } })
                    })
                    .clone();
                let b = cut.as_ref().map(|(_, b)| b);
                if let Some(mut table) = buffers.get_mut(&INFO)
                    && let Some(r) = table.cast_slice_mut::<Vec4>()
                {
                    [r[2 * row], r[2 * row + 1]] = info(phase, b, cells, strength);
                }
                let mut sail = Sail { ship, wind: 0.0, clock: 0.0, row, furl, size: 0.0, pleats: 0.0, depth: 0.0 };
                if let Some(b) = b {
                    (sail.size, sail.pleats, sail.depth) = (b.size, b.pleats, b.depth);
                }
                let restyled = Restyled { original: mat.clone(), styled: handle.clone(), ship };
                let mut entity = super::kit::swap::<StandardMaterial, _>(&mut commands, *e, handle);
                entity.try_insert((restyled, MeshTag::new(row as u32)));
                if !s.opaque {
                    entity.try_insert(NotShadowCaster);
                }
                match (&cut, &rows) {
                    (Some((m, b)), Some(rows)) => {
                        let mut fine = m[k].clone();
                        // the welded normals, the back layer turned around. The fold rows keep the
                        // belly direction, one way for both layers. The bounds hold the sail open, bellied and shut, so culling
                        // never cuts it off
                        shade_normals(&mut fine, &b.leader, b.parts[k].clone());
                        add_fold(&mut fine, &rows[b.parts[k].clone()]);
                        entity.try_insert((Mesh3d(meshes.add(fine)), fold_bounds(b, s), NoAutoAabb));
                    }
                    // an uncut sail is drawn as it is, but its mesh still carries (empty) fold data for the shared pipeline
                    _ => {
                        if let Some(mut whole) = meshes.get(mesh).cloned() {
                            let n = whole.count_vertices();
                            add_fold(&mut whole, &vec![[Vec4::ZERO; FOLD_ROWS]; n]);
                            entity.try_insert(Mesh3d(meshes.add(whole)));
                        }
                    }
                }
                entity.try_insert(sail);
            }
        }
    }
}

/// Shading normals of one cut part. Keep the welded normals `subdivide` stored (one value where adjacent retail triangles
/// of a layer meet) and turn the back layer to face the other way: its vertices follow the layer that faces the way the sail
/// bellies (`leader`), and the cloth is one-sided. Positions stay as they are. The fold rows are separate and still carry the
/// belly direction, one way for both layers; `sail_fold.wesl`'s `tilted` then bends this shading normal for the billow and the
/// pleats.
fn shade_normals(mesh: &mut Mesh, leader: &[usize], part: std::ops::Range<usize>) {
    let Some(VertexAttributeValues::Float32x3(nor)) = mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL) else { return };
    for (i, n) in nor.iter_mut().enumerate() {
        let v = part.start + i;
        if leader[v] != v {
            *n = n.map(|c| -c);
        }
    }
}

/// Rows of fold data a vertex carries (`SailFoldIn` in sail_fold.wesl).
const FOLD_ROWS: usize = 8;
/// The first shader location of the fold rows; Bevy's own vertex inputs end below it in the main pass and the prepass.
const FOLD_LOCATION: u32 = 8;
/// The fold rows as mesh attributes (`fold_rows`), one Float32x4 a row.
pub const FOLD_ATTRIBUTES: [MeshVertexAttribute; FOLD_ROWS] = [
    MeshVertexAttribute::new("Sail_Fold_0", 0x5A11_F000, VertexFormat::Float32x4),
    MeshVertexAttribute::new("Sail_Fold_1", 0x5A11_F001, VertexFormat::Float32x4),
    MeshVertexAttribute::new("Sail_Fold_2", 0x5A11_F002, VertexFormat::Float32x4),
    MeshVertexAttribute::new("Sail_Fold_3", 0x5A11_F003, VertexFormat::Float32x4),
    MeshVertexAttribute::new("Sail_Fold_4", 0x5A11_F004, VertexFormat::Float32x4),
    MeshVertexAttribute::new("Sail_Fold_5", 0x5A11_F005, VertexFormat::Float32x4),
    MeshVertexAttribute::new("Sail_Fold_6", 0x5A11_F006, VertexFormat::Float32x4),
    MeshVertexAttribute::new("Sail_Fold_7", 0x5A11_F007, VertexFormat::Float32x4),
];

/// Puts each vertex's fold rows on the mesh as `FOLD_ATTRIBUTES`.
fn add_fold(mesh: &mut Mesh, rows: &[[Vec4; FOLD_ROWS]]) {
    for (k, attribute) in FOLD_ATTRIBUTES.iter().enumerate() {
        mesh.insert_attribute(*attribute, rows.iter().map(|r| r[k].to_array()).collect::<Vec<[f32; 4]>>());
    }
}

/// The gradient of a scalar over each vertex's triangles (area-weighted), in mesh units: how fast `f` changes along the surface.
/// Triangles with a vertex `f` has no value for are left out.
fn gradients(pos: &[Vec3], tris: &[[usize; 3]], f: impl Fn(usize) -> Option<f32>) -> Vec<Vec3> {
    let (mut sum, mut weight) = (vec![Vec3::ZERO; pos.len()], vec![0.0f32; pos.len()]);
    for &[a, b, c] in tris {
        let (Some(fa), Some(fb), Some(fc)) = (f(a), f(b), f(c)) else { continue };
        let (e1, e2) = (pos[b] - pos[a], pos[c] - pos[a]);
        let n = e1.cross(e2);
        let n2 = n.length_squared();
        if n2 < 1e-12 {
            continue;
        }
        // in the triangle's plane, grad . e1 = fb - fa and grad . e2 = fc - fa
        let g = ((fb - fa) * e2.cross(n) + (fc - fa) * n.cross(e1)) / n2;
        let area = n2.sqrt();
        for i in [a, b, c] {
            sum[i] += g * area;
            weight[i] += area;
        }
    }
    sum.iter().zip(&weight).map(|(g, w)| if *w > 0.0 { *g / *w } else { Vec3::ZERO }).collect()
}

/// What the vertex stage reads to belly and fold the cut sail, `FOLD_ROWS` rows a vertex over all the cut's parts in turn (part
/// `k`'s vertices are `b.parts[k]`): (pin, top, span, rim), (gradient of pin, 1 for a fan point), (gradient of span, 0), the turn
/// that swings a fan point shut (`FanPoint::shut`), the direction the cloth bellies along, then for a fan point its fan's pivot,
/// plane normal and where the pivot goes when shut. A twin gets its leader's rows, so both layers of the cloth move as one.
fn fold_rows(b: &Billow) -> Vec<[Vec4; FOLD_ROWS]> {
    let point = |i: usize| b.fan.get(i).copied().flatten();
    let pin = gradients(&b.rest, &b.tris, |i| Some(b.pin[i]));
    let span = gradients(&b.rest, &b.tris, |i| point(i).map(|p| p.span));
    b.leader
        .iter()
        .map(|&i| {
            let p = point(i);
            [
                Vec4::new(b.pin[i], b.top[i], p.map_or(0.0, |p| p.span), p.map_or(0.0, |p| p.rim)),
                pin[i].extend(if p.is_some() { 1.0 } else { 0.0 }),
                span[i].extend(0.0),
                Vec4::from(p.map_or(Quat::IDENTITY, |p| p.shut)),
                b.normal[i].extend(0.0),
                p.map_or(Vec4::ZERO, |p| p.pivot.extend(0.0)),
                p.map_or(Vec4::ZERO, |p| p.n.extend(0.0)),
                p.map_or(Vec4::ZERO, |p| p.to_mast.extend(0.0)),
            ]
        })
        .collect()
}

/// Bounds holding the sail in every shape it takes: at rest, bellied out as far as it goes either way, and shut.
fn fold_bounds(b: &Billow, s: &Sails) -> Aabb {
    let bulge = s.billow * b.size * BELLY_MAX;
    // Not retail: the ripple only lifts outward, so only that side grows. With `motion` 0, `outward` is `bulge`.
    let outward = bulge + s.motion * b.size;
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for i in 0..b.rest.len() {
        let shut = match b.fan.get(i).copied().flatten() {
            Some(p) => fanned(&p, s.furl, b.pleats, b.depth * b.size),
            None => furled(b.rest[i], b.top[i], s.furl),
        };
        for q in [b.rest[i] + b.normal[i] * outward, b.rest[i] - b.normal[i] * bulge, shut] {
            (lo, hi) = (lo.min(q), hi.max(q));
        }
    }
    Aabb::from_min_max(lo, hi)
}

/// The mesh's triangles as vertex index triples.
fn triangles(mesh: &Mesh, vertices: usize) -> Vec<[usize; 3]> {
    match mesh.indices() {
        Some(i) => i.iter().collect::<Vec<_>>().as_chunks::<3>().0.to_vec(),
        None => (0..vertices / 3).map(|t| [3 * t, 3 * t + 1, 3 * t + 2]).collect(),
    }
}

/// World length per UV unit along u and along v over the mesh (area-weighted from each triangle's UV mapping), so the
/// shader's pattern keeps square-ish cells of one size however the sail's texture is stretched.
fn uv_world_scale(mesh: &Mesh) -> Option<Vec2> {
    let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { return None };
    let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else { return None };
    let (mut sum, mut weight) = (Vec2::ZERO, 0.0);
    for [a, b, c] in triangles(mesh, pos.len()) {
        let (e1, e2) = (Vec3::from(pos[b]) - Vec3::from(pos[a]), Vec3::from(pos[c]) - Vec3::from(pos[a]));
        let (d1, d2) = (Vec2::from(uv[b]) - Vec2::from(uv[a]), Vec2::from(uv[c]) - Vec2::from(uv[a]));
        let det = d1.x * d2.y - d2.x * d1.y;
        let area = e1.cross(e2).length();
        if det.abs() < 1e-8 || area < 1e-8 {
            continue;
        }
        // position derivatives along u and v
        let du = (e1 * d2.y - e2 * d1.y) / det;
        let dv = (e2 * d1.x - e1 * d2.x) / det;
        sum += Vec2::new(du.length(), dv.length()) * area;
        weight += area;
    }
    (weight > 0.0).then(|| sum / weight)
}

/// A position rounded to a thousandth of a mesh unit: the vertices of two layers of cloth meet at one.
fn spot(p: [f32; 3]) -> [i64; 3] {
    p.map(|c| (c * 1000.0).round() as i64)
}

/// A triangle's corners as `spot`s, sorted: the same for a triangle and its twin on the other layer.
fn corners(pos: &[[f32; 3]], t: &[usize; 3]) -> [[i64; 3]; 3] {
    let mut k = t.map(|i| spot(pos[i]));
    k.sort();
    k
}

/// The sail meshes of one model node that are layers of the same cloth, as groups of indices into `meshes`: meshes sharing a
/// triangle (the same corners, any winding). The Procyon and pirate sails carry their emblem on one mesh and the plain cloth on
/// its back in another; they must be cut and folded together (`subdivide`) or the two layers part as the cloth moves.
fn layer_groups(meshes: &[&Mesh]) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..meshes.len()).collect();
    let mut seen: std::collections::HashMap<[[i64; 3]; 3], usize> = std::collections::HashMap::new();
    for (k, m) in meshes.iter().enumerate() {
        let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { continue };
        for t in triangles(m, pos.len()) {
            let first = *seen.entry(corners(pos, &t)).or_insert(k);
            join(&mut parent, k, first);
        }
    }
    let mut groups: Vec<(usize, Vec<usize>)> = vec![];
    for k in 0..meshes.len() {
        let r = root(&mut parent, k);
        match groups.iter_mut().find(|g| g.0 == r) {
            Some(g) => g.1.push(k),
            None => groups.push((r, vec![k])),
        }
    }
    groups.into_iter().map(|g| g.1).collect()
}

/// Sail meshes (the layers of one cloth, `layer_groups`) cut so no triangle edge is longer than about a 14th of the cloth,
/// keeping position, normal and UV: a cut mesh for each, and the fold data of them all. Every cloth triangle has a twin at the
/// same place wound the other way (the cloth's other side, in the same mesh or another); a twin moves exactly as its leader on
/// the side the sail bellies to does (`Billow::leader`), so the layers stay together however the cloth bellies and folds. A
/// triangle with no twin gets a reversed copy, so the one-sided sail (`sail_sides.rs`) has no holes from behind.
///
/// Triangles that share an edge are cut to the same count, and the copies of that edge take one position, pin and facing, so
/// the panels cannot part along a crease. A coarser neighbour would leave a T-junction, and a UV seam would give the two copies
/// different pins, so the billow (`sail_fold.wesl`) would pull them apart. The outline and the hub stay. The shading normals
/// stay welded across a layer; `shade_normals` turns the back layer around.
fn subdivide(parts: &[&Mesh], fan: Option<&Fan>, mast: &[Vec3]) -> Option<(Vec<Mesh>, Billow)> {
    let (mut pos, mut nor, mut uv, mut own): (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<Vec<[usize; 3]>>) = (vec![], vec![], vec![], vec![]);
    for m in parts {
        let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { return None };
        let Some(VertexAttributeValues::Float32x3(n)) = m.attribute(Mesh::ATTRIBUTE_NORMAL) else { return None };
        let Some(VertexAttributeValues::Float32x2(t)) = m.attribute(Mesh::ATTRIBUTE_UV_0) else { return None };
        let base = pos.len();
        own.push(triangles(m, p.len()).into_iter().map(|t| t.map(|i| i + base)).collect());
        pos.extend_from_slice(p);
        nor.extend_from_slice(n);
        uv.extend_from_slice(t);
    }
    // each part's triangles, then a reversed copy of each that has no twin
    let mut count: std::collections::HashMap<[[i64; 3]; 3], usize> = std::collections::HashMap::new();
    for t in own.iter().flatten() {
        *count.entry(corners(&pos, t)).or_default() += 1;
    }
    let (mut tris, mut part_of) = (vec![], vec![]);
    for (k, own) in own.iter().enumerate() {
        let reversed: Vec<[usize; 3]> = own.iter().filter(|t| count[&corners(&pos, t)] == 1).map(|&[a, b, c]| [a, c, b]).collect();
        part_of.extend(std::iter::repeat_n(k, own.len() + reversed.len()));
        tris.extend(own.iter().copied().chain(reversed));
    }
    let used: Vec<usize> = tris.iter().flatten().copied().collect();
    if used.is_empty() {
        return None;
    }
    let p = |i: usize| Vec3::from(pos[i]);
    let (lo, hi) = used.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &i| (lo.min(p(i)), hi.max(p(i))));
    let size = (hi - lo).length().max(1e-3);
    let sail = sail_of(&pos, &tris);
    // the way each sail bellies, the same for both its layers: its plane's normal (whichever way each triangle faces) turned
    // forward (mesh -Z), or for a sail standing fore and aft away from the centre line. Engine choice, not the original's.
    let face = |t: &[usize; 3]| (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
    let mut side: std::collections::HashMap<usize, (Vec3, f32)> = std::collections::HashMap::new();
    for t in &tris {
        let (g, e) = (face(t), side.entry(sail[t[0]]).or_insert((Vec3::ZERO, 0.0)));
        e.0 += if g.dot(e.0) < 0.0 { -g } else { g };
        e.1 += t.iter().map(|&i| p(i).x).sum::<f32>();
    }
    let side: std::collections::HashMap<usize, Vec3> = side
        .into_iter()
        .map(|(k, (n, x))| {
            let n = n.normalize_or_zero();
            let out = if n.z.abs() >= 0.25 { -n.z } else { n.x * x };
            (k, if out < 0.0 { -n } else { n })
        })
        .collect();
    let outward = |t: usize| face(&tris[t]).dot(side[&sail[tris[t][0]]]) >= 0.0;
    // the way the cloth bellies at each place: the facing of the triangles meeting there (area-weighted), turned the way its sail
    // bellies; one value at a place, for both layers and every wedge of a fan (the retail normals of the Navy fans' wedges disagree
    // where the wedges meet, and the cloth would tear there)
    let mut facing: std::collections::HashMap<[i64; 3], Vec3> = std::collections::HashMap::new();
    for t in &tris {
        let (g, out) = (face(t), side[&sail[t[0]]]);
        for &i in t {
            *facing.entry(spot(pos[i])).or_default() += if g.dot(out) < 0.0 { -g } else { g };
        }
    }
    let facing = |i: usize| facing[&spot(pos[i])].normalize_or_zero();
    // each triangle's leader: of those with its corners, the first facing the way its sail bellies, so the leaders make up one
    // whole layer; and for each of its corners, which of the leader's it is
    let mut first: std::collections::HashMap<[[i64; 3]; 3], usize> = std::collections::HashMap::new();
    for (t, tri) in tris.iter().enumerate() {
        let k = corners(&pos, tri);
        match first.get(&k) {
            Some(&l) if outward(l) || !outward(t) => {}
            _ => _ = first.insert(k, t),
        }
    }
    let lead: Vec<Option<(usize, [usize; 3])>> = tris
        .iter()
        .enumerate()
        .map(|(t, tri)| {
            let k = corners(&pos, tri);
            let l = first[&k];
            if l == t || k[0] == k[1] || k[1] == k[2] {
                return None;
            }
            Some((l, tri.map(|i| tris[l].iter().position(|&j| spot(pos[j]) == spot(pos[i])).unwrap_or(0))))
        })
        .collect();
    // each part's UV rectangle (the parts carry different art)
    let mut rect = vec![(Vec2::MAX, Vec2::MIN); parts.len()];
    for (t, tri) in tris.iter().enumerate() {
        let r = &mut rect[part_of[t]];
        for &i in tri {
            *r = (r.0.min(Vec2::from(uv[i])), r.1.max(Vec2::from(uv[i])));
        }
    }
    let mut top = vec![f32::MIN; pos.len()];
    for &i in &used {
        top[sail[i]] = top[sail[i]].max(p(i).y);
    }
    // each triangle's cut (rows of its patch) and its patch's first vertex
    let mut cuts: Vec<usize> = tris
        .iter()
        .map(|&[a, b, c]| {
            let edge = p(a).distance(p(b)).max(p(b).distance(p(c))).max(p(c).distance(p(a)));
            ((edge / (size / 14.0)).ceil() as usize).clamp(1, 12)
        })
        .collect();
    match_edge_cuts(&mut cuts, &tris, &pos);
    let firsts: Vec<usize> = cuts.iter().scan(0, |next, &n| Some(std::mem::replace(next, *next + (n + 1) * (n + 2) / 2))).collect();
    // row i from corner a toward b, column j toward c
    let at = |first: usize, n: usize, i: usize, j: usize| patch_at(first, n, i, j);
    let (mut out_p, mut out_n, mut out_uv, mut pin, mut idx, mut out_top, mut out_sail) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    // where each vertex's leader is, and where each part's vertices and indices start
    let (mut leader, mut starts): (Vec<usize>, Vec<(usize, usize)>) = (vec![], vec![]);
    for (t, &[a, b, c]) in tris.iter().enumerate() {
        while starts.len() <= part_of[t] {
            starts.push((out_p.len(), idx.len()));
        }
        let (n, first) = (cuts[t], firsts[t]);
        let twin = lead[t].filter(|(l, _)| cuts[*l] == n);
        let (ulo, uhi) = rect[part_of[t]];
        let uspan = (uhi - ulo).max(Vec2::splat(1e-3));
        for i in 0..=n {
            for j in 0..=n - i {
                // the leader's vertex at this place: this one's share of each corner, given to the leader's same corner
                leader.push(twin.map_or(out_p.len(), |(l, perm)| {
                    let mut share = [0; 3];
                    for (k, w) in [n - i - j, i, j].into_iter().enumerate() {
                        share[perm[k]] = w;
                    }
                    at(firsts[l], n, share[1], share[2])
                }));
                let (wb, wc) = (i as f32 / n as f32, j as f32 / n as f32);
                let wa = 1.0 - wb - wc;
                out_p.push(p(a) * wa + p(b) * wb + p(c) * wc);
                out_n.push((facing(a) * wa + facing(b) * wb + facing(c) * wc).normalize_or_zero());
                let t = Vec2::from(uv[a]) * wa + Vec2::from(uv[b]) * wb + Vec2::from(uv[c]) * wc;
                out_uv.push(t.to_array());
                let s = (t - ulo) / uspan;
                pin.push((16.0 * s.x * (1.0 - s.x) * s.y * (1.0 - s.y)).clamp(0.0, 1.0).sqrt());
                out_top.push(top[sail[a]]);
                out_sail.push(a);
            }
        }
        for i in 0..n {
            for j in 0..n - i {
                let v = |i, j| at(first, n, i, j) as u32;
                idx.extend([v(i, j), v(i + 1, j), v(i, j + 1)]);
                if j + 1 < n - i {
                    idx.extend([v(i + 1, j), v(i + 1, j + 1), v(i, j + 1)]);
                }
            }
        }
    }
    // a twin is pinned as its leader is (its own UVs map other art)
    for v in 0..out_p.len() {
        let l = leader[v];
        (out_n[v], pin[v], out_sail[v]) = (out_n[l], pin[l], out_sail[l]);
    }
    // one position and one fold along each shared edge, then the other layer sits on that
    seal_shared_edges(&mut out_p, &mut out_n, &mut pin, &mut out_top, &leader, &tris, &pos, &lead, &firsts, &cuts);
    for v in 0..out_p.len() {
        let l = leader[v];
        if l != v {
            (out_p[v], out_n[v], pin[v], out_top[v]) = (out_p[l], out_n[l], pin[l], out_top[l]);
        }
    }
    while starts.len() <= parts.len() {
        starts.push((out_p.len(), idx.len()));
    }
    let fans = fan.map(|_| {
        let groups = fan_groups(&pos, &tris);
        let mut sails: std::collections::HashMap<usize, Option<FanSail>> = std::collections::HashMap::new();
        for &i in &used {
            if let Some((root, hub)) = groups[i] {
                sails.entry(root).or_insert_with(|| {
                    // its distinct places (a place is a corner of several triangles, on both layers)
                    let mut seen = std::collections::HashSet::new();
                    let verts: Vec<(Vec3, Vec3)> =
                        used.iter().filter(|&&j| groups[j].is_some_and(|g| g.0 == root) && seen.insert(spot(pos[j]))).map(|&j| (p(j), Vec3::from(nor[j]))).collect();
                    FanSail::new(&verts, hub)
                });
            }
        }
        fold_lines(&mut sails.values_mut().flatten().collect::<Vec<_>>(), mast);
        // a twin takes its leader's place in its leader's fan
        (0..out_p.len()).map(|i| groups[out_sail[i]].and_then(|(root, _)| sails[&root].as_ref()).map(|f| f.point(out_p[leader[i]]))).collect::<Vec<_>>()
    });
    // the sail shader's map of the cloth (`uv_b`): x 0 at a fan's hub .. 1 at its rim, y across its span; on other cloth x 0 at
    // its sail's bottom edge .. 1 at its top, y across it (along whichever level axis it is wider)
    let mut bounds: std::collections::HashMap<usize, (Vec3, Vec3)> = std::collections::HashMap::new();
    for &i in &used {
        let e = bounds.entry(sail[i]).or_insert((Vec3::MAX, Vec3::MIN));
        *e = (e.0.min(p(i)), e.1.max(p(i)));
    }
    let place: Vec<[f32; 2]> = (0..out_p.len())
        .map(|i| match fans.as_ref().and_then(|f| f[i]) {
            Some(f) => [f.rim, f.span],
            None => {
                let (lo, hi) = bounds[&sail[out_sail[i]]];
                let ext = (hi - lo).max(Vec3::splat(1e-4));
                let r = (out_p[i] - lo) / ext;
                [r.y, if ext.x >= ext.z { r.x } else { r.z }]
            }
        })
        .collect();
    // one cut mesh a part: its vertices and its triangles' indices are a run of the whole cut's
    let meshes = starts
        .windows(2)
        .map(|w| {
            let ((v0, i0), (v1, i1)) = (w[0], w[1]);
            let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, out_p[v0..v1].iter().map(|v| v.to_array()).collect::<Vec<_>>());
            m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, out_n[v0..v1].iter().map(|v| v.to_array()).collect::<Vec<_>>());
            m.insert_attribute(Mesh::ATTRIBUTE_UV_0, out_uv[v0..v1].to_vec());
            m.insert_attribute(Mesh::ATTRIBUTE_UV_1, place[v0..v1].to_vec());
            m.insert_indices(Indices::U32(idx[i0..i1].iter().map(|&i| i - v0 as u32).collect()));
            m
        })
        .collect();
    let (pleats, depth) = fan.map_or((0.0, 0.0), |f| (f.pleats, f.depth));
    let cut = idx.as_chunks::<3>().0.iter().map(|t| t.map(|i| i as usize)).collect();
    let parts = starts.windows(2).map(|w| w[0].0..w[1].0).collect();
    Some((meshes, Billow { rest: out_p, normal: out_n, pin, top: out_top, size, fan: fans.unwrap_or_default(), pleats, depth, leader, tris: cut, parts }))
}

/// Index of row `i` (toward corner b), column `j` (toward corner c) in a patch of `n` rows that starts at `first`.
fn patch_at(first: usize, n: usize, i: usize, j: usize) -> usize {
    first + i * (2 * n + 3 - i) / 2 + j
}

/// The `n + 1` output vertices along one side of a patch, from corner `from` toward the next: 0 is a→b, 1 is b→c, 2 is a→c.
fn edge_samples(first: usize, n: usize, side: usize) -> Vec<usize> {
    match side {
        0 => (0..=n).map(|i| patch_at(first, n, i, 0)).collect(),
        1 => (0..=n).map(|k| patch_at(first, n, n - k, k)).collect(),
        _ => (0..=n).map(|j| patch_at(first, n, 0, j)).collect(),
    }
}

/// Raise every triangle's cut to the finest cut already meeting it across an edge, so a shared edge is divided the same way
/// on both panels. Cuts only go up, and they stay within the clamp applied when they were chosen.
fn match_edge_cuts(cuts: &mut [usize], tris: &[[usize; 3]], pos: &[[f32; 3]]) {
    let edge = |t: &[usize; 3], e: usize| {
        let (a, b) = (spot(pos[t[e]]), spot(pos[t[(e + 1) % 3]]));
        if a <= b { (a, b) } else { (b, a) }
    };
    loop {
        let mut need: std::collections::HashMap<([i64; 3], [i64; 3]), usize> = std::collections::HashMap::new();
        for (t, tri) in tris.iter().enumerate() {
            for e in 0..3 {
                let n = need.entry(edge(tri, e)).or_insert(0);
                *n = (*n).max(cuts[t]);
            }
        }
        let mut changed = false;
        for (t, tri) in tris.iter().enumerate() {
            let m = (0..3).fold(cuts[t], |m, e| m.max(need[&edge(tri, e)]));
            if m != cuts[t] {
                cuts[t] = m;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

/// One value, at every output copy of a shared edge, for the position and for what the fold displaces it by (pin, facing, top).
/// Leader triangles only; the caller lays the other layer onto those vertices. A class is every copy of one point, joined along
/// the edge samples so a corner shared by several panels is one class too.
fn seal_shared_edges(
    out_p: &mut [Vec3],
    out_n: &mut [Vec3],
    pin: &mut [f32],
    top: &mut [f32],
    leader: &[usize],
    tris: &[[usize; 3]],
    pos: &[[f32; 3]],
    lead: &[Option<(usize, [usize; 3])>],
    firsts: &[usize],
    cuts: &[usize],
) {
    let degenerate = |t: &[usize; 3]| {
        let mut s = t.map(|i| spot(pos[i]));
        s.sort();
        s[0] == s[1] || s[1] == s[2]
    };
    let mut parent: Vec<usize> = (0..out_p.len()).collect();
    let mut edges: std::collections::HashMap<([i64; 3], [i64; 3]), Vec<Vec<usize>>> = std::collections::HashMap::new();
    for (t, tri) in tris.iter().enumerate() {
        if lead[t].is_some() || degenerate(tri) {
            continue;
        }
        let (first, n) = (firsts[t], cuts[t]);
        for side in 0..3 {
            let mut samples = edge_samples(first, n, side);
            let (a, b) = (spot(out_p[samples[0]].to_array()), spot(out_p[samples[n]].to_array()));
            if a > b {
                samples.reverse();
            }
            let key = if a <= b { (a, b) } else { (b, a) };
            edges.entry(key).or_default().push(samples);
        }
    }
    for group in edges.values() {
        if group.len() < 2 {
            continue;
        }
        for other in &group[1..] {
            debug_assert_eq!(other.len(), group[0].len(), "a shared edge was cut to two counts");
            if other.len() != group[0].len() {
                continue;
            }
            for (&a, &b) in group[0].iter().zip(other) {
                join(&mut parent, a, b);
            }
        }
    }
    // copies of one point of one sail that no matched edge joins (a T-junction in the art) are one point too
    let mut at: std::collections::HashMap<([i64; 3], u32), usize> = std::collections::HashMap::new();
    for (v, &lead_of) in leader.iter().enumerate() {
        if lead_of == v {
            let first = *at.entry((spot(out_p[v].to_array()), top[v].to_bits())).or_insert(v);
            join(&mut parent, v, first);
        }
    }
    let mut classes: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for (v, &lead_of) in leader.iter().enumerate() {
        if lead_of != v {
            continue;
        }
        let r = root(&mut parent, v);
        classes.entry(r).or_default().push(v);
    }
    for mut class in classes.into_values() {
        if class.len() < 2 {
            continue;
        }
        class.sort();
        let p0 = out_p[class[0]];
        let n0 = out_n[class[0]];
        let top0 = top[class[0]];
        let same_pin = class.iter().all(|&v| pin[v].to_bits() == pin[class[0]].to_bits());
        let pin0 = if same_pin { pin[class[0]] } else { class.iter().map(|&v| pin[v]).sum::<f32>() / class.len() as f32 };
        let same_n = class.iter().all(|&v| out_n[v] == n0);
        let normal = if same_n {
            n0
        } else {
            let s = class.iter().map(|&v| out_n[v]).sum::<Vec3>().normalize_or_zero();
            if s == Vec3::ZERO { n0 } else { s }
        };
        for &v in &class {
            (out_p[v], out_n[v], pin[v], top[v]) = (p0, normal, pin0, top0);
        }
    }
}

/// The pin and span gradients (`fold` rows 1 and 2) at the copies of one point, averaged, so the billow's tilt agrees across
/// the crease. Position rows are already one value (`seal_shared_edges`); a twin keeps its leader's gradient.
fn weld_fold_edges(rows: &mut [[Vec4; FOLD_ROWS]], b: &Billow) {
    let mut groups: std::collections::HashMap<[i64; 3], Vec<usize>> = std::collections::HashMap::new();
    for (i, (&lead, rest)) in b.leader.iter().zip(&b.rest).enumerate() {
        if lead == i {
            groups.entry(spot(rest.to_array())).or_default().push(i);
        }
    }
    for mut g in groups.into_values() {
        if g.len() < 2 {
            continue;
        }
        g.sort();
        let n = g.len() as f32;
        let g1 = g.iter().map(|&v| rows[v][1].truncate()).sum::<Vec3>() / n;
        let g2 = g.iter().map(|&v| rows[v][2].truncate()).sum::<Vec3>() / n;
        for &v in &g {
            rows[v][1] = g1.extend(rows[v][1].w);
            rows[v][2] = g2.extend(rows[v][2].w);
        }
    }
    for (v, &l) in b.leader.iter().enumerate() {
        if l != v {
            rows[v][1] = Vec4::new(rows[l][1].x, rows[l][1].y, rows[l][1].z, rows[v][1].w);
            rows[v][2] = Vec4::new(rows[l][2].x, rows[l][2].y, rows[l][2].z, rows[v][2].w);
        }
    }
}

/// The fan a sail makes: its pivot (where the ribs meet), plane and span.
struct FanSail {
    pivot: Vec3,
    e1: Vec3,
    e2: Vec3,
    n: Vec3,
    min: f32,
    max: f32,
    closed: f32,
    rim: f32,
    /// The line the fan closes onto, from the pivot: the mast for a main sail (`fold_lines`).
    target: Vec3,
    /// How far the hub moves as the fan shuts: a main sail's hub hangs aft of its mast on the yard, and a folded fan lies
    /// against the mast.
    to_mast: Vec3,
}

/// Half the width (mesh units across the ship) of the centre-line strip the mast is looked for in.
const MAST_HALF_WIDTH: f32 = 0.35;

/// Triangles that meet at one point for it to be the hub of a fan (the ribs' meeting point).
const HUB_MIN: usize = 8;

/// Fewest distinct vertices of a fan sail (the retail Navy fans have 89 to 119; the jib pieces 13 to 26).
const MIN_FAN_VERTS: usize = 40;

/// The fans of a sail mesh: for each vertex, the fan it belongs to (a representative vertex) and the fan's hub, or None for cloth
/// that is not a fan. The retail fans are cut into wedges that share only their hub position, so wedges are joined through it
/// (and through shared vertices); other coincident vertices do not join, so two fans that touch stay two.
fn fan_groups(pos: &[[f32; 3]], tris: &[[usize; 3]]) -> Vec<Option<(usize, Vec3)>> {
    let key = |i: usize| pos[i].map(|c| (c * 1000.0).round() as i64);
    let mut valence: std::collections::HashMap<[i64; 3], usize> = std::collections::HashMap::new();
    for t in tris {
        for &i in t {
            *valence.entry(key(i)).or_default() += 1;
        }
    }
    let mut parent: Vec<usize> = (0..pos.len()).collect();
    let mut first_at_hub: std::collections::HashMap<[i64; 3], usize> = std::collections::HashMap::new();
    for t in tris {
        join(&mut parent, t[0], t[1]);
        join(&mut parent, t[1], t[2]);
        for &i in t {
            if valence[&key(i)] >= HUB_MIN {
                let first = *first_at_hub.entry(key(i)).or_insert(i);
                join(&mut parent, i, first);
            }
        }
    }
    // each group's hub: the most-met position in it
    let mut best: std::collections::HashMap<usize, (usize, usize)> = std::collections::HashMap::new();
    for t in tris {
        for &i in t {
            let v = valence[&key(i)];
            if v >= HUB_MIN {
                let r = root(&mut parent, i);
                let e = best.entry(r).or_insert((i, v));
                if v > e.1 {
                    *e = (i, v);
                }
            }
        }
    }
    let mut out = vec![None; pos.len()];
    for t in tris {
        for &i in t {
            let r = root(&mut parent, i);
            out[i] = best.get(&r).map(|&(h, _)| (r, Vec3::from(pos[h])));
        }
    }
    out
}

impl FanSail {
    /// The fan's vertices (position, normal) and its hub -> the fan, or None for a sail with no area or length to fold. A Navy
    /// fan sail is a half disc: its straight edge (the yard under the main sail, the spar beside a side sail) is the diameter,
    /// the two vertices farthest apart, and the ribs meet at the hub in its middle. The fan closes from both sides onto its
    /// middle rib: the main sail folds up against the mast, the side sails close to a horizontal line.
    fn new(verts: &[(Vec3, Vec3)], hub: Vec3) -> Option<FanSail> {
        // a fan has many wedges; a handful of triangles about a point is a jib or a scrap: it keeps the roller fold
        if verts.len() < MIN_FAN_VERTS {
            return None;
        }
        // the plane's normal, whichever side of the cloth each vertex faces (both layers are here, facing apart)
        let side = verts[0].1;
        let n = verts.iter().map(|v| if v.1.dot(side) < 0.0 { -v.1 } else { v.1 }).sum::<Vec3>().normalize_or_zero();
        if n == Vec3::ZERO {
            return None;
        }
        let centre = verts.iter().map(|v| v.0).sum::<Vec3>() / verts.len() as f32;
        let flat = |q: Vec3| q - n * (q - centre).dot(n);
        let (mut a, mut b, mut far) = (centre, centre, 0.0);
        // the straight edge: the two vertices farthest apart in the sail's plane
        for (i, (p, _)) in verts.iter().enumerate() {
            for (q, _) in &verts[i + 1..] {
                let d = flat(*p).distance_squared(flat(*q));
                if d > far {
                    (a, b, far) = (*p, *q, d);
                }
            }
        }
        let pivot = hub;
        // the middle rib points from the pivot into the sail, square to the straight edge
        let edge = flat(b) - flat(a);
        let into = flat(centre) - flat(pivot);
        let e1 = (into - edge * into.dot(edge) / edge.length_squared().max(1e-8)).try_normalize()?;
        let e2 = n.cross(e1);
        let angle = |q: Vec3| ops::atan2((q - pivot).dot(e2), (q - pivot).dot(e1));
        let (min, max) = verts.iter().filter(|(q, _)| (*q - pivot).length() > 1e-4).fold((f32::MAX, f32::MIN), |(lo, hi), (q, _)| (lo.min(angle(*q)), hi.max(angle(*q))));
        // a real fan is about a half disc about its hub; wider is cloth of another shape (jibs, pennants): it keeps the roller fold
        if max - min < 1e-3 || max - min > 190f32.to_radians() {
            return None;
        }
        let closed = 0.5 * (min + max);
        let rim = verts.iter().map(|(q, _)| (*q - pivot).length()).fold(1e-4, f32::max);
        let target = e1 * ops::cos(closed) + e2 * ops::sin(closed);
        Some(FanSail { pivot, e1, e2, n, min, max, closed, rim, target, to_mast: Vec3::ZERO })
    }

    /// The middle rib's direction from the pivot.
    fn middle(&self) -> Vec3 {
        self.e1 * ops::cos(self.closed) + self.e2 * ops::sin(self.closed)
    }

    fn point(&self, q: Vec3) -> FanPoint {
        let d = q - self.pivot;
        let radius = d.length();
        let angle = if radius > 1e-4 { ops::atan2(d.dot(self.e2), d.dot(self.e1)) } else { self.closed };
        let shut = d.try_normalize().map_or(Quat::IDENTITY, |dir| Quat::from_rotation_arc(dir, self.target));
        FanPoint { pivot: self.pivot, n: self.n, span: ((angle - self.min) / (self.max - self.min)).clamp(0.0, 1.0), rim: radius / self.rim, rest: d, shut, to_mast: self.to_mast }
    }
}

/// A fan sail point folded `amount` (0 open, 1 shut) about its pivot: the angle closes onto the edge, the radius stays, and
/// the cloth between the ribs zig-zags out of the plane (`pleats` ribs, `depth` units at the rim) as it closes.
fn fanned(p: &FanPoint, amount: f32, pleats: f32, depth: f32) -> Vec3 {
    let wave = (p.span * pleats).fract();
    let tri = 4.0 * (wave - 0.5).abs() - 1.0;
    p.pivot + p.to_mast * amount + Quat::IDENTITY.slerp(p.shut, amount) * p.rest + p.n * (depth * amount * p.rim * tri)
}

/// Where the fans of one sail mesh close to. A main sail (middle rib pointing up) folds inward and upward onto its mast and
/// its hub slides onto it, so the shut fan lies against the mast; a fan hanging under the hull folds down along the same line,
/// and a side sail closes flat: its middle rib laid level. The mast is the straight line fitted (depth against height) through
/// `mast`, the centre-line points of the model's other parts beside the sail, over the main fans' heights; without enough of
/// them it is the line through the lowest and highest hub (straight up for one), and the hubs stay where they are.
fn fold_lines(fans: &mut [&mut FanSail], mast: &[Vec3]) {
    let mains: Vec<(Vec3, f32)> = fans.iter().filter(|f| f.middle().y > 0.5).map(|f| (f.pivot, f.rim)).collect();
    let line = mast_line(&mains, mast);
    let mut hubs: Vec<Vec3> = mains.iter().map(|m| m.0).collect();
    hubs.sort_by(|a, b| a.y.total_cmp(&b.y));
    let up = match (line, hubs.first(), hubs.last()) {
        (Some((_, dir)), ..) => dir,
        (None, Some(lo), Some(hi)) if hi.y - lo.y > 1e-2 => (*hi - *lo).normalize(),
        _ => Vec3::Y,
    };
    for f in fans.iter_mut() {
        let m = f.middle();
        (f.target, f.to_mast) = if m.y > 0.5 {
            // onto the mast at the hub's height; a hub far off any mast (a sail on a boom) stays put
            let on = line.map(|(at, dir)| at + dir * ((f.pivot.y - at.y) / dir.y) - f.pivot).filter(|d| d.length() < f.rim);
            (up, on.unwrap_or(Vec3::ZERO))
        } else if m.y < -0.5 {
            (-up, Vec3::ZERO)
        } else {
            (Vec3::new(m.x, 0.0, m.z).try_normalize().unwrap_or(m), Vec3::ZERO)
        };
    }
}

/// The mast through the main fans (hub, rim): a point on it and its upward direction, or None when no mast stands beside them. A
/// mast is a long, nearly upright spar of centre-line points (`mast`; a cylinder has vertices only at its ends) at one depth for
/// its height (raked a little), where a yard or a rail only crosses the centre line at about one height: so it is the line,
/// among slopes of up to 0.12 depth per height, whose points span the most height near the fans (at least half of theirs). A stay
/// running up to the masthead spans as much and more, so of the lines spanning nearly the most, the most upright one wins.
fn mast_line(mains: &[(Vec3, f32)], mast: &[Vec3]) -> Option<(Vec3, Vec3)> {
    const BIN: f32 = 0.3; // depth bins
    let lo = mains.iter().map(|m| m.0.y).fold(f32::MAX, f32::min);
    let hi = mains.iter().map(|m| m.0.y + m.1).fold(f32::MIN, f32::max);
    // the mast may run on well above and below the fans: any height, but fore and aft no farther than a fan reaches
    let near = |q: &&Vec3| mains.iter().any(|m| (q.z - m.0.z).abs() < m.1);
    let pts: Vec<&Vec3> = mast.iter().filter(near).collect();
    if pts.len() < 4 || hi <= lo {
        return None;
    }
    // the height a line's points span, counted only over the fans' heights
    let mut lines: Vec<(f32, f32, i32)> = vec![];
    for step in -6..=6 {
        let slope = step as f32 * 0.02;
        let mut bins: std::collections::HashMap<i32, (f32, f32)> = std::collections::HashMap::new();
        for q in &pts {
            let bin = ((q.z - slope * q.y) / BIN).round() as i32;
            let e = bins.entry(bin).or_insert((f32::MAX, f32::MIN));
            *e = (e.0.min(q.y), e.1.max(q.y));
        }
        for (bin, (a, b)) in bins {
            lines.push((b.min(hi) - a.max(lo), slope, bin));
        }
    }
    let most = lines.iter().map(|l| l.0).fold(f32::MIN, f32::max);
    let (span, slope, bin) = lines.into_iter().filter(|l| l.0 >= 0.8 * most).min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()).then(b.0.total_cmp(&a.0)))?;
    if span < 0.5 * (hi - lo) {
        return None;
    }
    let on: Vec<&&Vec3> = pts.iter().filter(|q| (((q.z - slope * q.y) / BIN).round() as i32) == bin).collect();
    let k = on.len() as f32;
    let (x, z0) = (on.iter().map(|q| q.x).sum::<f32>() / k, on.iter().map(|q| q.z - slope * q.y).sum::<f32>() / k);
    Some((Vec3::new(x, 0.0, z0), Vec3::new(0.0, 1.0, slope).normalize()))
}

/// Union-find over vertex indices (path halving).
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}
fn join(parent: &mut [usize], a: usize, b: usize) {
    let (ra, rb) = (root(parent, a), root(parent, b));
    parent[ra] = rb;
}

/// Which sail each vertex belongs to (a representative vertex index): triangles joined by shared or coincident corners.
pub(crate) fn sail_of(pos: &[[f32; 3]], tris: &[[usize; 3]]) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..pos.len()).collect();
    let mut seen = std::collections::HashMap::new();
    for (i, v) in pos.iter().enumerate() {
        let first = *seen.entry(spot(*v)).or_insert(i);
        join(&mut parent, i, first);
    }
    for &[a, b, c] in tris {
        join(&mut parent, a, b);
        join(&mut parent, b, c);
    }
    (0..pos.len()).map(|i| root(&mut parent, i)).collect()
}

/// A sail point folded up toward its sail's top edge: `amount` 0 leaves it, 1 lifts it onto the top.
fn furled(p: Vec3, top: f32, amount: f32) -> Vec3 {
    Vec3::new(p.x, top - (top - p.y) * (1.0 - amount), p.z)
}

/// The most `belly` gives (full wind, both waves at their crest): the sail's bounds allow for it. The three terms are the
/// shader's steady bulge and the amplitudes of its two waves (`shaders/sail.wesl`); engine choice, not the original's.
const BELLY_MAX: f32 = 0.65 + 0.25 + 0.12;

/// Not retail: the travelling ripple's lift at a rest point, 0 at a trough and 1 at a crest, only outward of the cloth.
/// `sail_fold.wesl` repeats this when the profile sets `motion`. A signed sine would push a trough through the rest plane.
#[cfg(test)]
fn ripple_lift(rest: Vec3, size: f32, phase: f32, clock: f32, speed: f32) -> f32 {
    let size = size.max(1e-3);
    let kr = std::f32::consts::TAU / size;
    0.5 * (1.0 + ops::sin(phase + clock * speed - kr * (rest.y + 0.6 * rest.x)))
}

/// Not retail: share of the ripple still left at fold amount `amount` (0 open .. the profile's `furl`). It is gone once the
/// fold reaches `furl`. `sail_fold.wesl` repeats this.
#[cfg(test)]
fn ripple_open(amount: f32, furl: f32) -> f32 {
    let open = if furl > 1e-4 { 1.0 - amount / furl } else { 1.0 - amount };
    open.max(0.0)
}

/// How fast a sail's wind follows its ship's share of full speed, per second. Engine choice, not the original's.
const WIND_RATE: f32 = 1.2;
/// A sail's flutter clock runs at this share of the profile's `speed` in dead calm. Engine choice, not the original's.
const CLOCK_IDLE: f32 = 0.35;
/// Further share of the profile's `speed` the clock gains at full wind (with `CLOCK_IDLE` it sums to 1). Engine choice, not the original's.
const CLOCK_WIND: f32 = 0.65;
/// PROVISIONAL: seconds the crew takes to fold or unfold a sail; a guess at the original's fold time.
const FOLD_SECONDS: f32 = 1.5;

/// Each sail follows its ship's speed: the share of full speed (smoothed) and a clock that runs faster with it, written with
/// the bulge and the fold to the sail's row of `STATE`.
fn sail_motion(
    time: Res<Time>,
    look: Res<Look>,
    lib: Option<Res<crate::combat::Library>>,
    ships: Query<&crate::Ship>,
    mut sails: Query<&mut Sail>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let (Some(s), Some(lib)) = (&look.sails, lib) else { return };
    let Some(mut state) = buffers.get_mut(&STATE) else { return };
    let Some(rows) = state.cast_slice_mut::<Vec4>() else { return };
    let dt = time.delta_secs();
    for mut sail in &mut sails {
        let share = sail.ship.and_then(|e| ships.get(e).ok()).map_or(0.0, |sh| crate::ship::speed_share(sh.speed, &lib.classes[sh.class]));
        sail.wind += (share - sail.wind) * (dt * WIND_RATE).min(1.0);
        sail.clock += dt * s.speed * (CLOCK_IDLE + CLOCK_WIND * sail.wind);
        // PROVISIONAL: the crew folds the sails on the All Stop order (not when the ship has coasted to a stop), in `FOLD_SECONDS`.
        let stopped = sail.ship.and_then(|e| ships.get(e).ok()).is_some_and(|sh| sh.ordered() == 0.0);
        sail.furl = (sail.furl + if stopped { dt / FOLD_SECONDS } else { -dt / FOLD_SECONDS }).clamp(0.0, 1.0);
        let fold = sail.fold(s);
        rows[sail.row] = Vec4::new(sail.wind, sail.clock, fold.x, fold.y);
    }
}

#[cfg(test)]
mod tests;
