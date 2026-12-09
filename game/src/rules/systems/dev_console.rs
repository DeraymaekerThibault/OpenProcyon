//! ECS side of the developer console (rules/console.rs): the `~` key and typing, running submitted lines against the mission's
//! script and applying their effects, and the cheat mark. The drawing is the view's (`classic/console.rs`).

use bevy::input::keyboard::KeyboardInput;

use super::*;
use crate::menu::Screen;
use crate::rules::console::{Caps, Cheats, Command, Console, DevView, Edit, Env, FrameStats, Needs, ShipInfo, ViewChange, marks_path, parse};

/// Whether the console is on without the Display option "Developer Console": debug builds, `--console` or `PROCYON_CONSOLE` in the
/// environment. A release build otherwise leaves it to the option (off by default), so a stray `~` never hands a player the cheats.
pub fn enabled() -> bool {
    cfg!(debug_assertions) || crate::cli::has("--console") || std::env::var_os("PROCYON_CONSOLE").is_some()
}

/// The rules script the console works on in a battle that runs none (a skirmish map without a `script.json`, a lobby battle): empty, so the
/// commands that only need the battle's ships still have an interpreter to run through. Made on first use, dropped when a battle starts.
#[derive(Resource, Default)]
pub(super) struct BareScript(Option<Script>);

pub(super) fn plugin(app: &mut App) {
    app.insert_resource(Console::new(enabled()))
        .init_resource::<Cheats>()
        .init_resource::<DevView>()
        .init_resource::<BareScript>()
        .init_resource::<crate::scenario::RestartRequest>()
        .add_systems(OnEnter(Screen::Battle), (|mut cheats: ResMut<Cheats>| *cheats = Cheats::default(), |mut bare: ResMut<BareScript>| bare.0 = None))
        .add_systems(OnExit(Screen::Battle), (close_on_leaving, |mut dev: ResMut<DevView>| dev.reset()))
        // After the input systems and before anything reads the keys: while the console is open the game sees no keyboard or mouse.
        // Not in a match (#369 phase 3 F): a console command changes the battle outside the tick, on one machine only.
        .add_systems(PreUpdate, keys.after(bevy::input::InputSystems).run_if(in_state(Screen::Battle)).run_if(crate::menu::overlay_closed).run_if(not(crate::commands::in_match)))
        .init_resource::<crate::rules::console::FrameStats>()
        .add_systems(Last, frame_stats)
        .add_systems(Update, free_camera.before(crate::camera).run_if(in_state(Screen::Battle)))
        // One dispatch for every singleplayer battle: what a command needs decides whether it runs (`Command::needs`), not which rules resource exists.
        .add_systems(Update, (attach_ship_state, run).chain().after(update).run_if(in_state(Screen::Battle)).run_if(not(crate::commands::in_match)));
}

/// Feeds the frame-rate counter from the real-time clock while it is shown.
fn frame_stats(time: Res<Time<Real>>, mut stats: ResMut<FrameStats>) {
    if crate::menu::fps_setting() {
        stats.push(time.elapsed_secs_f64(), time.delta_secs_f64());
    } else {
        stats.clear();
    }
}

fn close_on_leaving(mut console: ResMut<Console>, mut vtime: ResMut<Time<Virtual>>) {
    close(&mut console, &mut vtime);
}

fn close(console: &mut Console, vtime: &mut Time<Virtual>) {
    console.open = false;
    console.line.clear();
    console.paused_by_us.release(vtime);
}

/// The console key (`Act::Console`, the backquote key by default; F12 always works) opens the console and pauses the battle; Escape or the console key closes it. While it is open typing goes to its line and the
/// keyboard and mouse state the game reads is cleared.
fn keys(
    mut input: MessageReader<KeyboardInput>,
    mut console: ResMut<Console>,
    mut keyboard: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut vtime: ResMut<Time<Virtual>>,
    binds: Option<Res<crate::bindings::Bindings>>,
    mut wheel: ResMut<bevy::input::mouse::AccumulatedMouseScroll>,
    mut ctrl: Local<bool>,
    mut shift: Local<bool>,
    mut clipboard: Option<ResMut<bevy::clipboard::Clipboard>>,
) {
    if !console.available() {
        return;
    }
    let bound = binds.map_or(KeyCode::Backquote, |b| b.key(crate::bindings::Act::Console));
    let was_open = console.open;
    for k in input.read() {
        if matches!(k.key_code, KeyCode::ControlLeft | KeyCode::ControlRight) {
            *ctrl = k.state.is_pressed();
        }
        if matches!(k.key_code, KeyCode::ShiftLeft | KeyCode::ShiftRight) {
            *shift = k.state.is_pressed();
        }
        if !k.state.is_pressed() {
            continue;
        }
        let toggle = (k.key_code == bound || k.key_code == KeyCode::F12) && !k.repeat;
        if !console.open {
            if toggle {
                console.open = true;
                console.paused_by_us.claim(&mut vtime);
                if console.log.is_empty() {
                    console.say("Developer console. `help` lists the commands; Escape or the console key closes it.");
                }
            }
            continue;
        }
        if toggle {
            close(&mut console, &mut vtime);
            break;
        }
        // Ctrl+V or Shift+Insert pastes the system clipboard into the line (#694).
        let paste = (*ctrl && k.key_code == KeyCode::KeyV) || (*shift && k.key_code == KeyCode::Insert);
        if paste {
            if let Some(Ok(text)) = clipboard.as_mut().and_then(|c| c.fetch_text().poll_result()) {
                console.paste(&text);
            }
            continue;
        }
        match console.key_with(&k.logical_key, *ctrl) {
            Edit::Submit(line) => console.pending.push(line),
            Edit::Close => close(&mut console, &mut vtime),
            Edit::None => {}
        }
        if !console.open {
            break;
        }
    }
    // The closing frame is cleared too: this Escape or console key must not reach the game (Escape would also open the in-game menu,
    // whose next click then closes it, so the first click after closing the console seemed to do nothing).
    if was_open && !console.open {
        keyboard.reset_all();
        mouse.reset_all();
    }
    if console.open {
        // The wheel reads back through the output, and the camera does not zoom with it.
        if wheel.delta.y != 0.0 {
            let notches = if wheel.unit == bevy::input::mouse::MouseScrollUnit::Line { wheel.delta.y } else { wheel.delta.y / 20.0 };
            let lines = (notches * crate::rules::console::WHEEL_LINES as f32).round() as isize;
            console.scroll_by(if lines == 0 { wheel.delta.y.signum() as isize } else { lines });
            wheel.delta = Vec2::ZERO;
        }
        keyboard.reset_all();
        mouse.reset_all();
    }
}

/// A battle whose ships carry no `MissionShip` (a skirmish map without a script, a lobby battle) gets one on each ship the first time a
/// command needs them: the rule actions (`god`, `tp`, `kill`...) and the unit list read and change a ship through it. The ship is named
/// after its banner and owned by its fleet, as a scripted skirmish's are; nothing else about it changes. PROVISIONAL: some systems read
/// `MissionShip` when it exists (owners in the statistics, alliances), so a battle in which the console ran such a command counts its
/// ships by fleet owner from then on, which is already how the scripted skirmishes work.
pub(super) fn attach_ship_state(
    console: Res<Console>,
    ships: Query<(Entity, &Ship, Option<&crate::ship::FleetMember>, Option<&crate::ShipName>), (Without<MissionShip>, Without<crate::lifeboats::Lifeboat>)>,
    lib: Res<Library>,
    mut commands: Commands,
) {
    if console.pending.is_empty() || ships.is_empty() || !console.pending.iter().any(|l| parse(l, "", false).is_ok_and(|c| c.needs() >= Needs::World)) {
        return;
    }
    for (e, ship, member, name) in &ships {
        let owner = member.map_or_else(|| if ship.side == crate::Side::Player { "player".to_string() } else { "enemy".to_string() }, |m| m.0.to_string());
        let name = name.map_or_else(|| lib.classes[ship.class].name.clone(), |n| n.0.clone());
        commands.entity(e).insert(MissionShip::placed(-1, name, owner.as_str().into()));
    }
}

/// Runs the lines submitted since the last frame: each becomes a rule action or condition on the battle's script (the mission's, the
/// skirmish map's, or an empty one), and its effects are applied as a rule's would be. A command the battle cannot serve is answered
/// with what it needs (`Command::refusal`).
pub(super) fn run(
    mut console: ResMut<Console>,
    mut dev: ResMut<DevView>,
    mut restart: ResMut<crate::scenario::RestartRequest>,
    mut active: crate::rules::active::ActiveScriptMut,
    mut bare: ResMut<BareScript>,
    fleets: Option<Res<crate::ship::Fleets>>,
    command: Query<&crate::ship::TargetSlot, With<crate::PlayerShip>>,
    lib: Res<Library>,
    mut orbit: ResMut<Orbit>,
    rocks: Query<(Entity, &Transform, &Asteroid), (Without<Ship>, Without<crate::environment::SpaceAnimal>)>,
    mut animals: Query<(Entity, &mut crate::environment::SpaceAnimal, &mut Transform, &mut Visibility), Without<Ship>>,
    mut commands: Commands,
    mut ships: Query<RuleShip>,
    mut extra: Extra,
    mut settings: Option<ResMut<crate::menu::Settings>>,
) {
    if console.pending.is_empty() && !console.open {
        return;
    }
    // The script the battle runs, with what applying its effects needs: a campaign mission, a skirmish map's script, or neither.
    let in_mission = active.is_mission();
    let null = serde_json::Value::Null;
    let (script, paths, caps, mission_id): (&mut Script, &serde_json::Value, _, _) = if let Some(p) = active.parts() {
        match p.mission_id {
            Some(id) => (p.script, p.paths, Caps::MISSION, id.to_string()),
            None => (p.script, p.paths, Caps::SKIRMISH_SCRIPT, String::new()),
        }
    } else {
        (bare.0.get_or_insert_with(|| Script::new(&serde_json::json!({"rules": []}), serde_json::Value::Null)), &null, Caps::BARE, String::new())
    };
    // The console's alliance commands edit the battle's table, as the rules' 'Set alliance' does; its tow commands, the battle's tows.
    if let Some(t) = extra.alliances.as_deref_mut() {
        script.lend(t);
    }
    if let Some(t) = extra.tows.as_deref_mut() {
        script.lend_tows(t);
    }
    let lines = std::mem::take(&mut console.pending);
    // `Extra` holds the read side of `Cheats` (the points gate in `update`), so changes go through the command queue.
    let mut god = extra.cheats.as_ref().is_some_and(|c| c.god);
    // The unit list as `update` builds it each frame.
    let mut world = build_world(script, WorldKind::Console, &ships, &animals, &rocks, &extra.fx, &lib);
    if console.open {
        console.names = script.console_names(&world);
    }
    // The rules address the human's fleet by its owner name: the script's player in a mission, else the local fleet's owner.
    let player = match fleets.as_deref().map(|f| f.local.to_string()).filter(|o| !o.is_empty() && !in_mission) {
        Some(owner) => owner,
        None => script.player().to_string(),
    };
    for line in lines {
        console.say(format!("> {line}"));
        let cmd = match parse(&line, &player, god) {
            Ok(c) => c,
            Err(e) => {
                console.say(e);
                continue;
            }
        };
        let mut fx = vec![];
        let env = Env {
            target: command.single().ok().and_then(crate::ship::TargetSlot::ordered).map(|o| o.0),
            mission: mission_id.clone(),
            marks: marks_path(),
            word: line.split_whitespace().next().unwrap_or_default().to_lowercase(),
            caps,
            player: player.clone(),
            ship_classes: lib.classes.iter().filter(|c| c.name.starts_with("Ship_") && !c.is_lifeboat).map(|c| c.name.clone()).collect(),
            ships: ships
                .iter()
                .map(|s| ShipInfo {
                    e: Some(s.entity),
                    stance: format!("{:?}", s.mission.stance),
                    order: s.ship.order.index(),
                    waypoints: s.ship.waypoints.len(),
                    attack: s.mission.attack.clone(),
                    human: s.mission.human || s.primary,
                    ram: s.mission.ram,
                    speed: s.ship.speed,
                })
                .collect(),
        };
        let outcome = script.console_run_with(&cmd, &mut world, &env, &mut fx);
        if outcome.rejected {
            for l in &outcome.lines {
                console.say(l);
            }
            continue;
        }
        if cmd.cheats() {
            commands.queue(|w: &mut World| w.resource_mut::<Cheats>().used = true);
        }
        if let Command::Acts { god: Some(on), .. } = &cmd {
            god = *on;
            let on = *on;
            commands.queue(move |w: &mut World| w.resource_mut::<Cheats>().god = on);
        }
        for l in &outcome.lines {
            console.say(l);
        }
        if outcome.skip_voice {
            for e in &extra.voices {
                commands.entity(e).despawn();
            }
        }
        restart.0 |= outcome.restart;
        if let Some(won) = outcome.end_battle {
            commands.queue(move |w: &mut World| {
                crate::scenario::force_outcome(w, won);
            });
        }
        apply_view(&outcome.view, &mut console, &mut dev, settings.as_deref_mut());
        each_ship(&mut ships, outcome.repair, |s| crate::docking::repair(&lib, &s.ship, &mut s.health, true));
        // Gone at once (the battle is paused while the console is open), with what it carries; a ship named twice is removed once.
        for gone in outcome.despawn {
            commands.entity(gone).try_despawn();
        }
        let mut env = extra.fx.env(script, paths, &lib, Some(&mut orbit), in_mission);
        apply::apply(fx, &mut env, &mut commands, &mut ships, &mut animals);
    }
    if let Some(t) = extra.alliances.as_deref_mut() {
        script.lend(t);
    }
    if let Some(t) = extra.tows.as_deref_mut() {
        script.lend_tows(t);
    }
}

/// Applies the developer-view changes of a command; `fps` is saved with the options.
fn apply_view(changes: &[ViewChange], console: &mut Console, dev: &mut DevView, mut settings: Option<&mut crate::menu::Settings>) {
    for c in changes {
        dev.apply(c);
        if let (ViewChange::Fps(want), Some(settings)) = (c, settings.as_deref_mut()) {
            settings.fps = want.unwrap_or(!settings.fps);
            settings.save();
            console.say(format!("fps counter {}", if settings.fps { "on" } else { "off" }));
        }
    }
}

/// `cam free`: the battle's orbit camera with its own controls and bindings (right drag turns, the wheel and the zoom keys zoom, the
/// rotate keys turn; `view::camera_input`), about `DevView::point` instead of a ship. Dragging with the middle mouse button moves the
/// point over the sea, PageUp / PageDown raise and lower it, Shift is five times faster; a new camera focus (Focus On Selected Ship,
/// next / previous ship, `cam follow`) puts the point on it. Real time, so it also works with the battle paused.
fn free_camera(
    mut dev: ResMut<DevView>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    time: Res<Time<Real>>,
    orbit: Res<Orbit>,
    places: Query<&Transform, Without<Camera3d>>,
    mut last_focus: Local<Option<Entity>>,
) {
    if !dev.free_cam {
        *last_focus = orbit.focus;
        return;
    }
    if orbit.focus != *last_focus {
        *last_focus = orbit.focus;
        if let Some(at) = orbit.focus.and_then(|e| places.get(e).ok()) {
            dev.point = at.translation;
        }
    }
    let fast = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) { 5.0 } else { 1.0 };
    let turn = Quat::from_rotation_y(orbit.yaw);
    let (right, ahead) = (turn * Vec3::X, turn * Vec3::NEG_Z);
    let mut step = Vec3::ZERO;
    if mouse.pressed(MouseButton::Middle) {
        // The sea follows the mouse: a drag to the right moves the point left, a drag down moves it away.
        step += (-right * motion.delta.x + ahead * motion.delta.y) * orbit.dist.max(10.0) * 0.0025;
    }
    let rise = f32::from(keys.pressed(KeyCode::PageUp)) - f32::from(keys.pressed(KeyCode::PageDown));
    step += Vec3::Y * rise * 80.0 * time.delta_secs();
    dev.point += step * fast;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::keyboard::Key;

    /// The console's key handling on its own (the battle's commands are tested in `rules::systems::tests`).
    fn skirmish() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<KeyboardInput>()
            .insert_resource(Console::new(true))
            .init_resource::<DevView>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<bevy::input::mouse::AccumulatedMouseScroll>()
            .add_systems(Update, keys);
        app
    }
    fn press(app: &mut App, code: KeyCode) {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state: bevy::input::ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    #[test]
    fn the_free_camera_point_follows_a_middle_drag_the_height_keys_and_a_new_focus() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(DevView { free_cam: true, point: Vec3::ZERO, ..default() })
            .insert_resource(Orbit { yaw: 0.0, pitch: 0.5, dist: 100.0, focus: None })
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(bevy::input::mouse::AccumulatedMouseMotion { delta: Vec2::new(40.0, 0.0) })
            .add_systems(Update, free_camera);
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Middle);
        app.update();
        let p = app.world().resource::<DevView>().point;
        assert!(p.x < 0.0 && p.z.abs() < 1e-4 && p.y == 0.0, "a drag to the right moves the point left: {p:?}");
        // A new focus (Focus On Selected Ship, `cam follow`) puts the point on it.
        let ship = app.world_mut().spawn(Transform::from_xyz(50.0, 0.0, -70.0)).id();
        app.world_mut().resource_mut::<Orbit>().focus = Some(ship);
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Middle);
        app.update();
        assert_eq!(app.world().resource::<DevView>().point, Vec3::new(50.0, 0.0, -70.0));
        // Off, the point is the battle camera's (`view::camera` keeps it) and nothing here moves it.
        app.world_mut().resource_mut::<DevView>().free_cam = false;
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Middle);
        app.update();
        assert_eq!(app.world().resource::<DevView>().point, Vec3::new(50.0, 0.0, -70.0));
    }

    #[test]
    fn the_console_opens_without_mission_rules() {
        let mut app = skirmish();
        assert!(app.world().get_resource::<Mission>().is_none());
        press(&mut app, KeyCode::Backquote);
        app.update();
        assert!(app.world().resource::<Console>().open, "the console key opens it in a skirmish");
        press(&mut app, KeyCode::Backquote);
        app.update();
        assert!(!app.world().resource::<Console>().open);
    }

    #[test]
    fn closing_with_escape_hides_the_escape_from_the_game() {
        let mut app = skirmish();
        press(&mut app, KeyCode::Backquote);
        app.update();
        assert!(app.world().resource::<Console>().open);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Escape,
            logical_key: Key::Escape,
            state: bevy::input::ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert!(!app.world().resource::<Console>().open);
        assert!(!app.world().resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::Escape), "the game must not also open the in-game menu");
    }
}
