use super::*;
use crate::Side;
use crate::scenario::SpawnIndex;
use bevy::ecs::system::RunSystemOnce;
use bevy::time::TimeUpdateStrategy;

/// The production battle clock with the command path, in a battle that is still loading until `loaded` (as `loading::wait` lifts it:
/// in a frame's `Update`, so the frame's `Last` already sees it gone).
pub(crate) fn battle() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins((crate::battle_schedule, plugin))
        .insert_resource(State::new(crate::menu::Screen::Battle))
        .insert_resource(crate::loading::Loading::default())
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .init_resource::<Lift>()
        .add_systems(Update, |mut lift: ResMut<Lift>, mut commands: Commands| {
            if std::mem::take(&mut lift.0) {
                commands.remove_resource::<crate::loading::Loading>();
            }
        });
    app.update();
    app
}
#[derive(Resource, Default)]
struct Lift(bool);

pub(crate) fn loaded(app: &mut App) {
    app.world_mut().resource_mut::<Lift>().0 = true;
    app.update();
}

/// One frame of `ms` real time (a replay's clock overrides it).
pub(crate) fn frame(app: &mut App, ms: u64) {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(ms)));
    app.update();
}

pub(crate) fn send(app: &mut App, kind: Kind) {
    app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(0), kind });
}

pub(crate) fn order(app: &App, e: Entity) -> EngineOrder {
    app.world().get::<Ship>(e).unwrap().order
}

/// The player's command ship (index 0 of the local fleet) and a fleet captain beside it, numbered as at battle start.
pub(crate) fn fleet(app: &mut App) -> (Entity, Entity, Entity) {
    let w = app.world_mut();
    let me = w.spawn((Ship::new(0, Side::Player), SpawnIndex(0), Commander(PlayerId(0)))).id();
    let captain = w.spawn((Ship::new(0, Side::Player), crate::ship::FleetPilot::default(), SpawnIndex(1))).id();
    let enemy = w.spawn((Ship::new(0, Side::Enemy), SpawnIndex(2))).id();
    let mut fleets = crate::ship::Fleets::default();
    fleets.groups.insert(fleets.local, crate::ship::Fleet { members: vec![me, captain], ..default() });
    w.insert_resource(fleets);
    w.init_resource::<crate::combat::ArmedBank>();
    (me, captain, enemy)
}

/// A players table with two humans: a match (#369 phase 3).
pub(crate) fn a_match() -> Players {
    let human = |side| Player { side, human: true };
    Players { list: [(PlayerId(0), human(Side::Player)), (PlayerId(1), human(Side::Enemy))].into(), local: PlayerId(0), ..Default::default() }
}

/// #369 phase 3 F: in a match no frame is paused, and an order sent while the clock stands still (the loading screen's pause) waits for
/// the next tick instead of landing at the end of its frame, so every machine applies it at the same tick.
#[test]
fn in_a_match_an_order_always_waits_for_a_tick() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    app.insert_resource(a_match());
    loaded(&mut app);
    app.world_mut().resource_mut::<Time<Virtual>>().pause();
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    frame(&mut app, 100);
    assert_eq!(order(&app, me), EngineOrder::Stop, "no tick ran: the order waits");
    app.world_mut().resource_mut::<Time<Virtual>>().unpause();
    for _ in 0..=lockstep::INPUT_DELAY {
        frame(&mut app, 33);
    }
    assert_eq!(order(&app, me), EngineOrder::Full, "a tick applies it (`INPUT_DELAY` after the first that ran)");
}

#[test]
fn an_order_lands_on_the_next_tick_and_one_given_while_paused_at_the_end_of_its_frame() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    loaded(&mut app);
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    frame(&mut app, 10);
    assert_eq!(order(&app, me), EngineOrder::Stop, "no tick ran in this frame: the order waits");
    frame(&mut app, 30);
    assert_eq!(order(&app, me), EngineOrder::Full, "the next tick applies it");
    app.world_mut().resource_mut::<Time<Virtual>>().pause();
    send(&mut app, Kind::Engine { ship: me, engine: Engine::Faster });
    frame(&mut app, 100);
    assert_eq!(order(&app, me), EngineOrder::Emergency, "paused: applied at the end of the frame, as the dial answered before");
    send(&mut app, Kind::Engine { ship: me, engine: Engine::Slower });
    send(&mut app, Kind::Engine { ship: me, engine: Engine::Slower });
    frame(&mut app, 100);
    assert_eq!(order(&app, me), EngineOrder::Slow, "two steps in one paused frame both count");
}

#[test]
fn a_target_is_the_players_own_on_the_command_ship_and_an_attack_order_on_a_captain() {
    let mut app = battle();
    let (me, captain, enemy) = fleet(&mut app);
    loaded(&mut app);
    manual_fire_mut(&mut app, me).panic = true;
    send(&mut app, Kind::Target { ship: me, target: Some(enemy), spot: Some(Vec3::X) });
    send(&mut app, Kind::Target { ship: captain, target: Some(enemy), spot: None });
    frame(&mut app, 40);
    assert_eq!((ordered(&app, me), manual_fire(&app, me).panic), (Some((enemy, Some(Vec3::X))), false), "the player's target and spot; a retarget ends panic fire");
    assert_eq!(ordered(&app, captain).map(|o| o.0), Some(enemy));
    send(&mut app, Kind::Target { ship: me, target: None, spot: None });
    send(&mut app, Kind::Target { ship: captain, target: None, spot: None });
    frame(&mut app, 40);
    assert_eq!(ordered(&app, me), None, "C clears the command ship's target");
    assert_eq!(ordered(&app, captain).map(|o| o.0), Some(enemy), "a captain keeps its attack order");
}

/// A click on an enemy is the shot (#703, as in the original): it orders the target and spot, and asks the ready direct-fire banks
/// for one volley at that spot; with auto fire on (not retail) it is only the target, and clearing the target asks for nothing.
#[test]
fn a_click_on_an_enemy_asks_for_one_volley_at_the_clicked_spot_unless_auto_fire_is_on() {
    let mut app = battle();
    let (me, _, enemy) = fleet(&mut app);
    loaded(&mut app);
    send(&mut app, Kind::AutoFire { ship: me, on: true });
    send(&mut app, Kind::Target { ship: me, target: Some(enemy), spot: Some(Vec3::X) });
    frame(&mut app, 40);
    assert!(!manual_fire(&app, me).volley, "auto fire on: the guns follow the target on their own");
    send(&mut app, Kind::AutoFire { ship: me, on: false });
    send(&mut app, Kind::Target { ship: me, target: Some(enemy), spot: Some(Vec3::Y) });
    frame(&mut app, 40);
    assert_eq!((manual_fire(&app, me).volley, ordered(&app, me)), (true, Some((enemy, Some(Vec3::Y)))), "the click: target, spot and a volley");
    send(&mut app, Kind::Target { ship: me, target: None, spot: None });
    frame(&mut app, 40);
    assert!(!manual_fire(&app, me).volley, "C clears the target and the request");
}

/// A click on water: the command ship sails there (Shift appends, a stopped ship goes to light-green Full), a captain is ordered
/// there; both end a hold and a dock routine. Backspace drops the course, and the armed shot or the captain's orders.
#[test]
fn move_course_and_cancel_orders_do_what_the_clicks_and_keys_did() {
    let mut app = battle();
    app.add_message::<crate::docking::DockMsg>();
    let (me, captain, enemy) = fleet(&mut app);
    loaded(&mut app);
    app.world_mut().entity_mut(me).insert(crate::ship::HoldPosition);
    app.world_mut().entity_mut(captain).insert(crate::ship::HoldPosition);
    let (a, b, c) = (Vec3::X, Vec3::Z, Vec3::NEG_X);
    send(&mut app, Kind::Move { ship: me, to: a, append: false });
    send(&mut app, Kind::Move { ship: me, to: b, append: true });
    send(&mut app, Kind::Move { ship: captain, to: c, append: false });
    frame(&mut app, 40);
    let ship = |app: &App, e| app.world().get::<Ship>(e).unwrap().clone();
    assert_eq!((ship(&app, me).waypoints, ship(&app, me).order), (vec![a, b], EngineOrder::Full));
    assert_eq!(app.world().get::<crate::helm::Order>(captain).unwrap().destination(), Some(c));
    assert!(ship(&app, captain).waypoints.is_empty(), "a captain's move is an order, not the command ship's course");
    for e in [me, captain] {
        assert!(app.world().get::<crate::ship::HoldPosition>(e).is_none(), "a move ends a hold");
    }
    // Each move is a new order, so a dock, tow or grapple order the ship had ends (its routine ends itself, #288).
    assert_eq!(app.world().get::<crate::helm::Order>(me), Some(&crate::helm::Order::Course));
    assert_eq!(app.world().get::<crate::helm::Order>(captain), Some(&crate::helm::Order::Move(c)));
    send(&mut app, Kind::Move { ship: me, to: c, append: false });
    frame(&mut app, 40);
    assert_eq!(ship(&app, me).waypoints, vec![c], "without Shift the course starts again");
    // A plotted course replaces the course; only the click that closes it ends a hold.
    app.world_mut().entity_mut(me).insert(crate::ship::HoldPosition);
    app.world_mut().get_mut::<Ship>(me).unwrap().order = EngineOrder::Stop;
    send(&mut app, Kind::Course { ship: me, points: vec![b, a], release: false });
    frame(&mut app, 40);
    assert_eq!((ship(&app, me).waypoints, ship(&app, me).order), (vec![b, a], EngineOrder::Full));
    assert!(app.world().get::<crate::ship::HoldPosition>(me).is_some(), "Enter keeps the hold");
    send(&mut app, Kind::Course { ship: me, points: vec![a], release: true });
    frame(&mut app, 40);
    assert!(app.world().get::<crate::ship::HoldPosition>(me).is_none(), "the closing click ends it");
    // Backspace: the command ship keeps its engines and loses the lobbed shot; a captain stops and forgets its orders.
    manual_fire_mut(&mut app, me).shot = Some((1, Vec3::ONE));
    attack(&mut app, captain, enemy);
    app.world_mut().get_mut::<crate::ship::FleetPilot>(captain).unwrap().hold = true;
    app.world_mut().get_mut::<Ship>(captain).unwrap().order = EngineOrder::Full;
    send(&mut app, Kind::Cancel { ship: me });
    send(&mut app, Kind::Cancel { ship: captain });
    frame(&mut app, 40);
    assert_eq!(manual_fire(&app, me).shot, None);
    assert_eq!((ship(&app, me).waypoints.len(), ship(&app, me).order), (0, EngineOrder::Full));
    let p = app.world().get::<crate::ship::FleetPilot>(captain).unwrap();
    let to = app.world().get::<crate::helm::Order>(captain).unwrap().destination();
    assert_eq!((to, p.hold, ship(&app, captain).order), (None, false, EngineOrder::Stop));
    assert_eq!(ordered(&app, captain), None, "the cancel clears the captain's target");
}

/// The original's slot rules for a captain (procyon-re `evidence/ai-captain/`): a move order leaves its target, Stop clears it; the
/// command ship keeps its attack click through Stop (PROVISIONAL, `commands::clear_target`).
#[test]
fn a_move_keeps_a_captains_target_and_stop_clears_it() {
    let mut app = battle();
    app.add_message::<crate::docking::DockMsg>();
    let (me, captain, enemy) = fleet(&mut app);
    loaded(&mut app);
    send(&mut app, Kind::Target { ship: captain, target: Some(enemy), spot: Some(Vec3::Y) });
    send(&mut app, Kind::Target { ship: me, target: Some(enemy), spot: None });
    frame(&mut app, 40);
    assert_eq!(ordered(&app, captain), Some((enemy, Some(Vec3::Y))), "the click's spot is kept with the order");
    send(&mut app, Kind::Move { ship: captain, to: Vec3::new(50.0, 0.0, 50.0), append: false });
    frame(&mut app, 40);
    assert_eq!(ordered(&app, captain).map(|o| o.0), Some(enemy), "a move order leaves the target");
    send(&mut app, Kind::Stop { ship: captain });
    send(&mut app, Kind::Stop { ship: me });
    frame(&mut app, 40);
    assert_eq!(ordered(&app, captain), None, "Stop clears it");
    assert_eq!(ordered(&app, me).map(|o| o.0), Some(enemy));
}

/// The right-click menu's Stop, Hold and Cloak.
#[test]
fn stop_hold_and_cloak_do_what_the_menu_did() {
    let mut app = battle();
    app.add_message::<crate::docking::DockMsg>();
    let (me, captain, enemy) = fleet(&mut app);
    loaded(&mut app);
    {
        let w = app.world_mut();
        let mut s = w.get_mut::<Ship>(me).unwrap();
        (s.waypoints, s.order) = (vec![Vec3::X], EngineOrder::Full);
        crate::ship::FleetPilot::move_to(w, captain, Vec3::Z);
        w.get_mut::<crate::ship::FleetPilot>(captain).unwrap().hold = true;
        w.entity_mut(me).insert(crate::cloak::Cloak::new(false));
    }
    let ship = |app: &App, e| app.world().get::<Ship>(e).unwrap().clone();
    send(&mut app, Kind::Stop { ship: me });
    send(&mut app, Kind::Stop { ship: captain });
    frame(&mut app, 40);
    assert_eq!((ship(&app, me).waypoints.len(), ship(&app, me).order), (0, EngineOrder::Stop));
    let p = app.world().get::<crate::ship::FleetPilot>(captain).unwrap();
    let to = app.world().get::<crate::helm::Order>(captain).unwrap().destination();
    assert_eq!((to, p.hold), (None, true), "Stop leaves the formation hold");
    let msgs: Vec<_> = app.world_mut().resource_mut::<Messages<crate::docking::DockMsg>>().drain().collect();
    assert_eq!(msgs.len(), 2, "Stop also ends a dock routine");
    attack(&mut app, captain, enemy);
    crate::ship::FleetPilot::move_to(app.world_mut(), captain, Vec3::X);
    app.world_mut().get_mut::<Ship>(captain).unwrap().order = EngineOrder::Full;
    send(&mut app, Kind::Hold { ship: captain, on: true });
    frame(&mut app, 40);
    assert!(app.world().get::<crate::ship::HoldPosition>(captain).is_some());
    assert_eq!((ship(&app, captain).order, app.world().get::<crate::helm::Order>(captain).unwrap().destination()), (EngineOrder::Stop, None));
    send(&mut app, Kind::Hold { ship: captain, on: false });
    frame(&mut app, 40);
    assert!(app.world().get::<crate::ship::HoldPosition>(captain).is_none());
    send(&mut app, Kind::Cloak { ship: me, on: true });
    send(&mut app, Kind::Cloak { ship: enemy, on: true }); // no cloak: nothing happens
    frame(&mut app, 40);
    assert!(app.world().get::<crate::cloak::Cloak>(me).unwrap().stop_shown(), "Cloak Start: cloaking");
    send(&mut app, Kind::Cloak { ship: me, on: false });
    frame(&mut app, 40);
    assert!(!app.world().get::<crate::cloak::Cloak>(me).unwrap().stop_shown(), "Cloak Stop: decloaking");
}

/// Dock, tow, board and grapple orders reach docking and boarding as the messages the menu and the click sent; the menu's Dock,
/// Tow Start and Board Start end a hold, the click's dock does not.
#[test]
fn dock_tow_board_and_grapple_orders_send_what_the_menu_sent() {
    use crate::boarding::BoardMsg;
    use crate::docking::DockMsg;
    let mut app = battle();
    app.add_message::<DockMsg>().add_message::<BoardMsg>();
    let (me, captain, enemy) = fleet(&mut app);
    loaded(&mut app);
    let held = |app: &mut App| {
        let held = app.world().get::<crate::ship::HoldPosition>(me).is_some();
        app.world_mut().entity_mut(me).insert(crate::ship::HoldPosition);
        held
    };
    held(&mut app);
    let docks = |app: &mut App| app.world_mut().resource_mut::<Messages<DockMsg>>().drain().map(|m| format!("{m:?}")).collect::<Vec<_>>();
    let boards = |app: &mut App| app.world_mut().resource_mut::<Messages<BoardMsg>>().drain().map(|m| format!("{m:?}")).collect::<Vec<_>>();
    let cases: Vec<(Kind, bool, String, bool)> = vec![
        // A left-click dock and the menu's Dock end a hold alike (mission 1's held command ship docks with its tender).
        (Kind::Dock { ship: me, dockee: captain }, false, format!("{:?}", DockMsg::Dock { docker: me, dockee: captain }), true),
        (Kind::Tow { ship: me, towee: Some(captain) }, false, format!("{:?}", DockMsg::TowStart { tower: me, towee: captain }), true),
        (Kind::Tow { ship: me, towee: None }, true, format!("{:?}", DockMsg::TowBreak { tower: me }), true),
        (Kind::CancelDock { ship: me }, true, format!("{:?}", DockMsg::CancelShip(me)), true),
        (Kind::Board { ship: me, target: Some(enemy) }, false, format!("{:?}", BoardMsg::Board { boarder: me, target: enemy }), false),
        (Kind::Board { ship: me, target: None }, true, format!("{:?}", BoardMsg::Unboard { boarder: me }), false),
        (Kind::Grapple { ship: me, target: Some(enemy) }, true, format!("{:?}", BoardMsg::Grapple { grappler: me, target: enemy }), false),
        (Kind::Grapple { ship: me, target: None }, true, format!("{:?}", BoardMsg::Ungrapple { grappler: me }), false),
    ];
    for (kind, keeps_hold, msg, dock) in cases {
        send(&mut app, kind.clone());
        frame(&mut app, 40);
        assert_eq!(held(&mut app), keeps_hold, "{kind:?}");
        let (d, b) = (docks(&mut app), boards(&mut app));
        assert_eq!(if dock { (d, b) } else { (b, d) }, (vec![msg], vec![]), "{kind:?}");
    }
    app.world_mut().entity_mut(me).insert(crate::boarding::GrappleOrder(enemy));
    send(&mut app, Kind::DropGrapple { ship: me });
    frame(&mut app, 40);
    assert!(app.world().get::<crate::boarding::GrappleOrder>(me).is_none());
    // A new waypoint ends a grapple still on its way, as it ends a dock (#693): the move is the ship's order now, and the grapple
    // routine ends itself when it next runs (`boarding::grapple::grapple_orders`, #288).
    app.world_mut().entity_mut(me).insert(crate::boarding::GrappleOrder(enemy));
    assert_eq!(app.world().get::<crate::helm::Order>(me), Some(&crate::helm::Order::Grapple(enemy)), "the grapple is the ship's order");
    send(&mut app, Kind::Move { ship: me, to: Vec3::new(50.0, 0.0, 50.0), append: false });
    frame(&mut app, 40);
    assert_eq!(app.world().get::<crate::helm::Order>(me), Some(&crate::helm::Order::Course), "a move replaces the grapple order");
}

/// Panic fire and indirect shots act on the command ship's own gunnery state only.
#[test]
fn panic_fire_and_lob_shots_are_the_command_ships() {
    let mut app = battle();
    let (me, captain, _) = fleet(&mut app);
    loaded(&mut app);
    send(&mut app, Kind::PanicFire { ship: captain });
    send(&mut app, Kind::Lob { ship: captain, shot: Some((2, Vec3::X)) });
    frame(&mut app, 40);
    assert_eq!(manual_fire(&app, me), crate::combat::ManualFire::default(), "a captain has no panic button or armed bank");
    assert!(app.world().get::<crate::combat::ManualFire>(captain).is_none());
    send(&mut app, Kind::PanicFire { ship: me });
    send(&mut app, Kind::Lob { ship: me, shot: Some((2, Vec3::X)) });
    frame(&mut app, 40);
    assert_eq!((manual_fire(&app, me).panic, manual_fire(&app, me).shot), (true, Some((2, Vec3::X))));
    send(&mut app, Kind::Lob { ship: me, shot: None });
    frame(&mut app, 40);
    assert_eq!(manual_fire(&app, me).shot, None, "a gun-bank click drops a shot not fired yet");
    send(&mut app, Kind::AutoFire { ship: captain, on: true });
    frame(&mut app, 40);
    assert!(!manual_fire(&app, me).auto, "a captain's order does not touch the command ship, and auto fire starts off");
    send(&mut app, Kind::AutoFire { ship: me, on: true });
    frame(&mut app, 40);
    assert!(manual_fire(&app, me).auto, "auto fire on");
    send(&mut app, Kind::AutoFire { ship: me, on: false });
    frame(&mut app, 40);
    assert!(!manual_fire(&app, me).auto, "and off again");
}

/// Everything a player can click has an id: ships, armed bases and rocks by creation number, space animals too, and map scenery
/// without one (a base without guns, an island) by its place in the map's object list. Numbers of different kinds do not mix.
#[test]
fn space_animals_and_bases_without_guns_have_ids() {
    use crate::scenario::SceneryIndex;
    let mut app = battle();
    let (me, _, enemy) = fleet(&mut app);
    let w = app.world_mut();
    let whale = w.spawn((crate::environment::SpaceAnimal::new("Whales", 5.0, 1, true), SpawnIndex(0))).id();
    let stockade = w.spawn((Transform::default(), SceneryIndex(4))).id();
    let island = w.spawn((Transform::default(), SceneryIndex(0))).id();
    let armed = w.spawn((crate::combat::ArmedBase { class: 0 }, SpawnIndex(0), SceneryIndex(5))).id();
    let shell = w.spawn(SpawnIndex(0)).id();
    let id = |w: &World, e| NetId::of(w, e);
    let w = app.world_mut();
    assert_eq!(id(w, whale), Some(NetId { kind: NetKind::Animal, index: 0 }));
    assert_eq!(id(w, stockade), Some(NetId { kind: NetKind::Scenery, index: 4 }));
    assert_eq!(id(w, armed), Some(NetId { kind: NetKind::ArmedBase, index: 0 }), "a numbered kind keeps its creation number");
    assert_eq!(id(w, shell), None, "nothing to click");
    for e in [me, enemy, whale, stockade, island, armed] {
        let found = id(w, e).unwrap().find(w);
        assert_eq!(found, Some(e), "{:?}", id(w, e));
    }
    let saved = Saved::save(w, &Kind::Dock { ship: me, dockee: stockade }).unwrap();
    assert_eq!(serde_json::to_string(&saved).unwrap(), r#"{"dock":{"ship":{"kind":"ship","index":0},"dockee":{"kind":"scenery","index":4},"release":true}}"#);
    assert_eq!(saved.load(w), Some(Kind::Dock { ship: me, dockee: stockade }));
    // A recording of a left-click dock (`release` false) loads as a dock order, which now ends a hold too.
    let old: Saved = serde_json::from_str(r#"{"dock":{"ship":{"kind":"ship","index":0},"dockee":{"kind":"scenery","index":4},"release":false}}"#).unwrap();
    assert_eq!(old.load(w), Some(Kind::Dock { ship: me, dockee: stockade }));
    assert!(Saved::save(w, &Kind::Target { ship: me, target: Some(whale), spot: None }).is_ok(), "a whale is a target with an id");
}

/// Two humans in one world: each player's attack click and panic button land on that player's own command ship, never on the
/// other's (one target slot per ship; #369 phase 2 C).
#[test]
fn two_command_ships_each_hold_their_own_target_and_manual_fire() {
    let mut app = battle();
    let (me, _, enemy) = fleet(&mut app);
    let theirs = app.world_mut().spawn((Ship::new(0, Side::Enemy), SpawnIndex(3), Commander(PlayerId(1)))).id();
    loaded(&mut app);
    let push = |app: &mut App, player: u8, kind: Kind| app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(player), kind });
    push(&mut app, 0, Kind::Target { ship: me, target: Some(enemy), spot: Some(Vec3::X) });
    push(&mut app, 1, Kind::Target { ship: theirs, target: Some(me), spot: None });
    push(&mut app, 1, Kind::PanicFire { ship: theirs });
    frame(&mut app, 40);
    assert_eq!(ordered(&app, me), Some((enemy, Some(Vec3::X))));
    assert_eq!(ordered(&app, theirs), Some((me, None)));
    assert_eq!((manual_fire(&app, me).panic, manual_fire(&app, theirs).panic), (false, true));
    push(&mut app, 0, Kind::Target { ship: me, target: None, spot: None });
    frame(&mut app, 40);
    assert_eq!((ordered(&app, me), ordered(&app, theirs).map(|o| o.0)), (None, Some(me)), "clearing one leaves the other");
}

/// `Commander` follows `PlayerShip` (battle start, promotion, loss), and "direct" is decided by the command's player: another
/// player's order to this command ship is not its commander's.
#[test]
fn the_command_ship_is_the_commanders_and_only_its_players_orders_are_direct() {
    let mut app = battle();
    let (me, captain, enemy) = fleet(&mut app);
    loaded(&mut app);
    let w = app.world_mut();
    w.entity_mut(me).remove::<Commander>();
    w.entity_mut(captain).insert(crate::PlayerShip);
    w.flush();
    assert_eq!(w.get::<Commander>(captain), Some(&Commander(PlayerId(0))), "the player ship is player 0's command ship");
    w.entity_mut(captain).remove::<crate::PlayerShip>();
    w.entity_mut(me).insert(crate::PlayerShip);
    w.flush();
    assert_eq!((w.get::<Commander>(captain), w.get::<Commander>(me)), (None, Some(&Commander(PlayerId(0)))), "promotion moves it");
    manual_fire_mut(&mut app, me).panic = true;
    app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(1), kind: Kind::Target { ship: me, target: Some(enemy), spot: None } });
    app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(1), kind: Kind::PanicFire { ship: me } });
    frame(&mut app, 40);
    assert_eq!((ordered(&app, me), manual_fire(&app, me).panic), (None, true), "player 1 does not command player 0's ship");
    send(&mut app, Kind::Target { ship: me, target: Some(enemy), spot: None });
    frame(&mut app, 40);
    assert_eq!(ordered(&app, me).map(|o| o.0), Some(enemy));
}

/// A replay gives each command back to the player who gave it.
#[test]
fn a_replay_keeps_the_player_of_each_command() {
    let header = r#"{"format":4,"version":"0.0.0","seed":5,"args":[],"mods":[]}"#;
    let line = |p: u8| format!(r#"{{"command":{{"at":{{"tick":0}},"player":{p},"order":{{"cease_fire":null}}}}}}"#);
    let text = format!("{header}\n{}\n{}\n", line(0), line(3));
    let (_, replay, _) = Replay::read(text.as_bytes()).unwrap();
    assert_eq!(replay.commands.iter().map(|c| c.1).collect::<Vec<_>>(), [PlayerId(0), PlayerId(3)]);
    let mut app = battle();
    fleet(&mut app);
    app.insert_resource(replay);
    loaded(&mut app);
    let got = replayed(app.world_mut(), At::Tick(0)).unwrap();
    assert_eq!(got.iter().map(|c| c.player).collect::<Vec<_>>(), [PlayerId(0), PlayerId(3)]);
}

/// `--as-player N` in a replay (#369 phase 2 E): N's recorded orders are left out and N's live ones go in at the same tick; the
/// other players' come from the log, and a live order of theirs is dropped.
#[test]
fn a_replay_as_one_player_takes_that_players_orders_live_and_the_others_from_the_log() {
    let header = r#"{"format":4,"version":"0.0.0","seed":5,"args":[],"mods":[]}"#;
    let line = |p: u8| format!(r#"{{"command":{{"at":{{"tick":0}},"player":{p},"order":{{"cease_fire":null}}}}}}"#);
    let text = format!(
        "{header}
{}
{}
",
        line(0),
        line(1)
    );
    let (_, mut replay, _) = Replay::read(text.as_bytes()).unwrap();
    replay.live = Some(PlayerId(1));
    let mut app = battle();
    fleet(&mut app);
    app.insert_resource(replay);
    loaded(&mut app);
    let got = replayed(app.world_mut(), At::Tick(0)).unwrap();
    assert_eq!(got.iter().map(|c| c.player).collect::<Vec<_>>(), [PlayerId(0)], "player 1's recorded order is left out");
    let sent = vec![PlayerCommand { player: PlayerId(1), kind: Kind::FleetAttack }, PlayerCommand { player: PlayerId(0), kind: Kind::FleetAttack }];
    let live = live_in_replay(app.world(), sent);
    assert_eq!(live, [PlayerCommand { player: PlayerId(1), kind: Kind::FleetAttack }], "only the live player's own orders go in");
    let r = app.world().resource::<Replay>();
    assert!(r.takes_live(PlayerId(1)) && !r.takes_live(PlayerId(0)));
}

#[test]
fn a_command_keeps_its_meaning_through_the_file() {
    let mut app = battle();
    let (me, _, enemy) = fleet(&mut app);
    let kinds = [
        Kind::Engine { ship: me, engine: Engine::Faster },
        Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Emergency) },
        Kind::Target { ship: me, target: Some(enemy), spot: Some(Vec3::new(0.25, -1.5, 3.0)) },
        Kind::Target { ship: me, target: None, spot: None },
        Kind::Move { ship: me, to: Vec3::new(10.0, 0.0, -20.5), append: true },
        Kind::Course { ship: me, points: vec![Vec3::new(1.0, 0.0, 2.0), Vec3::new(-3.0, 0.0, 4.0)], release: false },
        Kind::Cancel { ship: me },
        Kind::Stop { ship: me },
        Kind::Hold { ship: me, on: true },
        Kind::Cloak { ship: me, on: false },
        Kind::Dock { ship: me, dockee: enemy },
        Kind::Tow { ship: me, towee: None },
        Kind::Board { ship: me, target: Some(enemy) },
        Kind::Grapple { ship: me, target: None },
        Kind::CancelDock { ship: me },
        Kind::DropGrapple { ship: me },
        Kind::Formation { formation: crate::ship::Formation::EchelonLeft, hold: true },
        Kind::FleetAttack,
        Kind::CeaseFire,
        Kind::Promote { ship: me },
        Kind::PanicFire { ship: me },
        Kind::Lob { ship: me, shot: Some((3, Vec3::new(5.0, 0.0, -7.0))) },
        Kind::Lob { ship: me, shot: None },
        Kind::FireBank { ship: me, bank: 4 },
        Kind::AutoFire { ship: me, on: false },
        Kind::Detonate { ship: me, bank: 5 },
        Kind::Alliance { with: PlayerId(2) },
    ];
    for kind in kinds {
        let saved = Saved::save(app.world(), &kind).unwrap();
        let text = serde_json::to_string(&Line::Command { at: At::Tick(7), player: PlayerId(0), order: saved }).unwrap();
        assert!(!text.contains("Ship_") && !text.contains("index\":0,\"kind"), "ids only: {text}");
        let Line::Command { order, .. } = serde_json::from_str(&text).unwrap() else { panic!("{text}") };
        assert_eq!(order.load(app.world_mut()), Some(kind), "{text}");
    }
    let unnumbered = app.world_mut().spawn(Transform::default()).id();
    assert!(Saved::save(app.world(), &Kind::Target { ship: me, target: Some(unnumbered), spot: None }).is_err(), "no id, no line");
    let json = serde_json::to_string(&Saved::save(app.world(), &Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) }).unwrap()).unwrap();
    assert_eq!(json, r#"{"engine":{"ship":{"kind":"ship","index":0},"engine":{"to":2}}}"#);
}

#[test]
fn a_recording_reads_back_with_its_frames_unpacked() {
    let header = r#"{"format":4,"version":"0.0.0","seed":5,"args":["--map","red_rover"],"mods":[]}"#;
    let text = format!(
        "{header}\n{}\n{}\n{}\n",
        r#"{"frames":[[0,0],[16000000,0,3],[33000000,1]]}"#,
        r#"{"command":{"at":{"frame":2},"player":0,"order":{"engine":{"ship":{"kind":"ship","index":0},"engine":"slower"}}}}"#,
        r#"{"unrecorded":{"at":{"tick":4},"what":"an object without an id"}}"#
    );
    let (h, replay, unrecorded) = Replay::read(text.as_bytes()).unwrap();
    assert_eq!((h.seed, h.args.as_slice(), unrecorded), (5, ["--map".to_string(), "red_rover".to_string()].as_slice(), 1));
    let ms = |m: u64| Duration::from_millis(m);
    assert_eq!(replay.frames, vec![(ms(0), 0), (ms(16), 0), (ms(16), 0), (ms(16), 0), (ms(33), 1)]);
    assert_eq!(replay.commands, vec![(At::Frame(2), PlayerId(0), Saved::Engine { ship: NetId { kind: NetKind::Ship, index: 0 }, engine: SavedEngine::Slower })]);
    assert!(Replay::read(header.replace("\"format\":4", &format!("\"format\":{}", FORMAT + 1)).as_bytes()).is_err(), "a newer format is refused");
    assert!(Replay::read(header.replace("\"format\":4", "\"format\":3").as_bytes()).is_err(), "a recording made with the platform maths (format 3) is refused");
}

#[test]
fn the_recorded_arguments_are_the_ones_that_decide_the_battle() {
    let args: Vec<String> =
        ["game", "--lobby", "map=x", "--speed", "16", "--script", "commands", "--fixed-step", "--seed", "3", "--replay", "f.jsonl"].iter().map(|s| s.to_string()).collect();
    assert_eq!(scenario_args(&args), ["--lobby", "map=x", "--seed", "3"]);
    let header =
        Header { format: FORMAT, version: "x".into(), seed: 3, args: scenario_args(&args), mods: vec![], from_menu: false, skirmish: None, difficulty: None, tick_clock: false };
    assert_eq!(mismatch(&header, &args, 3, &[]), None);
    assert!(mismatch(&header, &args, 4, &[]).unwrap().contains("--seed 3"));
    assert!(mismatch(&header, &["game".to_string(), "--map".to_string(), "y".to_string()], 3, &[]).is_some());
    assert!(mismatch(&header, &args, 3, &["remaster".to_string()]).is_some());
    let menu = Header { args: vec![], from_menu: true, ..header };
    assert!(mismatch(&menu, &["game".to_string()], 3, &[]).unwrap().contains("menus"), "a battle set up in the menus is refused, not replayed wrong");
    assert!(sets_up_battle(&scenario_args(&args)) && !sets_up_battle(&[]));
}

/// A battle launched from the lobby keeps the lobby's setup instead of `--lobby`, and replays from `--replay <file>` alone.
#[test]
fn a_lobby_battle_keeps_its_setup_and_replays_without_arguments() {
    let setup = crate::menu::SkirmishSetup::parse(r#"{"map":"m","points":300,"limit":5,"slots":[{"kind":"human","race":"navy","team":0,"flag":0}]}"#).unwrap();
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let header = Header::new(0, &a(&["game", "--lobby", "map=m;slots=human,computer", "--speed", "4"]), Some(setup.clone()), None);
    assert_eq!((header.format, header.args.as_slice(), header.from_menu), (FORMAT, [].as_slice(), false));
    assert_eq!(mismatch(&header, &a(&["game", "--replay", "f"]), 0, &mod_names()), None);
    assert!(mismatch(&header, &a(&["game", "--replay", "f", "--lobby", "map=m"]), 0, &mod_names()).unwrap().contains("leave out --lobby"));
    let menu = Header::new(0, &a(&["game"]), Some(setup.clone()), None);
    assert!(!menu.from_menu, "a skirmish set up by hand in the menus replays");
    assert!(Header::new(0, &a(&["game"]), None, None).from_menu, "a campaign mission from the menus is still refused");
    assert_eq!(Header::new(0, &a(&["game", "--map", "x"]), None, None).args, ["--map", "x"]);
    assert!(!Header::new(0, &a(&["game", "--try-weapon", "Gun_X"]), None, None).from_menu, "a try-weapon battle replays (#1039)");
    // The header line round-trips, and `recorded_setup` finds the setup for the launch.
    let path = std::env::temp_dir().join(format!("openprocyon-commands-setup-{}.jsonl", std::process::id()));
    std::fs::write(&path, format!("{}\n{{\"frames\":[]}}\n", serde_json::to_string(&header).unwrap())).unwrap();
    let found = recorded_setup(&a(&["game", "--replay", &path.to_string_lossy()]));
    let read = Replay::read(std::io::BufReader::new(std::fs::File::open(&path).unwrap())).map(|r| r.0);
    let _ = std::fs::remove_file(&path);
    assert_eq!(found, Some(setup));
    assert_eq!(read.unwrap(), header);
    assert_eq!(recorded_setup(&a(&["game", "--replay", "/no/such/file"])), None);
}

#[test]
fn a_recording_keeps_no_paths() {
    let args: Vec<String> =
        ["game", "--map", "red_rover", "--mod", "/home/someone/mods/hunter", "--rule-report", "C:/Users/someone/r.json"].iter().map(|s| s.to_string()).collect();
    assert_eq!(scenario_args(&args), ["--map", "red_rover"], "mods are compared by folder name; no folder of the player's goes in the file");
}

#[test]
fn a_damaged_recording_cannot_ask_for_unbounded_frames() {
    let header = r#"{"format":4,"version":"0.0.0","seed":5,"args":[],"mods":[]}"#;
    let text = format!(
        "{header}
{{\"frames\":[[16000000,0,18446744073709551615]]}}
"
    );
    assert!(Replay::read(text.as_bytes()).unwrap_err().contains("frames"));
}

/// #1064: the recorder starts with the run, a network match's seed comes with the host's Launch: the header has the battle's own.
#[test]
fn the_header_holds_the_seed_the_battle_plays_with() {
    let path = std::env::temp_dir().join(format!("openprocyon-commands-seed-{}.jsonl", std::process::id()));
    // How the machine reached the match is not the battle's, nor for a file meant for bug reports.
    let args: Vec<String> = ["game", "--map", "m", "--relay", "host:1", "--join-code", "K7QXM", "--name", "Bob"].map(Into::into).into();
    let mut app = battle();
    let file = std::fs::File::create(&path).unwrap();
    app.insert_resource(Recorder { out: std::io::BufWriter::new(file), pending: Some(args.clone()), frames: vec![], warned: false });
    app.insert_resource(crate::combat::SimRng::new(1064));
    loaded(&mut app);
    frame(&mut app, 16);
    drop(app);
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let header: Header = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(header.seed, 1064);
    assert_eq!(header.args, ["--map", "m"]);
    assert_eq!(mismatch(&header, &args, header.seed, &header.mods), None);
}

#[test]
fn frames_held_back_are_written_when_the_recorder_goes() {
    let path = std::env::temp_dir().join(format!("openprocyon-commands-drop-{}.jsonl", std::process::id()));
    let mut rec = Recorder { out: std::io::BufWriter::new(std::fs::File::create(&path).unwrap()), pending: None, frames: vec![], warned: false };
    rec.frame(Duration::from_millis(16), 0);
    drop(rec);
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(text.trim(), r#"{"frames":[[16000000,0]]}"#);
}

/// A restart or a new battle starts the clock again: orders answer at once while paused in every battle, not only the first, and
/// the recording keeps only the first battle.
#[test]
fn orders_work_the_same_in_a_second_battle() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    loaded(&mut app);
    frame(&mut app, 40);
    app.world_mut().insert_resource(crate::loading::Loading::default()); // R: the battle loads again
    frame(&mut app, 40);
    loaded(&mut app);
    frame(&mut app, 40);
    assert_eq!(app.world().resource::<Clock>().battle, 1);
    app.world_mut().resource_mut::<Time<Virtual>>().pause();
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    frame(&mut app, 100);
    assert_eq!(order(&app, me), EngineOrder::Full, "paused in a second battle: still applied at the end of the frame");
    app.world_mut().resource_mut::<Time<Virtual>>().unpause();
    send(&mut app, Kind::Engine { ship: me, engine: Engine::Slower });
    frame(&mut app, 40);
    assert_eq!(order(&app, me), EngineOrder::Slow);
}

/// Past the end of its recording a replay hands the battle back: live orders work again.
#[test]
fn live_orders_work_again_after_the_end_of_a_replay() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    app.insert_resource(Replay {
        frames: vec![(Duration::from_millis(40), 1); 2],
        commands: vec![],
        finished: false,
        live: None,
        lockstep: false,
        syncs: default(),
        source: None,
        handovers: vec![],
        tick_clock: false,
    })
    .add_systems(Last, replay_clock);
    loaded(&mut app);
    for _ in 0..4 {
        app.update();
    }
    assert!(app.world().resource::<Replay>().finished);
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    frame(&mut app, 40);
    assert_eq!(order(&app, me), EngineOrder::Full);
}

/// The point of the log: a session on a jittery clock, with a pause and orders given at odd moments, is recorded, and the replay
/// on a different frame rate runs the same ticks in the same frames and applies every order at the same moment.
#[test]
fn a_recorded_session_replays_tick_for_tick_on_another_frame_rate() {
    let path = std::env::temp_dir().join(format!("openprocyon-commands-test-{}.jsonl", std::process::id()));
    // Record: frames of varying length, orders on zero-tick frames, two during a pause.
    let mut app = battle();
    let (me, _, enemy) = fleet(&mut app);
    let file = std::fs::File::create(&path).unwrap();
    let mut rec = Recorder { out: std::io::BufWriter::new(file), pending: None, frames: vec![], warned: false };
    let header = Header { format: FORMAT, version: "test".into(), seed: 1, args: vec![], mods: vec![], from_menu: false, skirmish: None, difficulty: None, tick_clock: false };
    serde_json::to_writer(&mut rec.out, &header).unwrap();
    rec.out.write_all(b"\n").unwrap();
    app.insert_resource(rec);
    loaded(&mut app);
    let script = [17u64, 9, 45, 16, 70, 16, 3, 120, 33, 34, 10];
    let mut seen = vec![];
    for (i, ms) in script.iter().enumerate() {
        match i {
            1 => send(&mut app, Kind::Engine { ship: me, engine: Engine::Faster }),
            3 => send(&mut app, Kind::Target { ship: me, target: Some(enemy), spot: Some(Vec3::Y) }),
            5 => app.world_mut().resource_mut::<Time<Virtual>>().pause(),
            6 => send(&mut app, Kind::Engine { ship: me, engine: Engine::Faster }),
            7 => app.world_mut().resource_mut::<Time<Virtual>>().unpause(),
            8 => send(&mut app, Kind::Engine { ship: me, engine: Engine::Slower }),
            _ => {}
        }
        frame(&mut app, *ms);
        let c = app.world().resource::<Clock>();
        seen.push((c.frame, c.tick, order(&app, me), crate::testutil::command_target(app.world_mut()).is_some()));
    }
    app.world_mut().write_message(AppExit::Success);
    app.update();
    drop(app);
    // Replay: the clock the test would give (16 ms frames, as `battle` leaves it) is replaced by the recording's.
    let (_, replay, unrecorded) = Replay::read(std::io::BufReader::new(std::fs::File::open(&path).unwrap())).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(unrecorded, 0);
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    app.insert_resource(replay).add_systems(Last, replay_clock);
    loaded(&mut app);
    let mut again = vec![];
    for _ in &script {
        send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Stop) }); // live input is ignored in a replay
        app.update(); // the replay sets each frame's clock
        let c = app.world().resource::<Clock>();
        again.push((c.frame, c.tick, order(&app, me), crate::testutil::command_target(app.world_mut()).is_some()));
    }
    assert_eq!(again, seen);
}

/// An attack order against a ship of no player (allied with every player) is dropped; one against a hostile stands.
#[test]
fn an_attack_order_on_a_thing_of_no_player_is_dropped() {
    let mut app = battle();
    let (_, captain, enemy) = fleet(&mut app);
    let nobody = app.world_mut().spawn((Ship::new(0, crate::alliance::NEUTRAL), SpawnIndex(3))).id();
    loaded(&mut app);
    send(&mut app, Kind::Target { ship: captain, target: Some(nobody), spot: None });
    frame(&mut app, 40);
    assert_eq!(ordered(&app, captain), None, "dropped");
    send(&mut app, Kind::Target { ship: captain, target: Some(enemy), spot: None });
    frame(&mut app, 40);
    assert_eq!(ordered(&app, captain).map(|o| o.0), Some(enemy));
}

/// A player's Attack, and "fire when possible", make the ship Aggressive (PROVISIONAL).
#[test]
fn an_attack_or_fire_when_possible_order_makes_the_ship_aggressive() {
    use crate::rules::Stance;
    let mut app = battle();
    let (_, captain, enemy) = fleet(&mut app);
    let stance = |app: &App| app.world().get::<crate::campaign::MissionShip>(captain).unwrap().stance;
    app.world_mut().entity_mut(captain).insert(crate::campaign::MissionShip { stance: Stance::Neutral, ..default() });
    loaded(&mut app);
    send(&mut app, Kind::Target { ship: captain, target: Some(enemy), spot: None });
    frame(&mut app, 40);
    assert_eq!(stance(&app), Stance::Aggressive);
    app.world_mut().get_mut::<crate::campaign::MissionShip>(captain).unwrap().stance = Stance::Defensive;
    let owner = app.world().resource::<crate::ship::Fleets>().local;
    app.world_mut().resource_mut::<crate::ship::Fleets>().groups.get_mut(&owner).unwrap().cease_fire = true;
    send(&mut app, Kind::CeaseFire);
    frame(&mut app, 40);
    assert_eq!(stance(&app), Stance::Aggressive, "fire when possible");
}

/// `fleet_world` with a second human: player 1 commands the "Ally" fleet (`ids[3]`, `ids[4]`; `ids[4]` its command ship), player 0
/// (local) the "Player" fleet (`ids[0]` its command ship, `ids[1]`, `ids[2]`).
fn two_humans() -> (World, [Entity; 6]) {
    let (mut w, ids) = crate::ship::movement_tests::fleet_world();
    let player = |side| Player { side, human: true };
    w.insert_resource(Players { list: [(PlayerId(0), player(Side::Player)), (PlayerId(1), player(Side(2)))].into(), local: PlayerId(0), ..Default::default() });
    w.get_mut::<Ship>(ids[3]).unwrap().side = Side(2);
    w.entity_mut(ids[3]).insert(crate::ship::FleetMember(1));
    w.entity_mut(ids[4]).insert(crate::ship::FleetMember(0));
    crate::ship::reconcile_fleets(&mut w);
    (w, ids)
}

fn commander(w: &mut World, player: u8) -> Vec<Entity> {
    w.query::<(Entity, &Commander)>().iter(w).filter(|(_, c)| c.0 == PlayerId(player)).map(|(e, _)| e).collect()
}

#[test]
#[ignore = "needs imported assets"]
fn each_human_has_a_command_ship_and_the_view_marks_only_the_local_ones() {
    let (mut w, ids) = two_humans();
    assert_eq!(commander(&mut w, 0), [ids[0]]);
    assert_eq!(commander(&mut w, 1), [ids[4]], "player 1's fleet gets its own command ship");
    let marked: Vec<Entity> = w.query_filtered::<Entity, With<crate::PlayerShip>>().iter(&w).collect();
    assert_eq!(marked, [ids[0]], "the view's marker stays on the local player's");
    assert_eq!(w.resource::<crate::ship::Fleets>().groups[&Side(2)].members, [ids[4], ids[3]]);
    // Player 1's command ship sinks: the next ship of its fleet takes over, player 0's stays.
    w.get_mut::<crate::combat::Health>(ids[4]).unwrap().destroyed = true;
    crate::ship::reconcile_fleets(&mut w);
    assert_eq!(commander(&mut w, 1), [ids[3]]);
    assert_eq!(commander(&mut w, 0), [ids[0]]);
    assert!(w.get::<crate::PlayerShip>(ids[3]).is_none());
}

#[test]
#[ignore = "needs imported assets"]
fn another_players_fleet_orders_and_p_leave_the_local_fleet_and_selection_alone() {
    let (mut w, ids) = two_humans();
    let selected = w.resource::<crate::ship::Fleets>().selected;
    apply(&mut w, PlayerId(1), &Kind::Promote { ship: ids[3] });
    assert_eq!(commander(&mut w, 1), [ids[3]], "P moves player 1's command ship");
    assert_eq!(commander(&mut w, 0), [ids[0]]);
    assert_eq!(w.resource::<crate::ship::Fleets>().selected, selected, "only the local player's selection follows a P");
    assert_eq!(w.resource::<crate::ship::Fleets>().roster(), &[ids[0], ids[1], ids[2]]);
    assert!(w.get::<crate::PlayerShip>(ids[3]).is_none() && w.get::<crate::PlayerShip>(ids[0]).is_some());
    apply(&mut w, PlayerId(1), &Kind::Promote { ship: ids[1] });
    assert_eq!(commander(&mut w, 0), [ids[0]], "a P naming another player's ship does nothing");
    apply(&mut w, PlayerId(1), &Kind::Formation { formation: crate::ship::Formation::Diamond, hold: true });
    let fleets = w.resource::<crate::ship::Fleets>();
    assert_eq!(fleets.groups[&Side(2)].formation, crate::ship::Formation::Diamond);
    assert_eq!(fleets.groups[&Side::Player].formation, crate::ship::Formation::None, "the sender's fleet takes the formation");
    assert!(w.get::<crate::ship::FleetPilot>(ids[4]).unwrap().hold);
    assert!(!w.get::<crate::ship::FleetPilot>(ids[1]).unwrap().hold);
    apply(&mut w, PlayerId(1), &Kind::CeaseFire);
    assert!(w.resource::<crate::ship::Fleets>().groups[&Side(2)].cease_fire);
    assert!(!w.resource::<crate::ship::Fleets>().groups[&Side::Player].cease_fire);
    // A player with no fleet orders nothing.
    apply(&mut w, PlayerId(7), &Kind::CeaseFire);
    assert!(!w.resource::<crate::ship::Fleets>().groups[&Side::Player].cease_fire);
}

#[test]
#[ignore = "needs imported assets"]
fn in_single_player_the_command_ship_carries_both_marks() {
    let (mut w, ids) = crate::ship::movement_tests::fleet_world();
    let both = |w: &mut World| {
        let a: Vec<Entity> = w.query_filtered::<Entity, With<Commander>>().iter(w).collect();
        let b: Vec<Entity> = w.query_filtered::<Entity, With<crate::PlayerShip>>().iter(w).collect();
        assert_eq!(a, b);
        assert_eq!(a.len(), 1);
        a[0]
    };
    assert_eq!(both(&mut w), ids[0]);
    assert!(crate::ship::promote(&mut w, PlayerId(0), ids[2], false));
    assert_eq!(both(&mut w), ids[2]);
    w.get_mut::<crate::combat::Health>(ids[2]).unwrap().destroyed = true;
    crate::ship::reconcile_fleets(&mut w);
    assert_eq!(both(&mut w), ids[0], "the hand-over after a loss moves both");
    w.get_mut::<Ship>(ids[0]).unwrap().side = Side::Enemy;
    crate::ship::reconcile_fleets(&mut w);
    assert_eq!(both(&mut w), ids[1], "and so does the one after a capture");
}

#[test]
fn orders_are_the_local_players_and_a_tick_applies_them_by_player() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    // Player 1 is the local player here, so (with no players table) it commands the local fleet's side.
    let them = app.world_mut().spawn((Ship::new(0, Side::Player), SpawnIndex(3), Commander(PlayerId(1)))).id();
    app.world_mut().resource_mut::<Players>().local = PlayerId(1);
    app.world_mut().run_system_once(|mut orders: Orders| orders.send(Kind::Engine { ship: Entity::PLACEHOLDER, engine: Engine::Faster })).unwrap();
    assert_eq!(app.world().resource::<Outbox>().0[0].player, PlayerId(1), "an order is stamped with the local player");
    app.world_mut().resource_mut::<Outbox>().0.clear();
    loaded(&mut app);
    // Player 1 sent first, but player 0 goes first: its hold stops the ship, then player 1's step up makes it Slow (the other way
    // round the hold would leave it stopped). A hold is no engine order, so player 0 (no fleet without a table) may give it.
    app.world_mut().get_mut::<Ship>(them).unwrap().order = EngineOrder::Full;
    app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(1), kind: Kind::Engine { ship: them, engine: Engine::Faster } });
    app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(0), kind: Kind::Hold { ship: them, on: true } });
    frame(&mut app, 40);
    assert_eq!(order(&app, them), EngineOrder::Slow, "player 0's hold, then player 1's step up");
    assert_eq!(order(&app, me), EngineOrder::Stop);
}

/// A ship's ordered target and spot (its target slot with the override flag clear).
fn ordered(app: &App, e: Entity) -> Option<(Entity, Option<Vec3>)> {
    app.world().get::<crate::ship::TargetSlot>(e).and_then(crate::ship::TargetSlot::ordered)
}
fn manual_fire(app: &App, e: Entity) -> crate::combat::ManualFire {
    *app.world().get::<crate::combat::ManualFire>(e).expect("a command ship")
}
fn manual_fire_mut(app: &mut App, e: Entity) -> Mut<'_, crate::combat::ManualFire> {
    app.world_mut().get_mut::<crate::combat::ManualFire>(e).expect("a command ship")
}

/// An attack order on a captain, as `apply` gives it.
fn attack(app: &mut App, e: Entity, target: Entity) {
    crate::ship::FleetPilot::attack(app.world_mut(), e);
    *app.world_mut().get_mut::<crate::ship::TargetSlot>(e).unwrap() = crate::ship::TargetSlot::order(Some(target), None);
}

/// #369 D: a ship captured by boarding follows its new owner at once. Every machine drops the old owner's order to it alike.
#[test]
fn a_captured_ship_takes_orders_from_its_new_owner_only() {
    let mut app = battle();
    app.add_message::<crate::docking::DockMsg>();
    let (_, captain, _) = fleet(&mut app);
    app.world_mut().insert_resource(a_match());
    app.world_mut().entity_mut(captain).insert(crate::ship::FleetMember(1));
    loaded(&mut app);
    let push = |app: &mut App, player: u8, to: Vec3| {
        app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(player), kind: Kind::Move { ship: captain, to, append: false } })
    };
    // Two humans: a match, where an order runs `INPUT_DELAY` ticks after the tick it was given for.
    let through = |app: &mut App| (0..=lockstep::INPUT_DELAY).for_each(|_| frame(app, 33));
    let destination = |app: &App| app.world().get::<crate::helm::Order>(captain).unwrap().destination();
    push(&mut app, 1, Vec3::Z);
    through(&mut app);
    assert_eq!(destination(&app), None, "another player's order to our ship is dropped");
    push(&mut app, 0, Vec3::X);
    through(&mut app);
    assert_eq!(destination(&app), Some(Vec3::X), "the owner's goes through");
    // Boarded and taken: the ship is the captor's now.
    app.world_mut().get_mut::<Ship>(captain).unwrap().side = Side::Enemy;
    push(&mut app, 0, Vec3::NEG_X);
    through(&mut app);
    assert_eq!(destination(&app), Some(Vec3::X), "after the capture the old owner's move is dropped");
    push(&mut app, 1, Vec3::Z);
    through(&mut app);
    assert_eq!(destination(&app), Some(Vec3::Z), "and the new owner's is applied");
}

/// #369 D: "a human player" is per owner. A second human's ships count on any team; an allied computer fleet on the human's side
/// does not. Without a players table the local fleet is the human's, as before.
#[test]
fn a_human_players_ships_are_human_on_any_team_and_an_allied_computers_are_not() {
    use crate::ship::{FleetMember, Fleets, is_human_ship};
    let entry = |side, human| Player { side, human };
    let players = Players {
        list: [(PlayerId(0), entry(Side::Player, true)), (PlayerId(1), entry(Side(3), true)), (PlayerId(2), entry(Side(2), false))].into(),
        local: PlayerId(0),
        ..Default::default()
    };
    let fleets = Fleets { local: Side::Player, ..default() };
    let ship = FleetMember(0);
    assert!(is_human_ship(Side::Player, Some(&ship), Some(&players), Some(&fleets)));
    assert!(is_human_ship(Side(3), Some(&ship), Some(&players), Some(&fleets)), "the second human, on another team");
    assert!(!is_human_ship(Side(2), Some(&ship), Some(&players), Some(&fleets)), "an allied computer fleet");
    assert!(is_human_ship(Side::Player, None, Some(&players), Some(&fleets)), "a ship of no fleet on the player's side, as before");
    assert!(!is_human_ship(Side(3), Some(&ship), None, Some(&fleets)), "no table: only the local fleet");
    assert!(is_human_ship(Side::Player, Some(&ship), None, Some(&fleets)));
}

/// The difficulty is battle setup (#692): the header records it, a replay plays at the recorded level whatever the local option, and
/// an older recording without it still reads (the local option then).
#[test]
fn a_recording_keeps_its_difficulty_and_a_replay_plays_at_it() {
    let header = Header::new(1, &[], None, Some(0));
    let line = serde_json::to_string(&header).unwrap();
    assert!(line.contains("\"difficulty\":0"), "{line}");
    assert_eq!(serde_json::from_str::<Header>(&line).unwrap().difficulty, Some(0));
    let old = line.replace(",\"difficulty\":0", "");
    assert_eq!(serde_json::from_str::<Header>(&old).unwrap().difficulty, None, "an older recording still reads");
    let mut world = World::new();
    assert_eq!(crate::scenario::Difficulty::of(&world).0, crate::menu::difficulty(), "no replay: the local option");
    world.insert_resource(RecordedLevel(if crate::menu::difficulty() == 0 { 2 } else { 0 }));
    assert_eq!(crate::scenario::Difficulty::of(&world).0, world.resource::<RecordedLevel>().0, "a replay: the recorded level");
}

/// An order naming a point beyond `MAX_COORD` is dropped whole, on every machine alike (#369 section 7): a far move, one far point in
/// a course, a far aim spot or lobbed shot. A point inside the bound still applies.
#[test]
fn an_order_with_a_point_beyond_the_world_is_dropped_whole() {
    let mut app = battle();
    app.add_message::<crate::docking::DockMsg>();
    let (me, _, enemy) = fleet(&mut app);
    loaded(&mut app);
    let (near, far) = (Vec3::new(MAX_COORD, 0.0, -MAX_COORD), Vec3::new(0.0, 0.0, 3.0e38));
    let waypoints = |app: &App| app.world().get::<Ship>(me).unwrap().waypoints.clone();
    send(&mut app, Kind::Move { ship: me, to: far, append: false });
    frame(&mut app, 40);
    assert!(waypoints(&app).is_empty(), "a far move does nothing");
    send(&mut app, Kind::Move { ship: me, to: near, append: false });
    frame(&mut app, 40);
    // A point on the bound applies; the ship's border zone (the world box) then clamps it to the box's edge (#951).
    let applied = waypoints(&app);
    let world = app.world().get::<Ship>(me).unwrap().zone.world;
    assert!(applied.len() == 1 && ((applied[0].x - world.max.x).abs() < 1e-2 || (-applied[0].z - world.max.y).abs() < 1e-2), "{applied:?}");
    send(&mut app, Kind::Course { ship: me, points: vec![Vec3::X, far, Vec3::Z], release: false });
    frame(&mut app, 40);
    assert_eq!(waypoints(&app), applied, "a course with one far point is dropped whole");
    // A fleet captain's destination is clamped once, when the order is given.
    let captain = app.world().resource::<crate::ship::Fleets>().groups.values().next().unwrap().members[1];
    send(&mut app, Kind::Move { ship: captain, to: Vec3::new(5000.0, 0.0, 0.0), append: false });
    frame(&mut app, 40);
    let dest = app.world().get::<crate::helm::Order>(captain).unwrap().destination();
    assert_eq!(dest, Some(Vec3::new(world.max.x, 0.0, 0.0)), "the captain's destination is on the box's edge");
    send(&mut app, Kind::Target { ship: me, target: Some(enemy), spot: Some(far) });
    send(&mut app, Kind::Lob { ship: me, shot: Some((2, far)) });
    frame(&mut app, 40);
    assert!(!manual_fire(&app, me).volley && manual_fire(&app, me).shot.is_none(), "nor a far aim spot or shot");
}

/// A dock order at a ship or base hostile to the ordered ship is dropped on every machine (#369 phase 4 H): the input offers only
/// friendly docks, a modified machine could send any. A friendly dock still goes through.
#[test]
fn a_dock_order_at_an_enemy_is_dropped() {
    let mut app = battle();
    app.add_message::<crate::docking::DockMsg>();
    let (me, captain, enemy) = fleet(&mut app);
    loaded(&mut app);
    let docks = |app: &mut App| -> Vec<(Entity, Entity)> {
        let msgs: Vec<_> = app.world_mut().resource_mut::<Messages<crate::docking::DockMsg>>().drain().collect();
        msgs.into_iter().filter_map(|m| if let crate::docking::DockMsg::Dock { docker, dockee } = m { Some((docker, dockee)) } else { None }).collect()
    };
    send(&mut app, Kind::Dock { ship: me, dockee: enemy });
    frame(&mut app, 40);
    assert!(docks(&mut app).is_empty(), "no dock with the enemy");
    send(&mut app, Kind::Dock { ship: me, dockee: captain });
    frame(&mut app, 40);
    assert_eq!(docks(&mut app), [(me, captain)], "a friendly dock goes through");
}

/// An order to a destroyed ship is dropped (#369 phase 4 H): the input never gives one.
#[test]
fn an_order_to_a_destroyed_ship_is_dropped() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    let mut wreck = crate::Health::new(&crate::fixed_tests::synthetic_class());
    wreck.destroyed = true;
    app.world_mut().entity_mut(me).insert(wreck);
    loaded(&mut app);
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    frame(&mut app, 40);
    assert_eq!(order(&app, me), EngineOrder::Stop);
    app.world_mut().get_mut::<crate::Health>(me).unwrap().destroyed = false;
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    frame(&mut app, 40);
    assert_eq!(order(&app, me), EngineOrder::Full, "afloat, it takes the order");
}

/// Engine orders and plotted courses are the command ship's only (procyon-re in #708: the original's interface never gives a selected
/// fleet ship either; its captain picks the speed). For any other ship of the sender's they are dropped, on every machine alike.
#[test]
fn engine_orders_and_courses_are_for_the_command_ship_only() {
    let mut app = battle();
    let (me, captain, _) = fleet(&mut app);
    loaded(&mut app);
    let waypoints = |app: &App, e| app.world().get::<Ship>(e).unwrap().waypoints.clone();
    send(&mut app, Kind::Engine { ship: captain, engine: Engine::To(EngineOrder::Full) });
    send(&mut app, Kind::Course { ship: captain, points: vec![Vec3::X, Vec3::Z], release: true });
    frame(&mut app, 40);
    assert_eq!((order(&app, captain), waypoints(&app, captain)), (EngineOrder::Stop, vec![]), "a fleet ship takes neither");
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    send(&mut app, Kind::Course { ship: me, points: vec![Vec3::X, Vec3::Z], release: true });
    frame(&mut app, 40);
    assert_eq!((order(&app, me), waypoints(&app, me)), (EngineOrder::Full, vec![Vec3::X, Vec3::Z]), "the command ship takes both");
}

/// #708: the green destination marker is the local player's last click; another player's move order, which every machine applies,
/// does not place it.
#[test]
fn only_the_local_players_move_order_places_the_destination_marker() {
    let mut app = battle();
    app.add_message::<crate::docking::DockMsg>();
    app.init_resource::<crate::course::LastMoveMark>();
    let (_, captain, _) = fleet(&mut app);
    app.world_mut().insert_resource(a_match());
    app.world_mut().get_mut::<Ship>(captain).unwrap().side = Side::Enemy; // player 1's
    loaded(&mut app);
    let through = |app: &mut App| (0..=lockstep::INPUT_DELAY).for_each(|_| frame(app, 33));
    app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(1), kind: Kind::Move { ship: captain, to: Vec3::Z, append: false } });
    through(&mut app);
    assert_eq!(app.world().get::<crate::helm::Order>(captain).unwrap().destination(), Some(Vec3::Z), "the other player's order is applied");
    assert_eq!(app.world().resource::<crate::course::LastMoveMark>().point, None, "but places no marker here");
}

/// Format 5 (#750 phase 5 L): a network match's recording says its clock was the tick count and when each player was handed to the
/// computer; a format 4 recording still reads, with neither.
#[test]
fn a_network_recording_reads_back_with_its_handovers_and_its_tick_clock() {
    let header = r#"{"format":5,"version":"0.0.0","seed":1,"args":["--seed","1"],"mods":[],"tick_clock":true}"#;
    let text = format!("{header}\n{}\n{}\n", r#"{"frames":[[33000000,1]]}"#, r#"{"handover":{"tick":916,"player":2}}"#);
    let (h, replay, _) = Replay::read(text.as_bytes()).unwrap();
    assert!(h.tick_clock && replay.tick_clock);
    assert_eq!(replay.handovers, [(916, PlayerId(2))]);
    let line = serde_json::to_string(&Line::Handover { tick: 916, player: PlayerId(2) }).unwrap();
    assert_eq!(line, r#"{"handover":{"tick":916,"player":2}}"#);
    let old = r#"{"format":4,"version":"0.0.0","seed":1,"args":[],"mods":[]}"#;
    let (h, replay, _) = Replay::read(old.as_bytes()).unwrap();
    assert!(!h.tick_clock && replay.handovers.is_empty());
}

/// #840: the battle tick runs only in a running battle. In the menus, a network lobby and while a battle loads, the fixed loop's passes
/// run no tick system, so a tick system's own clock (a `Local` timer, as `crew_repair`'s was, #792) never banks time from before the
/// battle's first tick; leaving the battle stops it again.
#[test]
fn no_tick_system_runs_while_no_battle_runs() {
    #[derive(Resource, Default)]
    struct Banked(Duration, u32);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins((crate::battle_schedule, plugin)).insert_resource(State::new(crate::menu::Screen::Lobby)).init_resource::<Banked>().add_systems(
        FixedUpdate,
        (|time: Res<Time>, mut b: ResMut<Banked>| {
            b.0 += time.delta();
            b.1 += 1;
        })
        .in_set(crate::battle::Step::Upkeep),
    );
    let banked = |app: &App| (app.world().resource::<Banked>().0, app.world().resource::<Clock>().tick);
    for _ in 0..30 {
        frame(&mut app, 33);
    }
    assert_eq!(banked(&app), (Duration::ZERO, 0), "the lobby ran no tick");
    app.insert_resource(State::new(crate::menu::Screen::Battle)).insert_resource(crate::loading::Loading::default());
    for _ in 0..30 {
        frame(&mut app, 33);
    }
    assert_eq!(banked(&app), (Duration::ZERO, 0), "a loading battle runs no tick");
    app.world_mut().remove_resource::<crate::loading::Loading>();
    for _ in 0..30 {
        frame(&mut app, 33);
    }
    let (time, ticks) = banked(&app);
    assert!(ticks > 0, "the running battle ticks");
    assert_eq!((time, app.world().resource::<Banked>().1), (BATTLE_TICK * ticks, ticks), "every tick ran the system once, with one tick of time");
    app.insert_resource(State::new(crate::menu::Screen::Main));
    for _ in 0..30 {
        frame(&mut app, 33);
    }
    assert_eq!(app.world().resource::<Banked>().1, ticks, "back in the menus: no tick");
}
