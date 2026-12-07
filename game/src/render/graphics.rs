//! Not retail: the player's graphics choices, merged over a render profile when it loads.
//! Drawing only. This edits the profile's JSON before [`Look::parse`](super::Look::parse); it does not read or write
//! simulation state, positions, hitboxes or the battle clock.
//!
//! The Remaster look's blocks are sorted into five groups ([`BLOCKS`]). Each group is Low, Medium or High by render
//! cost. High writes nothing, so a profile stays as it was authored. Medium and Low only turn existing cost down:
//! a block the profile does not have is never added, and a block that is off is never switched on.
//!
//! Comfort (camera shake, colour fringing, vignette, bloom, full-screen flashes) is not a group and not a key this
//! module writes. That page is [`super::comfort`], applied when the next battle starts.

use bevy::color::ColorToComponents;
use bevy::prelude::Resource;
use serde_json::{Map, Value};

use crate::menu::{GraphicsGroup, GraphicsLevel};

/// Where a saved graphics choice takes effect. The Graphics page prints [`Apply::note`].
/// PROPOSAL, pending confirmation. The profile is read once, in [`super::plugin`], so this is a restart.
/// To apply from the next battle instead, add a `NextBattle` variant, set [`APPLY`] to it, and call [`merge_over`]
/// again where a battle builds its look. The merge itself does not care when it runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Apply {
    /// Merged when the profile is read, which is once at launch.
    Restart,
}

/// The apply point the game uses today.
pub const APPLY: Apply = Apply::Restart;

impl Apply {
    /// The line under the Graphics options.
    pub fn note(self) -> &'static str {
        match self {
            Apply::Restart => "Applies after restart.",
        }
    }
}

/// The Graphics page's note for [`APPLY`].
pub fn apply_note() -> &'static str {
    APPLY.note()
}

/// The Remaster picture this launch loaded, and whether the compare key is showing classic instead.
/// The profile's systems are added at launch, so the key swaps the [`Look`](super::Look) they read and rebuilds the
/// camera and the sun's shadow flags. It does not unload a shader already placed on a sail or a volume, or despawn crew.
#[derive(Resource)]
pub struct Compare {
    authored: super::Look,
    /// Classic picture while true. Starts false: the loaded profile.
    pub classic: bool,
}

impl Compare {
    pub fn new(authored: super::Look) -> Self {
        Self { authored, classic: false }
    }

    /// The picture a new battle starts on: the loaded profile, with this battle's comfort choices.
    pub(crate) fn show_battle(&mut self, look: super::Look) {
        self.authored = look;
        self.classic = false;
    }

    #[cfg(test)]
    pub(crate) fn battle_look(&self) -> &super::Look {
        &self.authored
    }
}

/// The look the compare key shows for classic: no profile blocks, no bloom, no sun shadows.
pub fn classic_presentation() -> super::Look {
    let mut look = super::Look::parse(&serde_json::json!({}));
    look.bloom = 0.0;
    look.vignette = 0.0;
    look.aberration = 0.0;
    look.aberration_pulse = 0.0;
    look.contact_shadows = false;
    look.ssao = false;
    look.shadows = false;
    look.sky_light = 0.0;
    look.lit_smoke = false;
    look.fx_gain = 1.0;
    look.shell_gain = 1.0;
    look.ambient = 1.0;
    look.sun_color = bevy::prelude::Vec3::ONE;
    look.sun_intensity = 1.0;
    look.tonemapping = bevy::core_pipeline::tonemapping::Tonemapping::None;
    look.flags = crate::flag::Cloth::default();
    look
}

/// L (Control Options: "Remaster / Classic"), while Graphics has Remaster on. Inert when Remaster is off, and when this
/// launch loaded no profile (the system is not added). Swaps the look the running systems read. Quality still needs a restart.
pub fn compare_key(
    keys: bevy::prelude::Res<bevy::prelude::ButtonInput<bevy::prelude::KeyCode>>,
    binds: bevy::prelude::Res<crate::bindings::Bindings>,
    settings: Option<bevy::prelude::Res<crate::menu::Settings>>,
    mut look: bevy::prelude::ResMut<super::Look>,
    mut compare: bevy::prelude::ResMut<Compare>,
    mut showing: bevy::prelude::ResMut<super::kit::Showing>,
    mut cloth: Option<bevy::prelude::ResMut<crate::flag::Cloth>>,
    mut commands: bevy::prelude::Commands,
    cams: bevy::prelude::Query<(bevy::prelude::Entity, &bevy::camera::RenderTarget), bevy::prelude::With<bevy::prelude::Camera3d>>,
) {
    let enabled = settings.is_some_and(|s| s.remaster_on());
    if !enabled || !binds.just_pressed(&keys, crate::bindings::Act::CompareLook) {
        return;
    }
    compare.classic = !compare.classic;
    showing.classic = compare.classic;
    *look = if compare.classic { classic_presentation() } else { compare.authored.clone() };
    if let Some(cloth) = cloth.as_mut() {
        **cloth = look.flags;
    }
    // Drop the post stack and the "already styled" mark so `camera` builds it again from the look now in force.
    // Image cameras (the ship preview) are not the battle view.
    for (cam, target) in &cams {
        if matches!(target, bevy::camera::RenderTarget::Image(_)) {
            continue;
        }
        commands.entity(cam).remove::<(
            bevy::post_process::bloom::Bloom,
            bevy::post_process::effect_stack::Vignette,
            bevy::pbr::ScreenSpaceAmbientOcclusion,
            bevy::pbr::ContactShadows,
            bevy::core_pipeline::prepass::DepthPrepass,
            bevy::camera::Hdr,
            super::Styled,
        )>();
    }
}

/// Sun shadow flags and colour follow the swapped look. Illuminance was scaled once, when the sun was first styled,
/// and is not scaled again.
pub fn compare_sun(
    compare: bevy::prelude::Res<Compare>,
    look: bevy::prelude::Res<super::Look>,
    map: Option<bevy::prelude::Res<crate::scenario::MapLighting>>,
    mut suns: bevy::prelude::Query<&mut bevy::prelude::DirectionalLight, bevy::prelude::With<super::StyledSun>>,
    mut was_classic: bevy::prelude::Local<bool>,
) {
    if *was_classic == compare.classic {
        return;
    }
    *was_classic = compare.classic;
    for mut sun in &mut suns {
        sun.shadow_maps_enabled = look.shadows;
        sun.contact_shadows_enabled = look.contact_shadows;
        let authored = map.as_ref().and_then(|m| m.0).map_or(bevy::prelude::Color::WHITE, |l| l.sun);
        let c = authored.to_linear().to_vec3() * look.sun_color;
        sun.color = bevy::prelude::Color::linear_rgb(c.x, c.y, c.z);
    }
}

/// Puts the retail mesh or the profile's mesh on each restyled sail and current.
pub fn present_meshes(
    showing: Option<bevy::prelude::Res<super::kit::Showing>>,
    mut commands: bevy::prelude::Commands,
    meshes: bevy::prelude::Query<(bevy::prelude::Entity, &super::kit::MeshPair, &bevy::prelude::Mesh3d)>,
    mut was: bevy::prelude::Local<Option<bool>>,
) {
    let Some(showing) = showing else { return };
    if *was == Some(showing.classic) {
        return;
    }
    let first = was.is_none();
    *was = Some(showing.classic);
    if first {
        return;
    }
    for (e, pair, mesh) in &meshes {
        let want = if showing.classic { &pair.retail } else { &pair.styled };
        if mesh.0 != *want {
            commands.entity(e).insert(bevy::prelude::Mesh3d(want.clone()));
        }
    }
}

/// Hides profile-only entities while classic is showing, and puts their visibility back on the way back.
pub fn hide_profile_only(
    showing: Option<bevy::prelude::Res<super::kit::Showing>>,
    mut extras: bevy::prelude::Query<(&mut bevy::prelude::Visibility, &mut super::kit::ProfileOnly)>,
    mut was: bevy::prelude::Local<bool>,
) {
    let Some(showing) = showing else { return };
    if showing.classic && !*was {
        for (mut vis, mut mark) in &mut extras {
            if *vis != bevy::prelude::Visibility::Hidden {
                mark.shown = *vis;
            }
            *vis = bevy::prelude::Visibility::Hidden;
        }
    } else if !showing.classic && *was {
        for (mut vis, mark) in &mut extras {
            *vis = mark.shown;
        }
    } else if showing.classic {
        for (mut vis, _) in &mut extras {
            *vis = bevy::prelude::Visibility::Hidden;
        }
    }
    *was = showing.classic;
}

/// Retail engine sprites while classic is showing; the profile's share again with Remaster. Drawing only.
pub fn present_exhaust(
    showing: Option<bevy::prelude::Res<super::kit::Showing>>,
    compare: bevy::prelude::Res<Compare>,
    mut exhaust: Option<bevy::prelude::ResMut<crate::combat::ExhaustParticles>>,
    mut was: bevy::prelude::Local<Option<bool>>,
) {
    let (Some(showing), Some(exhaust)) = (showing, exhaust.as_mut()) else { return };
    if *was == Some(showing.classic) {
        return;
    }
    let first = was.is_none();
    *was = Some(showing.classic);
    if first {
        return;
    }
    exhaust.scale = if showing.classic { 1.0 } else { compare.authored.engines.as_ref().map(|e| e.particles).unwrap_or(1.0) };
}

/// Every top-level block of the Remaster look, and the group it belongs to. A new block in that profile has to be
/// added here: the test `every_look_block_has_a_group` fails until it is. Blocks with no cheaper step stay as authored
/// at every level; the group's cost comes from the blocks named in the merge below.
/// The test is the reader of this table; the merge below names the same blocks one group at a time.
#[allow(dead_code)]
pub const BLOCKS: &[(&str, GraphicsGroup)] = &[
    // Lighting & shadows: sun shadows, placed and effect lights, image-based sky light. Ambient fill and the surface
    // shader have no cheaper step (the shader is the block; quality does not remove a block).
    ("sun", GraphicsGroup::Lighting),
    ("placed_lights", GraphicsGroup::Lighting),
    ("lights", GraphicsGroup::Lighting),
    ("sky_light", GraphicsGroup::Lighting),
    ("ambient", GraphicsGroup::Lighting),
    ("ambient_floor", GraphicsGroup::Lighting),
    ("surfaces", GraphicsGroup::Lighting),
    // Volumes: ray-marched gas. Currents are the same family of drawing and have no step count to turn down.
    ("nebulae", GraphicsGroup::Volumes),
    ("black_holes", GraphicsGroup::Volumes),
    ("sky", GraphicsGroup::Volumes),
    ("currents", GraphicsGroup::Volumes),
    // Particles & smoke. Brightness gains and the hide list are art direction, not cost, so they are not written.
    ("smoke", GraphicsGroup::Particles),
    ("bursts", GraphicsGroup::Particles),
    ("tracers", GraphicsGroup::Particles),
    ("engines", GraphicsGroup::Particles),
    ("wakes", GraphicsGroup::Particles),
    ("beams", GraphicsGroup::Particles),
    ("lit_smoke", GraphicsGroup::Particles),
    ("fx_gain", GraphicsGroup::Particles),
    ("shell_gain", GraphicsGroup::Particles),
    ("hide_effects", GraphicsGroup::Particles),
    // Crew, sails and deck life. The sail shader and flag cloth have no cheaper step.
    ("deckhands", GraphicsGroup::Crew),
    ("sails", GraphicsGroup::Crew),
    ("flags", GraphicsGroup::Crew),
    // Screen effects: the camera block's expensive passes. Bloom, vignette and colour fringing are comfort, untouched.
    ("camera", GraphicsGroup::Screen),
];

/// Merges `levels` over `profile`. High on every group leaves `profile` unchanged. Only blocks already present are
/// edited, and only to a cheaper value.
pub fn merge_over(profile: &mut Value, levels: &[GraphicsLevel; 5]) {
    if levels.iter().all(|level| *level == GraphicsLevel::High) {
        return;
    }
    let Some(patch) = quality_patch(profile, levels) else { return };
    crate::modding::merge(profile, &patch);
}

fn quality_patch(profile: &Value, levels: &[GraphicsLevel; 5]) -> Option<Value> {
    let mut patch = Map::new();
    for group in GraphicsGroup::ALL {
        let level = levels[group as usize];
        if level == GraphicsLevel::High {
            continue;
        }
        match group {
            GraphicsGroup::Lighting => lighting(profile, level, &mut patch),
            GraphicsGroup::Volumes => volumes(profile, level, &mut patch),
            GraphicsGroup::Particles => particles(profile, level, &mut patch),
            GraphicsGroup::Crew => crew(profile, level, &mut patch),
            GraphicsGroup::Screen => screen(profile, level, &mut patch),
        }
    }
    (!patch.is_empty()).then(|| Value::Object(patch))
}

/// Sun shadows, placed-light budget, effect-light shadows, and (at Low) the image-based sky light.
fn lighting(profile: &Value, level: GraphicsLevel, patch: &mut Map<String, Value>) {
    if let Some(sun) = object(profile, "sun")
        && sun.get("shadows").and_then(Value::as_bool) == Some(true)
    {
        let mut sun_patch = Map::new();
        match level {
            GraphicsLevel::Low => {
                sun_patch.insert("shadows".into(), Value::Bool(false));
            }
            GraphicsLevel::Medium => {
                let dist = num_or(sun, "shadow_distance", 2000.0);
                put_cheaper(&mut sun_patch, "shadow_distance", dist, (dist * 0.5).max(250.0));
                let cascades = num_or(sun, "cascades", 4.0);
                put_cheaper(&mut sun_patch, "cascades", cascades, cascades.clamp(1.0, 2.0));
                let map = num_or(sun, "shadow_map", 2048.0);
                put_cheaper(&mut sun_patch, "shadow_map", map, map.clamp(256.0, 1024.0));
            }
            GraphicsLevel::High => {}
        }
        put_obj(patch, "sun", sun_patch);
    }
    if let Some(placed) = object(profile, "placed_lights") {
        let factor = match level {
            GraphicsLevel::Medium => 0.5,
            GraphicsLevel::Low => 0.25,
            GraphicsLevel::High => 1.0,
        };
        let mut placed_patch = Map::new();
        let budget = num_or(placed, "budget", 128.0);
        put_cheaper(&mut placed_patch, "budget", budget, (budget * factor).round().max(4.0));
        if placed.get("clusters").is_some() {
            let clusters = num_or(placed, "clusters", 0.0);
            put_cheaper(&mut placed_patch, "clusters", clusters, (clusters * factor).round().max(0.0));
        }
        put_obj(patch, "placed_lights", placed_patch);
    }
    if let Some(lights) = profile.get("lights").and_then(clear_light_shadows) {
        patch.insert("lights".into(), lights);
    }
    if level == GraphicsLevel::Low
        && let Some(n) = profile.get("sky_light").and_then(Value::as_f64)
        && n > 0.0
    {
        patch.insert("sky_light".into(), json_num(0.0));
    }
}

/// Nebula and black-hole ray steps, and how many sky gas layers are kept.
fn volumes(profile: &Value, level: GraphicsLevel, patch: &mut Map<String, Value>) {
    if let Some(neb) = object(profile, "nebulae")
        && let Some(rules) = cheapen_nebula_rules(neb, level)
    {
        let mut neb_patch = Map::new();
        neb_patch.insert("rules".into(), rules);
        patch.insert("nebulae".into(), Value::Object(neb_patch));
    }
    if let Some(holes) = object(profile, "black_holes")
        && let Some(vol) = holes.get("volume").filter(|v| v.is_object())
    {
        let steps = num_or(vol, "steps", 32.0);
        let next = match level {
            GraphicsLevel::Low => 8.0,
            GraphicsLevel::Medium => (steps * 0.5).round().clamp(8.0, 96.0),
            GraphicsLevel::High => steps,
        };
        if let Some(n) = cheaper(steps, next) {
            let mut volume = Map::new();
            volume.insert("steps".into(), json_num(n));
            let mut block = Map::new();
            block.insert("volume".into(), Value::Object(volume));
            patch.insert("black_holes".into(), Value::Object(block));
        }
    }
    if let Some(sky) = object(profile, "sky") {
        let keep = match level {
            GraphicsLevel::Medium => 2,
            GraphicsLevel::Low => 1,
            GraphicsLevel::High => usize::MAX,
        };
        if let Some(near) = cap_array(sky, "near", keep) {
            let mut sky_patch = Map::new();
            sky_patch.insert("near".into(), near);
            patch.insert("sky".into(), Value::Object(sky_patch));
        }
    }
}

/// Smoke softness, burst counts, tracer and engine particle shares, wake ribbons, beam motes.
fn particles(profile: &Value, level: GraphicsLevel, patch: &mut Map<String, Value>) {
    let share = match level {
        GraphicsLevel::Medium => 0.5,
        GraphicsLevel::Low => 0.25,
        GraphicsLevel::High => 1.0,
    };
    let counts = match level {
        GraphicsLevel::Medium => 0.6,
        GraphicsLevel::Low => 0.35,
        GraphicsLevel::High => 1.0,
    };
    if let Some(smoke) = object(profile, "smoke") {
        let soft = num_or(smoke, "soft", 2.0);
        let next = if level == GraphicsLevel::Low { 0.0 } else { soft * 0.5 };
        let mut smoke_patch = Map::new();
        put_cheaper(&mut smoke_patch, "soft", soft, next);
        put_obj(patch, "smoke", smoke_patch);
    }
    if level == GraphicsLevel::Low && profile.get("lit_smoke").and_then(Value::as_bool) == Some(true) {
        patch.insert("lit_smoke".into(), Value::Bool(false));
    }
    if let Some(bursts) = object(profile, "bursts") {
        let mut cloned = bursts.clone();
        if scale_counts(&mut cloned, counts) {
            patch.insert("bursts".into(), cloned);
        }
    }
    scale_share(profile, patch, "tracers", share);
    scale_share(profile, patch, "engines", share);
    if let Some(wakes) = object(profile, "wakes") {
        let keep = match level {
            GraphicsLevel::Medium => 2,
            GraphicsLevel::Low => 1,
            GraphicsLevel::High => usize::MAX,
        };
        if let Some(planes) = cap_array(wakes, "planes", keep) {
            let mut wakes_patch = Map::new();
            wakes_patch.insert("planes".into(), planes);
            patch.insert("wakes".into(), Value::Object(wakes_patch));
        }
    }
    if let Some(beams) = object(profile, "beams") {
        let mut beams_patch = Map::new();
        for (key, default) in [("motes", 18.0), ("arcs", 4.0), ("sparks", 14.0)] {
            let n = num_or(beams, key, default);
            put_cheaper(&mut beams_patch, key, n, (n * counts).round().max(1.0));
        }
        put_obj(patch, "beams", beams_patch);
    }
}

/// How many crew are drawn, and how far away.
fn crew(profile: &Value, level: GraphicsLevel, patch: &mut Map<String, Value>) {
    let Some(deck) = object(profile, "deckhands") else { return };
    let (count_factor, distance_factor) = match level {
        GraphicsLevel::Medium => (0.5, 0.75),
        GraphicsLevel::Low => (0.25, 0.5),
        GraphicsLevel::High => (1.0, 1.0),
    };
    let mut deck_patch = Map::new();
    for (key, default) in [("per_ship", 60.0), ("per_scenery", 150.0)] {
        let n = num_or(deck, key, default);
        put_cheaper(&mut deck_patch, key, n, (n * count_factor).round().max(1.0));
    }
    for (key, default) in [("range", 160.0), ("lod_distance", 45.0)] {
        let n = num_or(deck, key, default);
        put_cheaper(&mut deck_patch, key, n, (n * distance_factor).max(1.0));
    }
    put_obj(patch, "deckhands", deck_patch);
}

/// Contact shadows, and at Low the screen-space ambient occlusion. Bloom, vignette and fringing stay as authored.
fn screen(profile: &Value, level: GraphicsLevel, patch: &mut Map<String, Value>) {
    let Some(cam) = object(profile, "camera") else { return };
    let mut cam_patch = Map::new();
    if cam.get("contact_shadows").and_then(Value::as_bool) == Some(true) {
        cam_patch.insert("contact_shadows".into(), Value::Bool(false));
    }
    if level == GraphicsLevel::Low && cam.get("ssao").and_then(Value::as_bool) == Some(true) {
        cam_patch.insert("ssao".into(), Value::Bool(false));
    }
    put_obj(patch, "camera", cam_patch);
}

fn cheapen_nebula_rules(neb: &Value, level: GraphicsLevel) -> Option<Value> {
    let mut rules = neb.get("rules")?.as_array()?.clone();
    let mut changed = false;
    for rule in &mut rules {
        let Some(obj) = rule.as_object_mut() else { continue };
        let steps = num_or(obj, "steps", 16.0);
        let next = match level {
            GraphicsLevel::Low => 4.0,
            GraphicsLevel::Medium => (steps * 0.6).round().clamp(4.0, 24.0),
            GraphicsLevel::High => steps,
        };
        if cheaper(steps, next).is_some() {
            obj.insert("steps".into(), json_num(next));
            changed = true;
        }
        let lights_the_gas = obj.contains_key("light_steps") || obj.get("replace").and_then(Value::as_bool) == Some(true);
        if lights_the_gas {
            let light = num_or(obj, "light_steps", 2.0);
            let next = match level {
                GraphicsLevel::Low => 0.0,
                GraphicsLevel::Medium => light.min(1.0),
                GraphicsLevel::High => light,
            };
            if cheaper(light, next).is_some() {
                obj.insert("light_steps".into(), json_num(next));
                changed = true;
            }
        }
    }
    changed.then(|| Value::Array(rules))
}

/// `count` keys, and nothing else (shake in particular stays). A count of at least 1 does not fall to zero.
fn scale_counts(v: &mut Value, factor: f64) -> bool {
    match v {
        Value::Object(map) => {
            let mut changed = false;
            if let Some(n) = map.get("count").and_then(Value::as_f64) {
                let next = (n * factor).round().max(if n >= 1.0 { 1.0 } else { 0.0 });
                if cheaper(n, next).is_some() {
                    map.insert("count".into(), json_num(next));
                    changed = true;
                }
            }
            for (k, child) in map.iter_mut() {
                if k != "count" && k != "shake" {
                    changed |= scale_counts(child, factor);
                }
            }
            changed
        }
        Value::Array(items) => items.iter_mut().fold(false, |changed, item| changed | scale_counts(item, factor)),
        _ => false,
    }
}

fn scale_share(profile: &Value, patch: &mut Map<String, Value>, block: &str, factor: f64) {
    let Some(obj) = object(profile, block) else { return };
    let n = num_or(obj, "particles", 1.0);
    let mut block_patch = Map::new();
    put_cheaper(&mut block_patch, "particles", n, n * factor);
    put_obj(patch, block, block_patch);
}

fn clear_light_shadows(lights: &Value) -> Option<Value> {
    let arr = lights.as_array()?;
    if !arr.iter().any(|l| l.get("shadows").and_then(Value::as_bool) == Some(true)) {
        return None;
    }
    let mut arr = arr.clone();
    for light in &mut arr {
        if light.get("shadows").and_then(Value::as_bool) == Some(true)
            && let Some(obj) = light.as_object_mut()
        {
            obj.insert("shadows".into(), Value::Bool(false));
        }
    }
    Some(Value::Array(arr))
}

fn cap_array(block: &Value, key: &str, keep: usize) -> Option<Value> {
    let arr = block.get(key)?.as_array()?;
    (arr.len() > keep).then(|| Value::Array(arr.iter().take(keep).cloned().collect()))
}

fn object<'a>(profile: &'a Value, key: &str) -> Option<&'a Value> {
    profile.get(key).filter(|v| v.is_object())
}

fn num_or(v: &impl IndexNum, key: &str, default: f64) -> f64 {
    v.index_num(key).unwrap_or(default)
}

trait IndexNum {
    fn index_num(&self, key: &str) -> Option<f64>;
}

impl IndexNum for Value {
    fn index_num(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(Value::as_f64)
    }
}

impl IndexNum for Map<String, Value> {
    fn index_num(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(Value::as_f64)
    }
}

fn cheaper(current: f64, next: f64) -> Option<f64> {
    (next < current - 1e-4).then_some(next)
}

fn put_cheaper(obj: &mut Map<String, Value>, key: &str, current: f64, next: f64) {
    if let Some(n) = cheaper(current, next) {
        obj.insert(key.into(), json_num(n));
    }
}

fn put_obj(patch: &mut Map<String, Value>, key: &str, obj: Map<String, Value>) {
    if !obj.is_empty() {
        patch.insert(key.into(), Value::Object(obj));
    }
}

fn json_num(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 1e15 { Value::from(n as i64) } else { serde_json::Number::from_f64(n).map(Value::Number).unwrap_or(Value::from(0)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{GraphicsGroup, GraphicsLevel};

    fn remaster() -> Value {
        serde_json::from_str(include_str!("../../../mods/remaster/data/render/look.json")).unwrap()
    }

    fn apply(profile: &Value, levels: [GraphicsLevel; 5]) -> Value {
        let mut v = profile.clone();
        merge_over(&mut v, &levels);
        v
    }

    fn all(level: GraphicsLevel) -> [GraphicsLevel; 5] {
        [level; 5]
    }

    fn only(group: GraphicsGroup, level: GraphicsLevel) -> [GraphicsLevel; 5] {
        let mut levels = all(GraphicsLevel::High);
        levels[group as usize] = level;
        levels
    }

    /// Paths whose value changed. An array whose length changed is one path (the sky's layers, the wake's ribbons).
    fn changed_paths(before: &Value, after: &Value) -> Vec<String> {
        let mut out = vec![];
        diff(before, after, "", &mut out);
        out
    }

    fn diff(before: &Value, after: &Value, prefix: &str, out: &mut Vec<String>) {
        match (before, after) {
            (Value::Object(a), Value::Object(b)) => {
                let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
                keys.sort();
                keys.dedup();
                for k in keys {
                    let path = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                    match (a.get(k), b.get(k)) {
                        (Some(x), Some(y)) if x == y => {}
                        (Some(x), Some(y)) => diff(x, y, &path, out),
                        _ => out.push(path),
                    }
                }
            }
            (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
                for (i, (x, y)) in a.iter().zip(b).enumerate() {
                    if x != y {
                        diff(x, y, &format!("{prefix}[{i}]"), out);
                    }
                }
            }
            _ if before != after => out.push(prefix.to_string()),
            _ => {}
        }
    }

    /// A changed path has to be one of the cost keys. Comfort and art direction are not in this list.
    fn is_cost_path(path: &str) -> bool {
        const EXACT: &[&str] = &[
            "sun.shadows",
            "sun.shadow_distance",
            "sun.cascades",
            "sun.shadow_map",
            "placed_lights.budget",
            "placed_lights.clusters",
            "sky_light",
            "smoke.soft",
            "lit_smoke",
            "tracers.particles",
            "engines.particles",
            "beams.motes",
            "beams.arcs",
            "beams.sparks",
            "deckhands.per_ship",
            "deckhands.per_scenery",
            "deckhands.range",
            "deckhands.lod_distance",
            "camera.contact_shadows",
            "camera.ssao",
            "sky.near",
            "wakes.planes",
            "black_holes.volume.steps",
        ];
        EXACT.contains(&path)
            || (path.starts_with("lights[") && path.ends_with("].shadows"))
            || (path.starts_with("nebulae.rules[") && (path.ends_with("].steps") || path.ends_with("].light_steps")))
            || (path.starts_with("bursts.") && path.ends_with(".count"))
    }

    #[test]
    fn every_look_block_has_a_group() {
        let profile = remaster();
        let keys: Vec<&str> = profile.as_object().unwrap().keys().map(String::as_str).collect();
        let mut seen = std::collections::BTreeSet::new();
        for (name, _) in BLOCKS {
            assert!(seen.insert(*name), "BLOCKS lists `{name}` twice");
            assert!(keys.contains(name), "BLOCKS names `{name}`, which the look profile does not have");
        }
        for key in &keys {
            // The comfort list names player toggles. It is not a drawing block and not a quality group.
            if *key == "comfort" {
                continue;
            }
            assert!(BLOCKS.iter().any(|(name, _)| name == key), "look profile block `{key}` has no graphics group; add it to BLOCKS");
        }
        for group in GraphicsGroup::ALL {
            assert!(BLOCKS.iter().any(|(_, g)| *g == group), "{group:?} has no blocks");
        }
    }

    #[test]
    fn high_writes_nothing_and_a_missing_block_stays_missing() {
        let profile = remaster();
        assert_eq!(apply(&profile, all(GraphicsLevel::High)), profile, "High is the authored profile");
        let bare = serde_json::json!({"flags": {"flutter": 1.0}, "camera": {"bloom": 0.2}});
        assert_eq!(apply(&bare, all(GraphicsLevel::Low)), bare, "no block is added, and comfort keys are not written");
        let sun = serde_json::json!({"sun": {"shadows": true, "color": [1.0, 0.0, 0.0]}, "camera": {"bloom": 0.2, "contact_shadows": true}});
        let low = apply(&sun, all(GraphicsLevel::Low));
        assert_eq!(low["sun"]["shadows"], serde_json::json!(false));
        assert_eq!(low["sun"]["color"], serde_json::json!([1.0, 0.0, 0.0]), "sun colour is not a cost key");
        assert_eq!(low["camera"]["bloom"], serde_json::json!(0.2));
        assert_eq!(low["camera"]["contact_shadows"], serde_json::json!(false));
        assert!(low.get("nebulae").is_none() && low.get("deckhands").is_none() && low.get("smoke").is_none(), "a preset never switches a block on");
    }

    #[test]
    fn each_preset_changes_only_its_cost_keys() {
        let profile = remaster();
        for level in [GraphicsLevel::Low, GraphicsLevel::Medium] {
            let merged = apply(&profile, all(level));
            let paths = changed_paths(&profile, &merged);
            assert!(!paths.is_empty(), "{level:?} should turn some cost down");
            for path in &paths {
                assert!(is_cost_path(path), "{level:?} changed `{path}`, which is not a cost key");
            }
            assert_eq!(merged["camera"]["bloom"], profile["camera"]["bloom"]);
            assert_eq!(merged["camera"]["vignette"], profile["camera"]["vignette"]);
            assert_eq!(merged["camera"]["aberration"], profile["camera"]["aberration"]);
            assert_eq!(merged["camera"]["aberration_pulse"], profile["camera"]["aberration_pulse"]);
            assert_eq!(merged["sun"]["color"], profile["sun"]["color"]);
            assert_eq!(merged["sun"]["intensity"], profile["sun"]["intensity"]);
            assert_eq!(merged["fx_gain"], profile["fx_gain"]);
            assert_eq!(merged["bursts"]["effects"][1]["shake"], profile["bursts"]["effects"][1]["shake"], "shake is comfort, not a quality key");
        }
        let crew_only = apply(&profile, only(GraphicsGroup::Crew, GraphicsLevel::Low));
        for path in changed_paths(&profile, &crew_only) {
            assert!(path.starts_with("deckhands."), "{path} changed with only the crew group set");
        }
    }

    #[test]
    fn low_and_high_on_the_remaster_look_parse_to_the_expected_look() {
        use crate::render::Look;
        let profile = remaster();
        let high = Look::parse(&apply(&profile, all(GraphicsLevel::High)));
        let authored = Look::parse(&profile);
        assert_eq!(high, authored, "High leaves the Look as authored");

        let low_json = apply(&profile, all(GraphicsLevel::Low));
        let low = Look::parse(&low_json);
        assert!(!low.shadows && low.sky_light == 0.0 && !low.lit_smoke && !low.contact_shadows);
        assert_eq!(low.placed_lights.as_ref().map(|b| (b.budget, b.clusters)), Some((32, 4)));
        assert!(low.lights.iter().all(|l| !l.shadows));
        assert!(low.sun_color == authored.sun_color && low.sun_intensity == authored.sun_intensity);
        assert_eq!((low.bloom, low.vignette, low.aberration, low.aberration_pulse), (authored.bloom, authored.vignette, authored.aberration, authored.aberration_pulse));
        let rules = &low.nebulae.as_ref().unwrap().rules;
        assert!(rules.iter().all(|r| r.steps == 4.0 && r.light_steps == 0.0));
        let shakes = |look: &Look| look.bursts.as_ref().unwrap().rules.iter().map(|r| r.shake).collect::<Vec<_>>();
        assert_eq!(shakes(&low), shakes(&authored), "camera shake is comfort, not a quality key");
        assert_eq!(low.black_holes.as_ref().unwrap().volume.map(|(_, steps)| steps), Some(8.0));
        assert_eq!(low_json["sky"]["near"].as_array().map(Vec::len), Some(1));
        assert_eq!(low.smoke.as_ref().map(|s| s.soft), Some(0.0));
        assert_eq!(low.bursts.as_ref().and_then(|b| b.motes.as_ref()).map(|p| p.count), Some(122));
        assert_eq!(low_json["bursts"]["effects"][1]["sparks"]["count"], serde_json::json!(25));
        assert_eq!(low_json["bursts"]["impact_materials"][0]["splinters"]["count"], serde_json::json!(3));
        assert!((low.tracers.as_ref().unwrap().particles - 0.1375).abs() < 1e-4);
        assert_eq!(low.wakes.as_ref().map(|w| w.planes.len()), Some(1));
        assert_eq!((low.beams.as_ref().unwrap().motes, low.beams.as_ref().unwrap().arcs, low.beams.as_ref().unwrap().sparks), (6, 1, 5));
        let crew = low.deckhands.as_ref().unwrap();
        assert_eq!((crew.per_ship, crew.per_scenery), (15, 38));
        assert!((crew.range - 85.0).abs() < 1e-3 && (crew.lod_distance - 22.5).abs() < 1e-3);
        assert_eq!(crew.outfits.len(), authored.deckhands.as_ref().unwrap().outfits.len(), "outfits are not a cost key");

        let medium = Look::parse(&apply(&profile, all(GraphicsLevel::Medium)));
        assert!(medium.shadows && medium.sky_light == authored.sky_light && medium.lit_smoke);
        assert_eq!((medium.shadow_distance, medium.shadow_cascades, medium.shadow_map), (400.0, 2, 1024));
        assert_eq!(medium.placed_lights.as_ref().map(|b| (b.budget, b.clusters)), Some((64, 8)));
        assert!(medium.lights.iter().all(|l| !l.shadows));
        assert!(!medium.contact_shadows && medium.bloom == authored.bloom);
        assert!(medium.nebulae.as_ref().unwrap().rules.iter().all(|r| r.steps == 12.0 && r.light_steps == 1.0));
        assert_eq!(medium.black_holes.as_ref().unwrap().volume.map(|(_, steps)| steps), Some(20.0));
        assert_eq!(medium.smoke.as_ref().map(|s| s.soft), Some(1.0));
        assert_eq!(medium.bursts.as_ref().and_then(|b| b.motes.as_ref()).map(|p| p.count), Some(210));
        assert_eq!(medium.wakes.as_ref().map(|w| w.planes.len()), Some(2));
        assert_eq!(medium.deckhands.as_ref().map(|d| d.per_ship), Some(30));
        assert!((medium.deckhands.as_ref().unwrap().range - 127.5).abs() < 1e-3);
    }

    #[test]
    fn the_note_follows_the_apply_point() {
        assert_eq!(Apply::Restart.note(), "Applies after restart.");
        assert_eq!(apply_note(), APPLY.note());
    }

    /// The compare key swaps the look and nothing the simulation owns: the same ship, twice, one copy flipped to classic
    /// and back, matches the copy that never flipped.
    #[test]
    fn the_compare_key_does_not_change_simulation_state() {
        use crate::combat::Health;
        use crate::render::Look;
        use crate::{Ship, Side};
        use bevy::ecs::system::RunSystemOnce;
        use bevy::prelude::*;

        fn world(remaster: bool) -> App {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins).init_resource::<ButtonInput<KeyCode>>();
            let authored = Look::parse(&serde_json::json!({"camera": {"bloom": 0.4}, "sails": {}, "sun": {"shadows": true}}));
            app.insert_resource(authored.clone())
                .insert_resource(Compare::new(authored))
                .insert_resource(super::super::kit::Showing::default())
                .insert_resource(crate::menu::Settings { remaster: remaster.then_some(true), ..crate::menu::Settings::default() })
                .insert_resource(crate::bindings::Bindings::default())
                .insert_resource(crate::flag::Cloth { flutter: 1.0, lit: true, wind: true });
            let ship = Ship::new(0, Side::Player);
            app.world_mut().spawn((
                ship,
                crate::ship::TargetSlot::default(),
                Transform::from_xyz(3.0, 4.0, 5.0),
                Health { sections: vec![40.0, 12.0], core: 90.0, destroyed: false },
            ));
            app
        }
        fn snapshot(app: &mut App) -> (Vec3, f32, f32, usize, Vec<f32>, f32, bool) {
            let world = app.world_mut();
            let (tf, ship, health) = world.query::<(&Transform, &Ship, &Health)>().single(world).unwrap();
            (tf.translation, ship.heading, ship.speed, ship.waypoints.len(), health.sections.clone(), health.core, health.destroyed)
        }
        let mut held = world(true);
        let mut plain = world(true);
        let before = snapshot(&mut held);
        held.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyL);
        held.world_mut().run_system_once(compare_key).unwrap();
        assert!(held.world().resource::<Compare>().classic);
        assert!(held.world().resource::<Look>().sails.is_none() && held.world().resource::<Look>().bloom == 0.0 && !held.world().resource::<Look>().shadows);
        assert_eq!(*held.world().resource::<crate::flag::Cloth>(), crate::flag::Cloth::default(), "flag cloth follows the classic picture");
        assert_eq!(snapshot(&mut held), before, "classic compare does not move or damage the ship");
        held.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::KeyL);
        held.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyL);
        held.world_mut().run_system_once(compare_key).unwrap();
        assert!(!held.world().resource::<Compare>().classic);
        assert!(held.world().resource::<Look>().sails.is_some() && held.world().resource::<Look>().bloom == 0.4);
        assert_eq!(snapshot(&mut held), snapshot(&mut plain), "back on Remaster, the ship still matches a battle that never flipped");

        let mut off = world(false);
        let off_before = off.world().resource::<Look>().clone();
        off.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyL);
        off.world_mut().run_system_once(compare_key).unwrap();
        assert!(!off.world().resource::<Compare>().classic && *off.world().resource::<Look>() == off_before, "Remaster off: the key is inert");
    }

    /// Flip to classic and back: the sail material, the sail mesh and a profile-only entity match the picture from before the first flip.
    #[test]
    fn a_flip_back_restores_the_render_state() {
        use super::super::kit::{MeshPair, ProfileOnly, Showing};
        use super::super::sails::SailMaterial;
        use super::super::surfaces::Restyled;
        use crate::render::Look;
        use bevy::prelude::*;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<ButtonInput<KeyCode>>();
        let retail_mat = Handle::<StandardMaterial>::default();
        let styled_mat = Handle::<SailMaterial>::default();
        let retail_mesh = Handle::<Mesh>::default();
        let styled_mesh = Handle::<Mesh>::Uuid(bevy::asset::uuid::Uuid::from_u128(1), std::marker::PhantomData);
        let sail = app
            .world_mut()
            .spawn((
                MeshMaterial3d(styled_mat.clone()),
                Restyled { original: retail_mat.clone(), styled: styled_mat.clone(), ship: None },
                Mesh3d(styled_mesh.clone()),
                MeshPair { retail: retail_mesh.clone(), styled: styled_mesh.clone() },
            ))
            .id();
        let extra = app.world_mut().spawn((Visibility::Visible, ProfileOnly { shown: Visibility::Visible })).id();
        app.insert_resource(Showing::default()).insert_resource(Compare::new(Look::parse(&serde_json::json!({"sails": {}}))));
        app.add_systems(Update, (super::super::surfaces::present_restyled::<SailMaterial>, present_meshes, hide_profile_only));

        let picture = |app: &mut App, sail: Entity, extra: Entity| {
            let sail_mat = app.world().entity(sail).get::<MeshMaterial3d<SailMaterial>>().map(|m| m.0.clone());
            let retail = app.world().entity(sail).get::<MeshMaterial3d<StandardMaterial>>().map(|m| m.0.clone());
            let mesh = app.world().entity(sail).get::<Mesh3d>().map(|m| m.0.clone());
            let vis = app.world().entity(extra).get::<Visibility>().copied();
            (sail_mat.is_some(), retail.is_some(), mesh, vis)
        };
        // The first pass records "already Remaster" and changes nothing.
        app.update();
        let before = picture(&mut app, sail, extra);

        app.world_mut().resource_mut::<Showing>().classic = true;
        app.update();
        let classic = picture(&mut app, sail, extra);
        assert_eq!(classic, (false, true, Some(retail_mesh.clone()), Some(Visibility::Hidden)), "classic wears the retail sail and hides the extra");

        app.world_mut().resource_mut::<Showing>().classic = false;
        app.update();
        assert_eq!(picture(&mut app, sail, extra), before, "flipping back restores the Remaster picture");
    }
}
