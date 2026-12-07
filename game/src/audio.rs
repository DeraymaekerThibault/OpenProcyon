//! Sound: original Ogg files from assets/sound (tools/build_assets.sh). Names, volumes and max distances come from the WOTs
//! (gun SoundName/SoundVolume/SoundMaxDistance, bullet impact pools, ship EngineSoundName Half/Full/Emergency) and the original's
//! built-in pools (docs/re/sound.md). PROVISIONAL: the distance falloff curve, engine/music levels, and which event uses which built-in pool (ship death = Explosion_Heavy, section loss =
//! Explosion_Med01).

use crate::EngineOrder;
use bevy::audio::Volume;
use bevy::prelude::*;

use crate::combat::{Health, Library};
use crate::menu::Screen;
use crate::{PlayerShip, Ship};

/// A one-shot positional sound; `at: None` plays at full volume (interface sounds).
#[derive(Message)]
pub struct Sfx {
    pub name: String,
    pub at: Option<Vec3>,
    pub vol: f32,
    pub max: f32,
}
impl Sfx {
    pub fn ui(name: &str) -> Self {
        Sfx { name: name.into(), at: None, vol: 1.0, max: 1.0 }
    }
}

/// Looping engine sound of `ship` for engine order `order` (1 Half, 2 Full, 3 Emergency).
#[derive(Component)]
struct EngineLoop {
    ship: Entity,
    order: EngineOrder,
}

/// PROVISIONAL: engine loops have no max distance in the WOT; levels for engine and music are guesses.
const ENGINE_MAX: f32 = 300.0;
const ENGINE_VOL: f32 = 0.25; // PROVISIONAL mix: quieter rumble leaves speech and weapon impacts audible.
pub const MUSIC_VOL: f32 = 0.35;

/// Battle speech: mission voice lines and crew lines.
type Speech = Or<(With<crate::panels::CrewSpeech>, (With<crate::briefing::Voice>, With<crate::Scenario>))>;

/// Speech holds while the game is paused and goes on where it stopped when play resumes; only the lines this held are resumed.
/// PROVISIONAL: from play (the original's speech is believed to stop with the game); whether the original stops or finishes a line is not checked.
fn hold_speech(vtime: Res<Time<Virtual>>, speech: Query<(Entity, &AudioSink), Speech>, mut held: Local<Vec<Entity>>) {
    use bevy::audio::AudioSinkPlayback;
    if vtime.is_paused() {
        for (e, sink) in &speech {
            if !sink.is_paused() {
                sink.pause();
                held.push(e);
            }
        }
    } else {
        for e in held.drain(..) {
            if let Ok((_, sink)) = speech.get(e) {
                sink.play();
            }
        }
    }
}

pub fn plugin(app: &mut App) {
    app.add_plugins(crate::crew::plugin)
        .add_message::<Sfx>()
        .add_systems(PostUpdate, (play, (engines, hud_sounds, helmsman, travel, ambience, ui_sounds, hold_speech).run_if(in_state(Screen::Battle))));
}

/// A shell's looping flight sound (bullet 'Travel Sound', its volume and short max distance). The loop only exists while the
/// camera is within reach, so a broadside does not open dozens of silent sinks. Volume uses `travel_min` (a tenth of max),
/// not the 25-unit one-shot min.
#[derive(Component)]
pub struct Travel {
    pub name: String,
    pub vol: f32,
    pub max: f32,
}
#[derive(Component)]
struct TravelLoop;

fn travel(
    mut commands: Commands,
    assets: Res<AssetServer>,
    cam: Single<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>,
    shells: Query<(Entity, &GlobalTransform, &Travel, Option<&Children>)>,
    mut loops: Query<(Entity, &mut AudioSink), With<TravelLoop>>,
) {
    for (e, tf, t, children) in &shells {
        let v = t.vol * gain_from(cam.translation(), Some(tf.translation()), travel_min(t.max), t.max) * crate::menu::volume(crate::menu::Setting::Effects);
        let playing = children.and_then(|c| c.iter().find(|c| loops.contains(*c)));
        match (playing, v > 0.01) {
            (Some(l), true) => {
                if let Ok((_, mut sink)) = loops.get_mut(l) {
                    sink.set_volume(Volume::Linear(v));
                }
            }
            (Some(l), false) => commands.entity(l).despawn(),
            (None, true) => {
                commands.spawn((TravelLoop, ChildOf(e), AudioPlayer::new(assets.load(sound(&t.name))), PlaybackSettings::LOOP.with_volume(Volume::Linear(v))));
            }
            (None, false) => {}
        }
    }
}

/// Looping environment beds by camera distance: black holes (`Ambience_Black_Hole`), meteor storms (inside/outside variants by
/// the emitter's distance) and mission 7's Calyan Abyss ('Set Is In Calyan Abyss', played on the black-hole bed).
/// PROVISIONAL: the distances and which bed the abyss uses are not recovered from the original.
#[derive(Component)]
struct Ambient(Entity);

/// An island that hums on its own (the volcanoes): the loop's name and the distance it carries (`data/island_sounds.json`).
#[derive(Component)]
pub struct IslandLoop {
    pub sound: String,
    pub max: f32,
}

fn ambience(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mission: Option<Res<crate::campaign::Mission>>,
    cam: Single<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>,
    holes: Query<(Entity, &GlobalTransform), With<crate::blackhole::BlackHole>>,
    meteors: Query<(Entity, &GlobalTransform), With<crate::nebula::MeteorEmitter>>,
    islands: Query<(Entity, &GlobalTransform, &IslandLoop)>,
    mut beds: Query<(Entity, &Ambient, &mut AudioSink)>,
    mut abyss: Local<Option<Entity>>,
) {
    let c = cam.translation();
    let mut has = vec![];
    for (e, a, mut sink) in &mut beds {
        let source = holes
            .get(a.0)
            .map(|h| (h.1.translation(), 1500.0)) // PROVISIONAL: hearing distances 1500 / 400 and the 0.6 bed volume are eyeballed
            .or_else(|_| meteors.get(a.0).map(|m| (m.1.translation(), 400.0)))
            .or_else(|_| islands.get(a.0).map(|i| (i.1.translation(), i.2.max)));
        match source {
            Ok((at, max)) => {
                has.push(a.0);
                sink.set_volume(Volume::Linear(0.6 * gain(c, Some(at), max) * crate::menu::volume(crate::menu::Setting::Effects)));
            }
            Err(_) if Some(e) == *abyss => {}
            Err(_) => commands.entity(e).despawn(),
        }
    }
    for (e, _) in &holes {
        if !has.contains(&e) {
            commands.spawn((crate::Scenario, Ambient(e), AudioPlayer::new(assets.load(sound("Ambience_Black_Hole"))), PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0))));
        }
    }
    for (e, tf) in &meteors {
        if !has.contains(&e) {
            let inside = tf.translation().distance(c) < 150.0; // PROVISIONAL: the "inside" radius is eyeballed
            let name = if inside { "MeteorStorm_Inside" } else { "MeteorStorm_Outside" };
            commands.spawn((crate::Scenario, Ambient(e), AudioPlayer::new(assets.load(sound(name))), PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0))));
        }
    }
    for (e, _, island) in &islands {
        if !has.contains(&e) {
            commands.spawn((crate::Scenario, Ambient(e), AudioPlayer::new(assets.load(sound(&island.sound))), PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0))));
        }
    }
    let want = mission.is_some_and(|m| m.script.abyss);
    match (*abyss, want) {
        (None, true) => {
            *abyss = Some(
                commands
                    .spawn((
                        crate::Scenario,
                        AudioPlayer::new(assets.load(sound("Ambience_Black_Hole"))),
                        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.5 * crate::menu::volume(crate::menu::Setting::Effects))),
                    ))
                    .id(),
            );
        }
        (Some(e), false) => {
            commands.entity(e).try_despawn();
            *abyss = None;
        }
        _ => {}
    }
}

/// Front-end and HUD cues that have no owner of their own: pause/unpause and the NIS letterbox bars.
fn ui_sounds(vtime: Res<Time<Virtual>>, mission: Option<Res<crate::campaign::Mission>>, mut last: Local<(bool, bool)>, mut out: MessageWriter<Sfx>) {
    let now = (vtime.is_paused(), mission.is_some_and(|m| m.script.nis && m.opening.is_none()));
    if now.0 != last.0 {
        out.write(Sfx::ui(if now.0 { "HUD_Pause" } else { "HUD_UnPause" }));
    }
    if now.1 && !last.1 {
        out.write(Sfx::ui("HUD_NISBars"));
    }
    *last = now;
}

/// Asset path of a sound by name (case-insensitive, no extension). Files live in `sound/<kind>/` or in a mission's `maps/<id>/speech/`
/// and are found by scanning once (`data::AssetIndex`), so mods may add sounds anywhere under those folders. Unknown names fall back to `sound/<name>.ogg`.
pub fn sound(name: &str) -> String {
    static INDEX: std::sync::OnceLock<std::collections::HashMap<String, String>> = std::sync::OnceLock::new();
    let index = INDEX.get_or_init(|| crate::data::AssetIndex::scan_sounds(crate::assets_dir()));
    let name = name.to_lowercase();
    index.get(&name).cloned().unwrap_or_else(|| format!("sound/{name}.ogg"))
}

/// Within this distance of the camera a one-shot or engine sound plays at full volume. PROVISIONAL: about two ship lengths.
const FULL_VOLUME_DISTANCE: f32 = 25.0;

/// Inverse-distance rolloff, the DirectSound 3D model the original used: full volume up to `min`, halving with
/// every doubling of distance, silent beyond the sound's max distance. PROVISIONAL: the original's min-distance and rolloff settings
/// are not recovered; no stereo panning.
fn gain_from(listener: Vec3, at: Option<Vec3>, min: f32, max: f32) -> f32 {
    at.map_or(1.0, |p| {
        let d = p.distance(listener);
        if d >= max { 0.0 } else { min / d.max(min) }
    })
}

fn gain(listener: Vec3, at: Option<Vec3>, max: f32) -> f32 {
    gain_from(listener, at, FULL_VOLUME_DISTANCE, max)
}

/// Full volume inside a tenth of the travel sound's max distance. PROVISIONAL: the same rule as the built-in
/// pools in `docs/re/sound.md`. A fixed 25-unit min is half a typical travel max of 50, so a shell leaving
/// the camera's ship would play its loop at full volume.
fn travel_min(max: f32) -> f32 {
    max * 0.1
}

#[derive(Component)]
pub struct Music;

/// Looping music track (the map's 'Play Music Track' file); returns the entity so the caller can tag it.
pub fn music(commands: &mut Commands, assets: &AssetServer, name: &str) -> Entity {
    commands
        .spawn((
            Music,
            AudioPlayer::new(assets.load(sound(name))),
            PlaybackSettings::LOOP.with_volume(Volume::Linear(MUSIC_VOL * crate::menu::volume(crate::menu::Setting::Music))),
        ))
        .id()
}

fn play(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut msgs: MessageReader<Sfx>,
    cam: Single<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>,
    screen: Res<State<Screen>>,
) {
    for s in msgs.read() {
        // Front-end screens only play UI sounds (a menu backdrop battle stays silent).
        if s.at.is_some() && *screen.get() != Screen::Battle {
            continue;
        }
        let v = s.vol * gain(cam.translation(), s.at, s.max) * crate::menu::volume(crate::menu::Setting::Effects);
        debug!("sfx {} vol {v:.2}", s.name);
        if v > 0.01 {
            commands.spawn((AudioPlayer::new(assets.load(sound(&s.name))), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(v))));
        }
    }
}

/// One loop per moving ship, swapped when the order changes; silent at All Stop (there is no idle sound file).
fn engines(
    mut commands: Commands,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    cam: Single<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>,
    ships: Query<(Entity, &GlobalTransform, &Ship, &Health)>,
    mut loops: Query<(Entity, &EngineLoop, Option<&mut AudioSink>)>,
) {
    let mut has = vec![];
    for (e, l, sink) in &mut loops {
        match ships.get(l.ship) {
            Ok((_, tf, s, h)) if !h.destroyed && s.order == l.order => {
                has.push(l.ship);
                if let Some(mut sink) = sink {
                    sink.set_volume(Volume::Linear(ENGINE_VOL * crate::menu::volume(crate::menu::Setting::Effects) * gain(cam.translation(), Some(tf.translation()), ENGINE_MAX)));
                }
            }
            _ => commands.entity(e).despawn(),
        }
    }
    for (e, tf, s, h) in &ships {
        if h.destroyed || s.order == EngineOrder::Stop || has.contains(&e) {
            continue;
        }
        let Some(name) = &lib.classes[s.class].engine_snd[s.order.index() - 1] else { continue };
        let v = ENGINE_VOL * crate::menu::volume(crate::menu::Setting::Effects) * gain(cam.translation(), Some(tf.translation()), ENGINE_MAX);
        commands.spawn((EngineLoop { ship: e, order: s.order }, ChildOf(e), AudioPlayer::new(assets.load(sound(name))), PlaybackSettings::LOOP.with_volume(Volume::Linear(v))));
    }
}

/// Speed-control clicks when the player's engine order changes (keys or dial), weapon-bar open/close.
fn hud_sounds(
    player: Option<Single<(&Ship, Has<crate::docking::Docker>, Has<crate::docking::Tower>), With<PlayerShip>>>,
    toggles: Res<crate::panels::Toggles>,
    mission: Option<Res<crate::campaign::Mission>>,
    mut last: Local<Option<(EngineOrder, bool)>>,
    mut last_wp: Local<Option<Vec3>>,
    mut out: MessageWriter<Sfx>,
) {
    let Some(player) = player else { return };
    let (p, docking, towing) = *player;
    // Orders during the opening briefing are scripted, like docking ones; so is the tower's approach (it re-aims every tick).
    let docking = docking || towing || mission.is_some_and(|m| m.opening.is_some());
    let now = (p.order, toggles.weapons);
    if let Some((order, weapons)) = *last {
        if !docking && now.0 > order {
            out.write(Sfx::ui("HUD_SpeedControl_Up"));
        }
        if !docking && now.0 < order {
            out.write(Sfx::ui("HUD_SpeedControl_Down"));
        }
        if now.1 != weapons {
            out.write(Sfx::ui(if now.1 { "HUD_WeaponBar_Open" } else { "HUD_WeaponBar_Close" }));
        }
    }
    *last = Some(now);
    // A new last waypoint means a click (replace or Shift-add); reaching waypoints only shortens the list. PROVISIONAL: HUD_Move is the move-order click.
    let wp = p.waypoints.last().copied();
    if !docking && wp.is_some() && wp != *last_wp {
        out.write(Sfx::ui("HUD_Move"));
    }
    *last_wp = wp;
}

/// Crew line (content/voice/events.json, grouping from the community remake; tools/export_voices.py) when the player's engine order changes.
/// Spoken by the helmsman's voice (`crew::voice_line`). PROVISIONAL: order->event mapping (3 -> emergency_speed vs full_power) is a guess.
fn helm_acknowledges(last: &mut Option<EngineOrder>, order: EngineOrder, docking: bool) -> bool {
    // Track automatic orders too, so leaving the dock does not announce a stale change.
    last.replace(order).is_some_and(|prev| prev != order) && !docking
}

fn helmsman(
    player: Option<Single<(&Ship, Has<crate::docking::Docker>, Option<&crate::crew_arms::CrewPosts>), With<PlayerShip>>>,
    lib: Res<Library>,
    mission: Option<Res<crate::campaign::Mission>>,
    mut last: Local<Option<EngineOrder>>,
    mut n: Local<usize>,
    mut commands: Commands,
    assets: Res<AssetServer>,
) {
    let Some(player) = player else { return };
    let (p, docking, posts) = *player;
    // Scripted orders during the opening briefing are not the player's.
    let scripted = docking || mission.is_some_and(|m| m.opening.is_some());
    if !helm_acknowledges(&mut last, p.order, scripted) {
        return;
    }
    let ev = match p.order {
        EngineOrder::Stop => "full_stop",
        EngineOrder::Slow => "slow_ahead",
        EngineOrder::Full => "full_ahead",
        EngineOrder::Emergency => "emergency_speed",
    };
    *n += 1;
    debug!("voice {ev}");
    let Some((file, face)) = crate::crew::voice_line(ev, *n, &lib.classes[p.class].race, posts, crate::crew::voice_exists) else { return };
    commands.spawn((
        AudioPlayer::new(assets.load(format!("voice/{file}.ogg"))),
        PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(crate::menu::volume(crate::menu::Setting::Dialogue))),
        crate::panels::CrewSpeech(face),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positional_sounds_fade_with_camera_distance() {
        let at = |d: f32| gain(Vec3::ZERO, Some(Vec3::X * d), 200.0);
        assert_eq!(at(10.0), 1.0, "close to the camera: full volume");
        assert!((at(50.0) - 0.5).abs() < 1e-6 && (at(100.0) - 0.25).abs() < 1e-6, "halves per doubling of distance");
        assert!(at(60.0) < 0.5, "a collision at the usual camera distance is clearly quieter than full volume");
        assert_eq!(at(200.0), 0.0, "silent beyond the max distance");
        assert_eq!(gain(Vec3::ZERO, None, 200.0), 1.0, "interface sounds are not positional");
    }

    #[test]
    fn a_travel_loop_is_full_volume_only_inside_a_tenth_of_its_reach() {
        let max = 50.0;
        let min = travel_min(max);
        assert!((min - 5.0).abs() < 1e-6, "a typical travel max of 50 is full volume within 5");
        let at = |d: f32| gain_from(Vec3::ZERO, Some(Vec3::X * d), min, max);
        assert_eq!(at(4.0), 1.0, "inside travel_min: full volume");
        assert_eq!(at(min), 1.0, "at travel_min the loop is still full volume");
        assert!((at(10.0) - 0.5).abs() < 1e-6, "falloff after travel_min: halves per doubling of distance");
        assert!((at(25.0) - 0.2).abs() < 1e-6, "a shell beside the camera's ship is not at full volume");
        assert_eq!(at(max), 0.0, "silent at max");
        // One-shots keep the 25-unit full-volume distance. A point inside that distance is already in travel falloff.
        let shot = |d: f32| gain(Vec3::ZERO, Some(Vec3::X * d), 200.0);
        assert_eq!(shot(10.0), 1.0, "one-shot gain is unchanged: still full volume inside 25");
        assert!((shot(50.0) - 0.5).abs() < 1e-6, "one-shot gain is unchanged: still halves from the 25-unit min");
        assert_eq!(shot(200.0), 0.0, "one-shot gain is unchanged: still silent at its own max");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn menu_duelist_order_changes_are_silent_but_button_sounds_still_play() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default(), bevy::state::app::StatesPlugin))
            .init_asset::<AudioSource>()
            .init_state::<Screen>()
            .insert_resource(Library::load(crate::assets_dir()))
            .insert_resource(crate::panels::Toggles { weapons: false, names: false })
            .add_plugins(plugin);
        app.world_mut().spawn((crate::MainCamera, Camera3d::default(), GlobalTransform::default()));
        // A second 3D camera, like the Fleet screen's ship preview (#546): the sounds must still play.
        app.world_mut().spawn((Camera3d::default(), GlobalTransform::default()));
        let hero = app.world_mut().spawn((PlayerShip, Ship { heading: 0.0, order: EngineOrder::Slow, ..Ship::new(0, crate::Side::Player) })).id();
        app.update();
        app.world_mut().get_mut::<Ship>(hero).unwrap().order = EngineOrder::Full;
        app.update();
        assert_eq!(app.world_mut().query::<&AudioPlayer>().iter(app.world()).count(), 0, "no helmsman or HUD audio from the menu duel");
        app.world_mut().resource_mut::<Messages<Sfx>>().write(Sfx::ui("FE_Button_Select"));
        app.update();
        assert_eq!(app.world_mut().query::<&AudioPlayer>().iter(app.world()).count(), 1, "menu button audio remains enabled");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn sounds_resolve_by_name_in_their_folder() {
        assert_eq!(sound("Weapon_Caranade_FireMed"), "sound/weapons/weapon_caranade_firemed.ogg");
        assert_eq!(sound("HUD_Map_Open"), "sound/ui/hud_map_open.ogg");
        assert_eq!(sound("M01AMELIA01"), "maps/mission01/speech/m01amelia01.ogg");
        for name in ["Engine_NAVY_MED", "Damage_Wood01", "Explosion_Heavy08", "BTL_NavyBig_Full02", "Ambience_Nebula", "Animal_WhaleCall01", "mtutamelia49a"] {
            assert!(crate::assets_dir().join(sound(name)).is_file(), "{name}");
        }
    }

    #[test]
    fn docking_orders_are_silent_without_delaying_acknowledgements_until_release() {
        let mut last = None;
        assert!(!helm_acknowledges(&mut last, EngineOrder::Stop, false), "initial state is silent");
        assert!(helm_acknowledges(&mut last, EngineOrder::Full, false), "player order");
        assert!(!helm_acknowledges(&mut last, EngineOrder::Slow, true), "automatic approach");
        assert!(!helm_acknowledges(&mut last, EngineOrder::Stop, true), "automatic stop");
        assert!(!helm_acknowledges(&mut last, EngineOrder::Stop, false), "dock release is silent");
        assert!(helm_acknowledges(&mut last, EngineOrder::Slow, false), "next player order still works");
    }
}
