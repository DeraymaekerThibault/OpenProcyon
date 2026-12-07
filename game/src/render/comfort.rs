//! Not retail: comfort toggles over a render profile. Drawing only. This does not read or write simulation state.
//!
//! Options > Comfort (`menu::Settings`) is separate from the quality groups in [`super::graphics`]. Each toggle is on
//! until the player turns it off. The profile's `comfort` object names the keys that toggle owns. Turning one off writes
//! zero to those keys. A profile with no `comfort` object is left as authored, and a later full-screen flash joins the
//! list instead of needing a new row.
//!
//! The zeros are applied when a battle starts ([`on_battle`], and again when that battle is restarted), by replacing
//! the [`Look`](super::Look) the camera reads the next time it is styled. They are not applied when the toggle is
//! clicked, and not only when the game is launched again.

use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::{ChromaticAberration, Vignette};
use bevy::prelude::*;
use serde_json::Value;

use super::Look;

/// The profile this launch loaded, after the quality merge and before comfort. Battles parse a copy of it.
#[derive(Resource, Clone)]
pub struct AuthoredProfile {
    pub json: Value,
    /// Where block shaders were checked at launch. None skips that check (tests).
    pub shaders: Option<std::path::PathBuf>,
}

/// The line under the Comfort options.
pub fn apply_note() -> &'static str {
    "Applies at the next battle."
}

/// Shown while Graphics has Remaster off. The toggles still save; this launch has no profile to change.
pub fn classic_note() -> &'static str {
    "Remaster is off, so this battle stays classic."
}

/// Writes zero to every key the toggles in `off` own (`comfort.<name>` lists paths). `off` empty, or no `comfort`
/// object, leaves `profile` unchanged. A missing path is skipped. Strings (an event's `match`) stay.
pub fn zero_owned(profile: &mut Value, off: &[&str]) {
    let paths = owned_paths(profile, off);
    for path in paths {
        zero_path(profile, &path);
    }
}

/// The look a battle should use: `profile` with the off toggles zeroed, then parsed.
pub fn look_for(profile: &AuthoredProfile, off: &[&str]) -> Look {
    let mut json = profile.json.clone();
    zero_owned(&mut json, off);
    let look = Look::parse(&json);
    match &profile.shaders {
        Some(root) => look.with_shaders(root),
        None => look,
    }
}

/// Entering a battle. The camera is styled afterwards, in Update, from the look this installs.
pub(super) fn on_battle(world: &mut World) {
    apply_comfort(world);
}

/// Installs the saved comfort choices on the running look and drops the post effects the camera rebuilds from it.
/// Also queued when a battle restarts in place (`scenario::restart`).
pub fn apply_comfort(world: &mut World) {
    let Some(profile) = world.get_resource::<AuthoredProfile>().cloned() else { return };
    let off = world.get_resource::<crate::menu::Settings>().map(|s| s.comfort_off()).unwrap_or_default();
    let next = look_for(&profile, &off);
    {
        let Some(mut look) = world.get_resource_mut::<Look>() else { return };
        *look = next.clone();
    }
    if let Some(mut compare) = world.get_resource_mut::<super::graphics::Compare>() {
        compare.show_battle(next);
    }
    if let Some(mut showing) = world.get_resource_mut::<super::kit::Showing>() {
        showing.classic = false;
    }
    if off.contains(&"shake")
        && let Some(mut parts) = world.get_resource_mut::<super::bursts::Particles>()
    {
        parts.shake = 0.0;
    }
    let mut cams = world.query_filtered::<(Entity, &bevy::camera::RenderTarget), With<Camera3d>>();
    let ids: Vec<Entity> = cams.iter(world).filter(|(_, target)| !matches!(target, bevy::camera::RenderTarget::Image(_))).map(|(e, _)| e).collect();
    for id in ids {
        world.entity_mut(id).remove::<(Bloom, Vignette, ChromaticAberration, super::Styled)>();
    }
}

fn owned_paths(profile: &Value, off: &[&str]) -> Vec<String> {
    let Some(list) = profile.get("comfort").and_then(Value::as_object) else { return Vec::new() };
    let mut paths = Vec::new();
    for name in off {
        let Some(entries) = list.get(*name).and_then(Value::as_array) else { continue };
        for entry in entries {
            if let Some(path) = entry.as_str() {
                paths.push(path.to_string());
            }
        }
    }
    paths
}

/// `camera.bloom` one key, `effects[].shake` every element, `skies.*.flash` every object value. The last step
/// sets a number to 0, or every number under an object or array.
fn zero_path(value: &mut Value, path: &str) {
    if path.is_empty() {
        zero_numbers(value);
        return;
    }
    let (token, rest) = match path.split_once('.') {
        Some((head, tail)) => (head, tail),
        None => (path, ""),
    };
    if token == "*" || token == "[]" {
        fan(value, rest);
        return;
    }
    if let Some(key) = token.strip_suffix("[]") {
        if let Some(child) = value.get_mut(key) {
            fan(child, rest);
        }
        return;
    }
    if let Some(child) = value.get_mut(token) {
        zero_path(child, rest);
    }
}

fn fan(value: &mut Value, rest: &str) {
    match value {
        Value::Array(items) => {
            for item in items {
                zero_path(item, rest);
            }
        }
        Value::Object(map) => {
            for child in map.values_mut() {
                zero_path(child, rest);
            }
        }
        _ => {}
    }
}

fn zero_numbers(value: &mut Value) {
    match value {
        Value::Number(_) => *value = Value::from(0),
        Value::Array(items) => {
            for item in items {
                zero_numbers(item);
            }
        }
        Value::Object(map) => {
            for child in map.values_mut() {
                zero_numbers(child);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::Health;
    use crate::menu::{ComfortToggle, Screen, Setting, Settings};
    use bevy::state::app::StatesPlugin;
    use serde_json::json;

    fn list() -> Value {
        json!({
            "shake": ["bursts.effects[].shake"],
            "fringe": ["camera.aberration", "camera.aberration_pulse"],
            "vignette": ["camera.vignette"],
            "bloom": ["camera.bloom"],
            "flashes": ["sky.flash", "sky.events", "sky.skies.*.flash", "sky.skies.*.events", "nebulae.rules[].flash", "nebulae.bolt.brightness"]
        })
    }

    fn sample() -> Value {
        json!({
            "camera": {"bloom": 0.4, "bloom_threshold": 1.0, "vignette": 0.25, "aberration": 0.01, "aberration_pulse": 0.02, "saturation": 1.1},
            "bursts": {"effects": [
                {"match": "Explosion_Huge", "shake": 1.6, "flash": {"size": 16}},
                {"match": "Fire", "shake": 0.4, "every": 0.2}
            ]},
            "sky": {
                "flash": {"color": [0.65, 0.78, 1.0], "strength": 0.25, "seconds": 0.24, "reach": 240},
                "events": [{"match": "Explosion_Huge", "color": [1.0, 0.55, 0.25], "strength": 1.2, "seconds": 1.2}],
                "skies": {"skybox_06": {"flash": {"strength": 0.5}, "base": {"breath": 0.12}}}
            },
            "nebulae": {
                "bolt": {"brightness": 2.2, "width": 0.9},
                "rules": [{"match": "SolarStorm", "flash": 1.4, "density": 0.75}, {"match": "Nebula", "flash": 3.0, "density": 1.1}]
            },
            "comfort": list()
        })
    }

    fn off(profile: &Value, name: &str) -> Value {
        let mut v = profile.clone();
        zero_owned(&mut v, &[name]);
        v
    }

    #[test]
    fn defaults_and_a_profile_without_a_list_are_unchanged() {
        let profile = sample();
        assert_eq!(off(&profile, "no-such-toggle"), profile, "an unknown toggle writes nothing");
        let mut all_on = profile.clone();
        zero_owned(&mut all_on, &[]);
        assert_eq!(all_on, profile, "every toggle on writes nothing");

        let mut bare = json!({"camera": {"bloom": 0.2, "vignette": 0.3}, "bursts": {"effects": [{"match": "X", "shake": 1.0}]}});
        let before = bare.clone();
        zero_owned(&mut bare, &["shake", "fringe", "vignette", "bloom", "flashes"]);
        assert_eq!(bare, before, "no comfort list: the profile stays as authored");
    }

    #[test]
    fn each_toggle_zeroes_only_its_keys() {
        let profile = sample();

        let shake = off(&profile, "shake");
        assert_eq!(shake["bursts"]["effects"][0]["shake"], json!(0));
        assert_eq!(shake["bursts"]["effects"][1]["shake"], json!(0));
        assert_eq!(shake["bursts"]["effects"][0]["flash"]["size"], json!(16), "a local flash is not camera shake");
        assert_eq!(shake["camera"], profile["camera"]);
        assert_eq!(shake["sky"], profile["sky"]);
        assert_eq!(shake["nebulae"], profile["nebulae"]);

        let fringe = off(&profile, "fringe");
        assert_eq!(fringe["camera"]["aberration"], json!(0));
        assert_eq!(fringe["camera"]["aberration_pulse"], json!(0));
        assert_eq!(fringe["camera"]["bloom"], json!(0.4));
        assert_eq!(fringe["camera"]["vignette"], json!(0.25));
        assert_eq!(fringe["camera"]["saturation"], json!(1.1));
        assert_eq!(fringe["bursts"], profile["bursts"]);

        let vignette = off(&profile, "vignette");
        assert_eq!(vignette["camera"]["vignette"], json!(0));
        assert_eq!(vignette["camera"]["bloom"], json!(0.4));
        assert_eq!(vignette["bursts"], profile["bursts"]);

        let bloom = off(&profile, "bloom");
        assert_eq!(bloom["camera"]["bloom"], json!(0));
        assert_eq!(bloom["camera"]["bloom_threshold"], json!(1.0), "the threshold is not the strength");
        assert_eq!(bloom["camera"]["vignette"], json!(0.25));
        assert_eq!(bloom["sky"], profile["sky"]);

        let flashes = off(&profile, "flashes");
        assert_eq!(flashes["sky"]["flash"]["strength"], json!(0));
        assert_eq!(flashes["sky"]["flash"]["color"], json!([0, 0, 0]));
        assert_eq!(flashes["sky"]["events"][0]["strength"], json!(0));
        assert_eq!(flashes["sky"]["events"][0]["match"], "Explosion_Huge", "the event still names its effect");
        assert_eq!(flashes["sky"]["skies"]["skybox_06"]["flash"]["strength"], json!(0));
        assert_eq!(flashes["sky"]["skies"]["skybox_06"]["base"]["breath"], json!(0.12), "a per-sky accent that is not a flash stays");
        assert_eq!(flashes["nebulae"]["rules"][0]["flash"], json!(0));
        assert_eq!(flashes["nebulae"]["rules"][1]["flash"], json!(0));
        assert_eq!(flashes["nebulae"]["rules"][0]["density"], json!(0.75));
        assert_eq!(flashes["nebulae"]["bolt"]["brightness"], json!(0));
        assert_eq!(flashes["nebulae"]["bolt"]["width"], json!(0.9));
        assert_eq!(flashes["camera"], profile["camera"]);
        assert_eq!(flashes["bursts"], profile["bursts"]);
        assert_eq!(flashes["comfort"], profile["comfort"], "the list itself is not a flash");
    }

    #[test]
    fn the_shipped_remaster_list_zeroes_flashes_and_quality_does_not() {
        let mut profile: Value = serde_json::from_str(include_str!("../../../mods/remaster/data/render/look.json")).unwrap();
        let bloom = profile["camera"]["bloom"].clone();
        let shake = profile["bursts"]["effects"].as_array().unwrap().iter().find(|e| e["match"] == "Explosion_Huge").unwrap()["shake"].clone();
        assert!(shake.as_f64().unwrap() > 0.0);
        zero_owned(&mut profile, &["flashes"]);
        assert_eq!(profile["camera"]["bloom"], bloom);
        assert_eq!(profile["sky"]["flash"]["strength"], json!(0));
        assert_eq!(profile["sky"]["events"][0]["strength"], json!(0));
        assert_eq!(profile["sky"]["events"][0]["match"], "Explosion_Huge");
        assert_eq!(profile["nebulae"]["rules"][0]["flash"], json!(0));
        assert_eq!(profile["nebulae"]["bolt"]["brightness"], json!(0));
        let shake_after = profile["bursts"]["effects"].as_array().unwrap().iter().find(|e| e["match"] == "Explosion_Huge").unwrap()["shake"].clone();
        assert_eq!(shake_after, shake, "shake is not a screen flash");

        let mut low: Value = serde_json::from_str(include_str!("../../../mods/remaster/data/render/look.json")).unwrap();
        let comfort = low["comfort"].clone();
        super::super::graphics::merge_over(&mut low, &[crate::menu::GraphicsLevel::Low; 5]);
        assert_eq!(low["comfort"], comfort, "quality groups do not write the comfort list");
        assert_eq!(low["camera"]["bloom"], bloom);
        assert_eq!(low["camera"]["vignette"], json!(0.25));
    }

    #[test]
    fn the_look_changes_at_the_next_battle_and_simulation_does_not() {
        let profile = sample();
        let authored = Look::parse(&profile);
        let mut settings = Settings::default();
        for toggle in ComfortToggle::ALL {
            settings.step(Setting::Comfort(toggle));
        }
        assert_eq!(settings.comfort_off().len(), 5);

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<Screen>()
            .insert_resource(AuthoredProfile { json: profile.clone(), shaders: None })
            .insert_resource(authored.clone())
            .insert_resource(settings)
            .insert_resource(super::super::graphics::Compare::new(authored.clone()))
            .insert_resource(super::super::kit::Showing::default())
            .init_resource::<super::super::bursts::Particles>()
            .add_systems(OnEnter(Screen::Battle), on_battle)
            .add_systems(Update, super::super::camera);
        let ship = app.world_mut().spawn(Health { sections: vec![3.0], core: 9.0, destroyed: false }).id();
        app.world_mut().resource_mut::<super::super::bursts::Particles>().shake = 4.0;
        app.world_mut().spawn((Camera3d::default(), Camera::default(), bevy::camera::RenderTarget::default(), GlobalTransform::default()));

        app.update();
        assert_eq!(app.world().resource::<Look>().bloom, 0.4, "still in the menu: the toggle has not applied");
        let mut blooms = app.world_mut().query::<&Bloom>();
        assert!(blooms.iter(app.world()).next().is_some(), "the menu camera was styled with bloom");
        let health = health_of(&app, ship);

        app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Battle);
        app.update();

        let look = app.world().resource::<Look>();
        assert_eq!(look.bloom, 0.0);
        assert_eq!(look.vignette, 0.0);
        assert_eq!((look.aberration, look.aberration_pulse), (0.0, 0.0));
        assert_eq!(look.saturation, 1.1, "grading is not a comfort toggle");
        assert_eq!(look.bloom_threshold, 1.0);
        let bursts = look.bursts.as_ref().unwrap();
        assert!(bursts.rules.iter().all(|r| r.shake == 0.0));
        assert_eq!(bursts.rules[0].parts.iter().find(|(k, _)| *k == super::super::bursts::Kind::Flash).unwrap().1.size, 16.0);
        let sky = look.sky.as_ref().unwrap();
        assert_eq!(sky.flash.strength, 0.0);
        assert_eq!(sky.events[0].strength, 0.0);
        assert_eq!(sky.for_sky("skybox_06").flash.strength, 0.0);
        assert!((sky.for_sky("skybox_06").base.unwrap().breath - 0.12).abs() < 1e-4);
        let neb = look.nebulae.as_ref().unwrap();
        assert!(neb.rules.iter().all(|r| r.flash == 0.0));
        assert_eq!(neb.rules[0].density, 0.75);
        assert_eq!(look.bolts.as_ref().unwrap().brightness, 0.0);
        assert!(!app.world().resource::<super::super::graphics::Compare>().classic);
        assert_eq!(app.world().resource::<super::super::graphics::Compare>().battle_look().bloom, 0.0);
        assert_eq!(app.world().resource::<super::super::bursts::Particles>().shake, 0.0);
        let mut blooms = app.world_mut().query::<&Bloom>();
        assert!(blooms.iter(app.world()).next().is_none(), "the battle camera is styled without bloom");
        let mut vignettes = app.world_mut().query::<&Vignette>();
        assert!(vignettes.iter(app.world()).next().is_none());
        assert_eq!(health_of(&app, ship), health, "comfort does not write ship state");
    }

    fn health_of(app: &App, ship: Entity) -> (Vec<f32>, f32, bool) {
        let h = app.world().get::<Health>(ship).unwrap();
        (h.sections.clone(), h.core, h.destroyed)
    }
}
