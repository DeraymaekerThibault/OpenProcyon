//! Not retail: comfort toggles over a parsed render profile. Drawing only. This does not read or write simulation state.
//!
//! Options > Comfort is separate from the quality groups in [`super::graphics`]. Each toggle is on until the player
//! turns it off. All on is the default and is not written to `settings.json`. After [`super::on_battle`] parses the
//! look, each toggle that is off sets its fields to zero. Those fields are the engine's, so this works for every
//! graphics mod with nothing for the mod to declare. The zeros apply when a battle starts, including a restart of
//! that battle, not when the toggle is clicked.

use bevy::prelude::*;

use super::Look;
use crate::menu::Settings;

/// The line under the Comfort options.
pub fn apply_note() -> &'static str {
    "Applies from the next battle."
}

/// Shown while the look is Classic. The toggles still save; this launch has no profile to change.
pub fn classic_note() -> &'static str {
    "Classic look"
}

/// Zeroes the fields of the toggles that are off, and clears a camera jolt already in progress.
pub fn apply(look: &mut Look, world: &mut World) {
    let off = world.get_resource::<Settings>().map(|s| s.comfort_off()).unwrap_or_default();
    mute(look, &off);
    if off.contains(&"shake")
        && let Some(mut parts) = world.get_resource_mut::<super::bursts::Particles>()
    {
        parts.shake = 0.0;
    }
}

/// Sets the fields named by `off` to zero. An unknown name, or a block the look does not have, changes nothing.
pub fn mute(look: &mut Look, off: &[&str]) {
    for name in off {
        match *name {
            "bloom" => look.bloom = 0.0,
            "vignette" => look.vignette = 0.0,
            "fringe" => {
                look.aberration = 0.0;
                look.aberration_pulse = 0.0;
            }
            "shake" => {
                if let Some(bursts) = look.bursts.as_mut() {
                    for rule in &mut bursts.rules {
                        rule.shake = 0.0;
                    }
                }
            }
            "flashes" => {
                if let Some(sky) = look.sky.as_mut() {
                    sky.mute_flashes();
                }
                if let Some(nebulae) = look.nebulae.as_mut() {
                    for rule in &mut nebulae.rules {
                        rule.flash = 0.0;
                    }
                }
                if let Some(bolts) = look.bolts.as_mut() {
                    bolts.brightness = 0.0;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::Health;
    use crate::menu::{ComfortToggle, Setting, Settings};
    use crate::render::graphics::AuthoredProfile;
    use serde_json::json;

    fn sample() -> Look {
        Look::parse(&json!({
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
            }
        }))
    }

    #[test]
    fn bloom_off_zeroes_only_bloom() {
        let mut look = sample();
        mute(&mut look, &["bloom"]);
        assert_eq!(look.bloom, 0.0);
        assert_eq!(look.bloom_threshold, 1.0);
        assert_eq!(look.vignette, 0.25);
        assert_eq!(look.saturation, 1.1);
        assert_eq!(look.bursts.as_ref().unwrap().rules[0].shake, 1.6);
    }

    #[test]
    fn vignette_off_zeroes_only_vignette() {
        let mut look = sample();
        mute(&mut look, &["vignette"]);
        assert_eq!(look.vignette, 0.0);
        assert_eq!(look.bloom, 0.4);
        assert_eq!((look.aberration, look.aberration_pulse), (0.01, 0.02));
    }

    #[test]
    fn fringe_off_zeroes_aberration_and_its_pulse() {
        let mut look = sample();
        mute(&mut look, &["fringe"]);
        assert_eq!((look.aberration, look.aberration_pulse), (0.0, 0.0));
        assert_eq!(look.bloom, 0.4);
        assert_eq!(look.vignette, 0.25);
        assert_eq!(look.saturation, 1.1);
    }

    #[test]
    fn shake_off_zeroes_burst_shake_only() {
        let mut look = sample();
        mute(&mut look, &["shake"]);
        let bursts = look.bursts.as_ref().unwrap();
        assert!(bursts.rules.iter().all(|r| r.shake == 0.0));
        assert_eq!(bursts.rules[0].parts.iter().find(|(k, _)| *k == super::super::bursts::Kind::Flash).unwrap().1.size, 16.0);
        assert_eq!(look.bloom, 0.4);
        assert_eq!(look.sky.as_ref().unwrap().flash.strength, 0.25);
    }

    #[test]
    fn flashes_off_zeroes_sky_and_nebula_strengths() {
        let mut look = sample();
        mute(&mut look, &["flashes"]);
        let sky = look.sky.as_ref().unwrap();
        assert_eq!(sky.flash.strength, 0.0);
        assert_eq!(sky.flash.color, Vec3::new(0.65, 0.78, 1.0), "the flash colour stays");
        assert_eq!(sky.events[0].strength, 0.0);
        assert!(sky.events[0].matching.matches("Explosion_Huge"), "the event still names its effect");
        let per_sky = sky.for_sky("skybox_06");
        assert_eq!(per_sky.flash.strength, 0.0);
        assert!((per_sky.base.unwrap().breath - 0.12).abs() < 1e-4, "a per-sky accent that is not a flash stays");
        let neb = look.nebulae.as_ref().unwrap();
        assert!(neb.rules.iter().all(|r| r.flash == 0.0));
        assert_eq!(neb.rules[0].density, 0.75);
        assert_eq!(look.bolts.as_ref().unwrap().brightness, 0.0);
        assert!((look.bolts.as_ref().unwrap().width - 0.9).abs() < 1e-4);
        assert_eq!(look.bloom, 0.4);
        assert_eq!(look.bursts.as_ref().unwrap().rules[0].shake, 1.6);
    }

    #[test]
    fn every_toggle_on_leaves_the_look_as_authored() {
        let before = sample();
        let mut look = before.clone();
        mute(&mut look, &[]);
        assert_eq!(look, before);
        mute(&mut look, &["no-such-toggle"]);
        assert_eq!(look, before);
    }

    /// The unchecked plan item: screen flashes change the look at the next battle, not when the toggle is saved.
    #[test]
    fn screen_flashes_off_apply_at_the_next_battle_and_not_on_the_click() {
        let profile = json!({
            "camera": {"bloom": 0.4},
            "sky": {"flash": {"strength": 0.25, "seconds": 0.24}, "events": [{"match": "Explosion_Huge", "strength": 1.2}]},
            "nebulae": {"bolt": {"brightness": 2.2}, "rules": [{"match": "SolarStorm", "flash": 1.4, "density": 0.75}]}
        });
        let authored = Look::parse(&profile);
        let mut settings = Settings::default();
        settings.step(Setting::Comfort(ComfortToggle::Flashes));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).insert_resource(AuthoredProfile { json: profile, shaders: None }).insert_resource(authored).insert_resource(settings);
        let ship = app.world_mut().spawn(Health { sections: vec![3.0], core: 9.0, destroyed: false, struck: false }).id();
        assert!(app.world().resource::<Look>().sky.as_ref().unwrap().flash.strength > 0.0, "the click has not applied");
        super::super::on_battle(app.world_mut());
        let look = app.world().resource::<Look>();
        assert_eq!(look.sky.as_ref().unwrap().flash.strength, 0.0);
        assert_eq!(look.sky.as_ref().unwrap().events[0].strength, 0.0);
        assert_eq!(look.nebulae.as_ref().unwrap().rules[0].flash, 0.0);
        assert_eq!(look.nebulae.as_ref().unwrap().rules[0].density, 0.75);
        assert_eq!(look.bolts.as_ref().unwrap().brightness, 0.0);
        assert_eq!(look.bloom, 0.4, "bloom is a different toggle");
        let health = app.world().get::<Health>(ship).unwrap();
        assert_eq!((health.sections.clone(), health.core, health.destroyed), (vec![3.0], 9.0, false));
    }
}
