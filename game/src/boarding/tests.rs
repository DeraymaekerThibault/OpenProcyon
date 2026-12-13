use super::ai::{AI_BOARD_CHANCE, AI_MIN_ATTACK};
use super::grapple::{REEL_MIN, SHIP_RANGE, bank_limit, reeled};
use super::*;

const SCHOONER: [u32; 8] = [4, 1, 1, 1, 0, 2, 2, 1]; // Ship_Pirate_Schooner 'Max number of ...'

#[test]
fn strengths_follow_the_crew_counts_and_skill() {
    let green = Strength::ship(SCHOONER, Skill::Green.member());
    assert_eq!((green.fighters, green.crew, green.attack, green.defend), (2, 10, 7, 12));
    let elite = Strength::ship(SCHOONER, Skill::Elite.member());
    assert_eq!((elite.fighters, elite.crew, elite.attack, elite.defend), (8, 40, 28, 48));
    assert_eq!(Strength::ship([0; 8], 0.3).defend, 0, "no crew, no defence");
    assert_eq!(Strength::base(100).defend, 100);
}

#[test]
fn casualties_alternate_by_side_and_end_when_a_side_is_out() {
    let (mut b, mut t) = (Strength::ship(SCHOONER, 0.3), Strength::base(2));
    let attack = b.attack;
    assert!(!casualty(&mut b, &mut t, false), "target 2 -> 1");
    assert_eq!(t.defend, 1);
    assert_eq!(b.attack, attack, "a base has no attack to lose");
    assert!(!casualty(&mut b, &mut t, true));
    assert_eq!((b.attack, b.defend), (attack - 1, 36 - 1));
    assert!(casualty(&mut b, &mut t, false), "target 1 -> 0 ends the fight");
    let mut lost = Strength { attack: 1, ..b };
    assert!(casualty(&mut lost, &mut t, true), "the boarder's last attack point");
    assert_eq!(settle(&mut lost, &mut Strength::ship(SCHOONER, 0.3)), Outcome::Lost);
}

#[test]
fn settling_reads_the_totals_before_normalising_and_takes_losses_from_fighters_first() {
    let (mut b, mut t) = (Strength::ship(SCHOONER, 0.3), Strength::ship(SCHOONER, 0.1)); // defend 36 vs 12
    t.defend = 0; // target wiped out
    b.defend -= 4; // the boarder lost four hands: 3 fighters... fighters 6, crew 30 -> loss 4 from the fighters
    assert_eq!(settle(&mut b, &mut t), Outcome::Won);
    assert_eq!((b.fighters, b.crew, b.defend, b.attack), (2, 30, 32, 17));
    // more losses than fighters spill into the crew
    let mut c = Strength::ship(SCHOONER, 0.3);
    c.defend -= 10;
    c.normalise();
    assert_eq!((c.fighters, c.crew), (0, 26));
    // a draw
    assert_eq!(settle(&mut Strength { attack: 5, ..Strength::base(0) }, &mut Strength::base(5)), Outcome::Draw);
}

#[test]
fn interval_scales_with_the_weaker_side() {
    let (b, t) = (Strength::ship(SCHOONER, 0.3), Strength::base(10));
    assert!((interval(&b, &t, 0.0) - 9.0 / 20.0).abs() < 1e-6);
    assert!((interval(&b, &t, 1.0) - 10.5 / 20.0).abs() < 1e-6);
    assert_eq!(interval(&b, &Strength::base(0), 0.5), 0.0);
}

#[test]
#[ignore = "needs imported assets"]
fn exported_data_has_crews_and_base_points() {
    assert_eq!(counts("Ship_Pirate_Schooner"), SCHOONER);
    assert_eq!(points("Ship_Pirate_Schooner").len(), 2);
    assert_eq!(points("Base_QueensPalace").len(), 4);
    assert_eq!(counts("Ship_Nope"), [0; 8]);
}

#[derive(Resource, Default)]
struct Got(Vec<(crate::names::Owner, String)>);
fn collect(mut msgs: MessageReader<Captured>, mut got: ResMut<Got>) {
    got.0.extend(msgs.read().map(|c| (c.by.clone(), c.victim.clone())));
}
/// Stand-in for `sail`: moves every ship by its velocity (no engine drag, collisions or turning).
fn drive(time: Res<Time>, mut ships: Query<(&Ship, &mut Transform, &Drift)>) {
    for (s, mut tf, d) in &mut ships {
        let v = tf.rotation * Vec3::NEG_Z * s.speed + d.0;
        tf.translation += v * time.delta_secs();
    }
}
/// A computer Barque with the player's ship on its beam inside harpoon reach, once fired at, grapples it on its own, winches in and boards
/// (Elite crew); with a boarding strength of 10 it grapples but never sends boarders; with an empty target slot it leaves the cutter alone.
#[test]
#[ignore = "needs imported assets"]
fn computer_captain_grapples_and_boards_its_target() {
    // (its target slot holds the cutter, its boarding strength, it grapples, it boards). An empty slot never grapples: the original has
    // no "the player's ship" fallback (#699).
    for (slot, attack, grapples, boards) in [(true, None, true, true), (true, Some(AI_MIN_ATTACK), true, false), (false, None, false, false)] {
        let mut app = app();
        app.add_message::<crate::combat::Fired>().add_systems(Update, ai_boarding.after(winch_pull).before(fights));
        let me = spawn(&mut app, "Ship_Navy_Cutter", Side::Player, Vec3::ZERO, Skill::Elite);
        app.world_mut().entity_mut(me).insert(PlayerShip);
        let foe = spawn(&mut app, "Ship_Pirate_Barque", Side::Enemy, Vec3::new(40.0, 0.0, 0.0), Skill::Elite);
        app.world_mut().entity_mut(foe).insert(crate::ship::FleetPilot::default()); // skirmish fleets give every ship a pilot
        if slot {
            app.world_mut().entity_mut(foe).insert(crate::ship::TargetSlot::order(Some(me), None));
        }
        if let Some(a) = attack {
            app.world_mut().get_mut::<Boardable>(foe).unwrap().strength.attack = a;
        }
        for _ in 0..50 {
            tick(&mut app, 0.1);
        }
        assert!(held(&mut app, foe).is_empty(), "an untouched computer ship leaves its target alone");
        app.world_mut().write_message(crate::combat::Fired { shooter: me, target: Some(foe), bullet: String::new(), torpedo: false, mine: false });
        let (mut grappled, mut boarded) = (false, false);
        for _ in 0..600 {
            tick(&mut app, 0.1);
            grappled |= held(&mut app, foe).iter().any(|g| g.0 == me);
            boarded |= app.world().get::<Boarding>(foe).is_some_and(|f| f.target() == me);
        }
        assert_eq!(grappled, grapples, "slot {slot}: the Barque harpoons the target in its slot, and only that");
        assert_eq!(boarded, boards, "attack {attack:?}: boarding needs an attacking strength above {AI_MIN_ATTACK}");
    }
}
/// The ship's grapples: (target, whether the harpoon bit).
fn held(app: &mut App, ship: Entity) -> Vec<(Entity, bool)> {
    app.world_mut().query::<&Grapple>().iter(app.world()).filter(|g| g.grappler == ship).map(|g| (g.target, g.holds())).collect()
}
/// Stands in for the combat shell path (`combat::shells`, tested there): a grappling harpoon is a shell carrying its line that strikes
/// its target's centre `HOOK_FLIGHT` seconds after it was fired, unless `MissAll` is set, when it is spent without a hit.
const HOOK_FLIGHT: f32 = 1.0;
#[derive(Component)]
struct TestHook(f32, Entity);
#[derive(Resource, Default)]
struct MissAll(bool);
fn fly_hooks(
    mut commands: Commands,
    time: Res<Time>,
    miss: Option<Res<MissAll>>,
    mut shots: MessageReader<crate::combat::Shoot>,
    mut flying: Query<(Entity, &crate::combat::Tether, &mut TestHook)>,
    ships: Query<&Transform, With<Ship>>,
    mut struck: MessageWriter<crate::combat::Tethered>,
) {
    for s in shots.read() {
        if let (Some(t), Some(target)) = (s.tether, s.target) {
            commands.spawn((crate::combat::Tether(t), TestHook(HOOK_FLIGHT, target), Transform::from_translation(s.from)));
        }
    }
    for (e, t, mut h) in &mut flying {
        h.0 -= time.delta_secs();
        if h.0 <= 0.0 {
            if let Some(tf) = ships.get(h.1).ok().filter(|_| !miss.as_ref().is_some_and(|m| m.0)) {
                struck.write(crate::combat::Tethered { tether: t.0, victim: h.1, at: tf.translation });
            }
            commands.entity(e).despawn();
        }
    }
}
fn drop_grapples(app: &mut App, ship: Entity) {
    let hooks: Vec<Entity> = app.world_mut().query::<(Entity, &Grapple)>().iter(app.world()).filter(|(_, g)| g.grappler == ship).map(|(e, _)| e).collect();
    for h in hooks {
        app.world_mut().despawn(h);
    }
}
#[test]
fn the_grapple_limit_counts_the_guns_of_every_bank_whose_first_working_gun_is_a_harpoon() {
    // (bank, working, harpoon)
    assert_eq!(bank_limit([(0, true, true), (0, true, true)].into_iter()), 2, "one bank of two harpoon guns");
    assert_eq!(bank_limit([(0, true, true)].into_iter()), 1, "a single harpoon");
    assert_eq!(bank_limit([(0, true, false), (0, true, true)].into_iter()), 0, "the first working gun is not a harpoon");
    assert_eq!(bank_limit([(0, false, false), (0, true, true), (1, true, true)].into_iter()), 3, "a dead first gun is skipped; banks add up");
    assert_eq!(bank_limit([(0, false, true), (0, true, false)].into_iter()), 0, "a dead harpoon does not count as first working");
    assert_eq!(bank_limit(std::iter::empty()), 0);
}
fn app() -> App {
    let mut app = App::new();
    app.add_message::<BoardMsg>()
        .add_message::<Captured>()
        .add_message::<Settled>()
        .add_message::<Sfx>()
        .add_message::<crate::combat::Shoot>()
        .add_message::<crate::combat::Tethered>()
        .insert_resource(Time::<()>::default())
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<BoardStatus>()
        .init_resource::<Got>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(player_and_enemy())
        .add_systems(Update, (handle_messages, set_flags, grapple_orders, fly_hooks, hook_flight, winch_upkeep, winch_pull, drive, fights, settled, status, collect).chain());
    app
}
/// The table of a two-player battle: "Player" on the human's side, "Enemy" on the other.
fn player_and_enemy() -> crate::alliance::Alliances {
    let mut table = crate::alliance::Alliances::default();
    table.add_player("Player", Side::Player);
    table.add_player("Enemy", Side::Enemy);
    table
}
fn tick(app: &mut App, secs: f32) {
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(secs));
    app.update();
}
fn spawn(app: &mut App, class: &str, side: Side, at: Vec3, skill: Skill) -> Entity {
    let ci = app.world().resource::<Library>().index(class);
    let c = &app.world().resource::<Library>().classes[ci];
    let health = Health::new(c);
    let ship = Ship { heading: 0.0, ..Ship::new(ci, side) };
    app.world_mut().spawn((Transform::from_translation(at), ship, health, Drift::default(), Boardable::ship(class, skill, true))).id()
}

#[test]
#[ignore = "needs imported assets"]
fn boarding_a_hostile_skirmish_base_changes_its_side() {
    let mut app = app();
    let mut table = crate::alliance::Alliances::default();
    table.add_player("Player", Side::Player);
    table.add_player("Enemy", Side::Enemy);
    app.insert_resource(table);
    let pts = points("Base_Procyon1");
    assert!(!pts.is_empty(), "the Procyon base exports boarding points");
    let base = app.world_mut().spawn((Transform::default(), MissionBase::new(225, Side::Enemy), Boardable::base("Base_Procyon1", 2, true))).id();
    let me = spawn(&mut app, "Ship_Navy_Cutter", Side::Player, pts[0], Skill::Elite);
    app.world_mut().entity_mut(me).insert((PlayerShip, crate::ship::FleetMember(0)));
    tick(&mut app, 0.1);
    app.world_mut().write_message(BoardMsg::Board { boarder: me, target: base });
    for _ in 0..600 {
        tick(&mut app, 0.1);
    }
    let b = app.world().get::<MissionBase>(base).unwrap();
    assert_eq!((b.side, b.start), (Side::Player, Side::Enemy), "captured: the base fights for the captor now, and remembers its first owner");
    assert!(app.world().get::<crate::ship::FleetMember>(base).is_none(), "a base does not join the captor's fleet roster");
}

/// A base takes part in boarding only with a combat strength (docs/re/boarding.md §1): one whose Setup Island gives none is not
/// boarded, though its Boardable flag is on.
#[test]
#[ignore = "needs imported assets"]
fn a_base_without_a_combat_strength_cannot_be_boarded() {
    let mut app = app();
    let mut table = crate::alliance::Alliances::default();
    table.add_player("Player", Side::Player);
    table.add_player("Enemy", Side::Enemy);
    app.insert_resource(table);
    let pts = points("Base_Procyon1");
    let base = app.world_mut().spawn((Transform::default(), MissionBase::new(225, Side::Enemy), Boardable::base("Base_Procyon1", 0, true))).id();
    let me = spawn(&mut app, "Ship_Navy_Cutter", Side::Player, pts[0], Skill::Elite);
    app.world_mut().entity_mut(me).insert((PlayerShip, crate::ship::FleetMember(0)));
    tick(&mut app, 0.1);
    app.world_mut().write_message(BoardMsg::Board { boarder: me, target: base });
    for _ in 0..100 {
        tick(&mut app, 0.1);
    }
    assert_eq!(app.world().get::<MissionBase>(base).unwrap().side, Side::Enemy);
    assert!(app.world().get::<Boarding>(me).is_none(), "no fight started");
}

#[test]
fn generic_crews_speed_ships_up_by_level() {
    let f: Vec<f32> = [Skill::Green, Skill::Average, Skill::Elite].map(Skill::handling).to_vec();
    assert!(f[0] > 1.0 && f[0] < f[1] && f[1] < f[2] && f[2] < 1.35, "{f:?}");
    // the skirmish computer's measured run-in factor (1.267) lies between Average and Elite
    assert!(f[1] < 1.267 && 1.267 < f[2]);
    assert_eq!(Skill::Players.handling(), 1.0);
    // a Green Barque (sight 500) scans 575, as in the retail save
    assert!((500.0 * Skill::Green.scan() - 575.0).abs() < 1e-3);
}

#[test]
#[ignore = "needs imported assets"]
fn grapple_then_board_captures_the_ship_and_tells_the_rules() {
    let mut app = app();
    let me = spawn(&mut app, "Ship_Navy_Cutter", Side::Player, Vec3::ZERO, Skill::Elite);
    app.world_mut().entity_mut(me).insert(PlayerShip);
    let foe = spawn(&mut app, "Ship_Pirate_Schooner", Side::Enemy, Vec3::new(0.0, 0.0, 40.0), Skill::Green); // astern, where the cutter's harpoon faces, inside its reach
    app.world_mut().entity_mut(me).insert(crate::ship::FleetMember(0));
    app.world_mut().entity_mut(foe).insert(crate::ship::FleetMember(0));
    app.world_mut().get_mut::<Boardable>(foe).unwrap().strength.defend = 3; // a thin crew, so the seeded fight is short
    let (towee, other) = (app.world_mut().spawn_empty().id(), app.world_mut().spawn_empty().id());
    let mut tows = crate::docking::Tows::default();
    tows.set(me, towee, true);
    tows.set(other, towee, true);
    app.insert_resource(crate::rules::BattleScript::load_id("mission01")).insert_resource(tows);
    tick(&mut app, 0.1);
    assert_eq!(app.world().resource::<BoardStatus>().board(foe), (false, false), "no grapple yet: Board greyed");
    assert_eq!(app.world().resource::<BoardStatus>().grapple(foe), (false, true), "the cutter has a harpoon");
    app.world_mut().write_message(BoardMsg::Grapple { grappler: me, target: foe });
    tick(&mut app, 0.1);
    assert!(held(&mut app, me).iter().any(|g| !g.1), "harpoon in the air");
    let surface = |app: &App| {
        let lib = app.world().resource::<Library>();
        let r = |e: Entity| lib.classes[app.world().get::<Ship>(e).unwrap().class].radius;
        app.world().get::<Transform>(me).unwrap().translation.distance(app.world().get::<Transform>(foe).unwrap().translation) - r(me) - r(foe)
    };
    while held(&mut app, me).iter().any(|g| !g.1) {
        tick(&mut app, 0.1);
    }
    let bit = surface(&app);
    for _ in 0..20 {
        tick(&mut app, 0.1);
    }
    assert!((surface(&app) - bit).abs() < 0.5, "a grapple alone does not reel the ships together");
    assert!(app.world().resource::<BoardStatus>().board(foe).1, "grappled: Board enabled");
    app.world_mut().write_message(BoardMsg::Board { boarder: me, target: foe });
    tick(&mut app, 0.1);
    assert!(app.world().get::<Boarding>(me).is_some_and(|f| f.target() == foe && !f.live()), "fight registered, crews not yet across");
    assert_eq!(app.world().resource::<BoardStatus>().board(foe), (true, true), "Board shows Stop");
    for _ in 0..600 {
        tick(&mut app, 0.1);
        if app.world().get::<Boarding>(me).is_some_and(|f| f.live()) {
            break;
        }
    }
    assert!(surface(&app) < SHIP_RANGE, "the registered boarding reeled the hulls together (surface {})", surface(&app));
    for _ in 0..200 {
        tick(&mut app, 0.1);
    }
    assert!(app.world().get::<Boarding>(me).is_none(), "fight over");
    assert_eq!(app.world().get::<Ship>(foe).unwrap().side, Side::Player, "captured");
    app.insert_resource(crate::ship::Fleets { local: Side::Player, selected: Some(me), ..default() })
        .insert_resource(crate::Orbit { yaw: 0.0, pitch: 0.0, dist: 60.0, focus: None })
        .init_resource::<crate::combat::ArmedBank>();
    crate::ship::reconcile_fleets(app.world_mut());
    assert_eq!(app.world().resource::<crate::ship::Fleets>().roster(), &[me, foe], "capture joins the captor's own roster");
    assert!(held(&mut app, me).is_empty(), "grapple released");
    assert_eq!(app.world().resource::<crate::docking::Tows>().0, [(other, towee)], "the captor's tow links are dropped, others kept");
    assert_eq!(app.world().resource::<Got>().0, vec![("Player".into(), "Enemy".to_string())]);
    assert!(app.world().get::<Boardable>(foe).unwrap().strength.defend > 3, "crewed afresh");
}

#[test]
#[ignore = "needs imported assets"]
fn boarding_needs_a_grapple_and_ends_when_the_ships_drift_apart() {
    let mut app = app();
    let me = spawn(&mut app, "Ship_Navy_Cutter", Side::Player, Vec3::ZERO, Skill::Average);
    app.world_mut().entity_mut(me).insert(PlayerShip);
    let foe = spawn(&mut app, "Ship_Pirate_Schooner", Side::Enemy, Vec3::new(0.0, 0.0, -14.0), Skill::Average);
    tick(&mut app, 0.1);
    assert!(!app.world().resource::<BoardStatus>().board(foe).1, "close, but not grappled");
    app.world_mut().spawn(Grapple::bitten(me, foe, Vec3::ZERO));
    tick(&mut app, 0.1);
    assert!(app.world().resource::<BoardStatus>().board(foe).1);
    app.world_mut().write_message(BoardMsg::Board { boarder: me, target: foe });
    tick(&mut app, 0.1);
    assert!(app.world().get::<Boarding>(me).is_some());
    let order = |app: &App| app.world().get::<crate::helm::Order>(me).unwrap().clone();
    assert_eq!(order(&app), crate::helm::Order::Board(foe), "an ordered fight is the ship's board order (#288)");
    app.world_mut().get_mut::<Ship>(foe).unwrap().speed = 8.0; // sails away faster than the relative-speed limit
    drop_grapples(&mut app, me);
    tick(&mut app, 0.1);
    assert!(app.world().get::<Boarding>(me).is_none(), "no grapple, no fight");
    assert_eq!(order(&app), crate::helm::Order::None, "the fight's end ends the order");
    // The computer's own grapple-and-board starts a fight with no order (docs/re/boarding.md §5).
    app.world_mut().get_mut::<Ship>(foe).unwrap().speed = 0.0;
    app.world_mut().spawn(Grapple::bitten(me, foe, Vec3::ZERO));
    tick(&mut app, 0.1);
    app.world_mut().write_message(BoardMsg::Engage { boarder: me, target: foe });
    tick(&mut app, 0.1);
    assert!(app.world().get::<Boarding>(me).is_some() && order(&app) == crate::helm::Order::None, "fight, no order");
    app.world_mut().write_message(BoardMsg::Unboard { boarder: me });
    drop_grapples(&mut app, me);
    tick(&mut app, 0.1);
    app.world_mut().get_mut::<Boardable>(foe).unwrap().on = false;
    app.world_mut().spawn(Grapple::bitten(me, foe, Vec3::ZERO));
    tick(&mut app, 0.1);
    assert!(!app.world().resource::<BoardStatus>().board(foe).1, "a ship that is not Boardable cannot be boarded");
}

#[test]
#[ignore = "needs imported assets"]
fn a_grapple_is_a_rope_that_pulls_both_hulls_back_and_snaps_only_past_a_jump_or_a_crossed_side() {
    let mut app = app();
    let me = spawn(&mut app, "Ship_Navy_Cutter", Side::Player, Vec3::ZERO, Skill::Average);
    app.world_mut().entity_mut(me).insert(PlayerShip);
    let foe = spawn(&mut app, "Ship_Pirate_Schooner", Side::Enemy, Vec3::new(0.0, 0.0, -40.0), Skill::Average);
    app.world_mut().spawn(Grapple::bitten(foe, me, Vec3::ZERO));
    tick(&mut app, 0.1);
    let apart = |app: &App| app.world().get::<Transform>(me).unwrap().translation.distance(app.world().get::<Transform>(foe).unwrap().translation);
    let (m_me, m_foe) = {
        let lib = app.world().resource::<Library>();
        (lib.classes[app.world().get::<Ship>(me).unwrap().class].phys.mass, lib.classes[app.world().get::<Ship>(foe).unwrap().class].phys.mass)
    };
    app.world_mut().get_mut::<Ship>(me).unwrap().speed = -4.0; // we sail away from the schooner
    let start = (app.world().get::<Transform>(me).unwrap().translation, app.world().get::<Transform>(foe).unwrap().translation);
    for _ in 0..20 {
        tick(&mut app, 0.1);
    }
    assert!(!held(&mut app, foe).is_empty(), "sailing away at 4 units/s does not snap the rope");
    assert!((apart(&app) - 40.0).abs() < 2.0, "the rope holds the centres at the length it bit at, not {}", apart(&app));
    let moved = (app.world().get::<Transform>(me).unwrap().translation.distance(start.0), app.world().get::<Transform>(foe).unwrap().translation.distance(start.1));
    assert!((moved.0 < moved.1) == (m_me > m_foe), "the heavier hull gives way less ({moved:?}, masses {m_me} and {m_foe})");
    // A jump of more than 2 units past the rope's length in one tick snaps it.
    app.world_mut().get_mut::<Ship>(me).unwrap().speed = 0.0;
    app.world_mut().get_mut::<Transform>(me).unwrap().translation += Vec3::Z * 30.0;
    tick(&mut app, 0.1);
    assert!(held(&mut app, foe).is_empty(), "carried 2 units further than the rope in one tick: the line snapped");
    // Grappled on our bow, the schooner circles round to our stern: the line snaps.
    app.world_mut().get_mut::<Ship>(me).unwrap().speed = 0.0;
    app.world_mut().get_mut::<Transform>(me).unwrap().translation = Vec3::ZERO;
    app.world_mut().get_mut::<Transform>(foe).unwrap().translation = Vec3::new(0.0, 0.0, -30.0);
    app.world_mut().spawn(Grapple::bitten(foe, me, Vec3::ZERO));
    tick(&mut app, 0.1);
    assert!(!held(&mut app, foe).is_empty());
    app.world_mut().get_mut::<Transform>(foe).unwrap().translation = Vec3::new(5.0, 0.0, 25.0);
    tick(&mut app, 0.1);
    assert!(held(&mut app, foe).is_empty(), "crossed to the other side of our hull: the line snapped");
}

/// Both players becoming allied lets the line go, whichever end holds it.
#[test]
#[ignore = "needs imported assets"]
fn becoming_allied_releases_the_grapple() {
    let mut app = app();
    let me = spawn(&mut app, "Ship_Navy_Cutter", Side::Player, Vec3::ZERO, Skill::Average);
    let foe = spawn(&mut app, "Ship_Pirate_Schooner", Side::Enemy, Vec3::new(0.0, 0.0, -40.0), Skill::Average);
    app.world_mut().spawn(Grapple::bitten(foe, me, Vec3::ZERO));
    tick(&mut app, 0.1);
    assert!(!held(&mut app, foe).is_empty(), "hostile ships stay grappled");
    app.world_mut().get_mut::<Ship>(foe).unwrap().side = Side::Player;
    tick(&mut app, 0.1);
    assert!(held(&mut app, foe).is_empty(), "allied now: the line is let go");
    // The other direction: the hook is on our ship.
    app.world_mut().get_mut::<Ship>(foe).unwrap().side = Side::Enemy;
    app.world_mut().spawn(Grapple::bitten(me, foe, Vec3::ZERO));
    tick(&mut app, 0.1);
    assert!(!held(&mut app, me).is_empty());
    app.world_mut().get_mut::<Ship>(foe).unwrap().side = Side::Player;
    tick(&mut app, 0.1);
    assert!(held(&mut app, me).is_empty(), "allied: released from the other end too");
}

/// The computer's harpoon test against the retail runs (docs/re/boarding.md §5): a Barque's beam harpoons reach a ship on its
/// beam inside 45 units but not at the 55.7-unit circle it held round an idle Cutter; a Carrack's bow-facing harpoons never
/// bear on a ship it circles on its beam.
#[test]
#[ignore = "needs imported assets"]
fn ai_harpoons_bear_by_arc_and_long_range() {
    let lib = crate::testutil::lib();
    let bears = |class: &str, at: Vec3| {
        let ci = lib.index(class);
        let ship = Ship { heading: 0.0, ..Ship::new(ci, Side::Enemy) };
        harpoon_bears(&lib, &ship, &Health::new(&lib.classes[ci]), None, &Transform::IDENTITY, at)
    };
    assert!(bears("Ship_Pirate_Barque", Vec3::X * 40.0) && bears("Ship_Pirate_Barque", Vec3::NEG_X * 40.0));
    assert!(!bears("Ship_Pirate_Barque", Vec3::X * 55.7) && !bears("Ship_Pirate_Barque", Vec3::NEG_Z * 40.0));
    assert!(!bears("Ship_Pirate_Carrack", Vec3::X * 30.0) && bears("Ship_Pirate_Carrack", Vec3::NEG_Z * 30.0));
    assert!((per_tick(AI_BOARD_CHANCE, crate::TICK_SECS) - 0.2).abs() < 1e-5 && (per_tick(AI_BOARD_CHANCE, 2.0 * crate::TICK_SECS) - 0.36).abs() < 1e-5);
}

#[test]
#[ignore = "needs imported assets"]
fn base_boarding_needs_a_boarding_point_in_reach_and_a_slow_boarder() {
    let lib = crate::testutil::lib();
    let ci = lib.index("Ship_Navy_Cutter");
    let ship = Ship { heading: 0.0, ..Ship::new(ci, Side::Enemy) };
    let base_tf = Transform::from_xyz(100.0, 0.0, 0.0);
    let point = Vec3::new(-10.0, 0.0, 0.0); // world (90, 0, 0)
    let at = |x: f32| Transform::from_xyz(x, 0.0, 0.0);
    let range = |x: f32, speed: f32| {
        let mut s = ship.clone();
        s.speed = speed;
        in_range(&lib, &(&at(x), Some(&s), None), &(&base_tf, None, None), &[point])
    };
    let r = lib.classes[ci].radius;
    assert!(range(90.0 - r - 14.0, 0.0), "within 15 of the point");
    assert!(!range(90.0 - r - 16.0, 0.0), "too far");
    assert!(!range(90.0 - r - 14.0, 2.5), "too fast (limit 2)");
}

#[test]
fn island_gunners_aim_by_the_generic_crews_gunnery() {
    // Crew_General_* gunnery 3 / 6 / 8: 1 - 0.8 x gunnery relative to Average.
    assert!((Skill::Green.gunnery_vs_average() - 0.76 / 0.52).abs() < 1e-5);
    assert_eq!(Skill::Average.gunnery_vs_average(), 1.0);
    assert!((Skill::Elite.gunnery_vs_average() - 0.36 / 0.52).abs() < 1e-5);
}

#[test]
fn the_reel_takes_a_tenth_of_a_unit_per_0_033_s_tick() {
    assert!((reeled(50.0, crate::TICK_SECS) - 49.9).abs() < 1e-5);
    assert!((reeled(50.0, 2.0 * crate::TICK_SECS) - 49.8).abs() < 1e-5);
    assert_eq!(reeled(12.05, 1.0), REEL_MIN);
}

// ---- `OP Board Ship` (boarding/order.rs): the order a mission rule gives, with synthetic ships (no imported assets).

/// A harpoon gun as retail's: 45 units/s, arcing, firing `Bullet_Harpoon` and switching to `Bullet_GrapplingHarpoon`.
fn harpoon_gun() -> std::collections::HashMap<String, crate::data::GunDef> {
    let g = crate::data::gun_def(&serde_json::json!({
        "BulletsPerBurst": 1, "BulletAffectedByGravity": true, "BulletTypeName_Primary": "Bullet_Harpoon",
        "BulletTypeName_Secondary": "Bullet_GrapplingHarpoon",
        "EffectiveRange_Range": 30.0, "LongRange_Range": 45.0, "MaximumRange_Range": 100.0,
        "EffectiveRange_AccuracyDeviation": 0.0, "LongRange_AccuracyDeviation": 0.0, "MaximumRange_AccuracyDeviation": 0.0,
        "MuzzleSpeed": 45.0, "TimeBetweenBursts": 5.0, "DuringBurstReloadTime": 0.1, "HorizontalRotationSpeed": 1.0,
        "VerticalRotationSpeed": 1.0, "VerticalMinAngle": 0.0, "VerticalMaxAngle": 1.0,
        "visual": { "muzzles": [], "pivot": [0.0, 0.0, 0.0] },
    }));
    [("Gun_Harpoon".to_string(), crate::data::GunDef { family: crate::data::GunFamily::Harpoon, ..g })].into()
}

/// Two ships 40 units apart, `a` (side Player) with or without a harpoon, `b` (side `foe`) a boardable hull.
fn order_world(harpoon: bool, foe: Side) -> (App, Entity, Entity) {
    let mut class = crate::fixed_tests::synthetic_class();
    if harpoon {
        class.mounts = vec![crate::data::Mount { pos: Vec3::ZERO, rot: Quat::IDENTITY, arc: std::f32::consts::TAU, gun: "Gun_Harpoon".into(), bank: 0, parent: None }];
    }
    let mut app = App::new();
    app.add_message::<BoardMsg>()
        .add_message::<Captured>()
        .add_message::<Settled>()
        .add_message::<Sfx>()
        .add_message::<crate::combat::Shoot>()
        .add_message::<crate::combat::Tethered>()
        .insert_resource(Time::<()>::default())
        .insert_resource(Library { classes: vec![class], guns: harpoon_gun(), bullets: default(), names: default(), clips: default() })
        .insert_resource(SimRng::new(7))
        .add_systems(Update, (handle_messages, set_flags, grapple_orders, board_orders, fly_hooks, hook_flight).chain());
    let hull = |app: &mut App, at: Vec3, side: Side| {
        let health = Health::new(&app.world().resource::<Library>().classes[0]);
        let boardable = Boardable { on: true, strength: Strength::ship(SCHOONER, Skill::Average.member()), skill: Skill::Average, counts: SCHOONER, points: vec![] };
        app.world_mut().spawn((Transform::from_translation(at), Ship::new(0, side), health, Drift::default(), boardable)).id()
    };
    let a = hull(&mut app, Vec3::ZERO, Side::Player);
    let b = hull(&mut app, Vec3::new(0.0, 0.0, -40.0), foe);
    (app, a, b)
}

#[test]
fn a_board_order_grapples_and_boards_when_the_hook_holds() {
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.world_mut().write_message(BoardMsg::Order { boarder: a, target: b });
    tick(&mut app, 0.1);
    assert!(app.world().get::<order::BoardOrder>(a).is_some(), "waiting for the hook");
    assert!(held(&mut app, a).iter().any(|g| g.0 == b && !g.1), "the harpoon is in the air: the Grapple order a player gives");
    assert!(app.world().get::<Boarding>(a).is_none(), "no boarding before the hook bites");
    for _ in 0..30 {
        tick(&mut app, 0.1);
        if app.world().get::<Boarding>(a).is_some() {
            break;
        }
    }
    assert!(app.world().get::<Boarding>(a).is_some_and(|f| f.target() == b), "the boarding the Board order of the menu makes");
    assert!(app.world().get::<order::BoardOrder>(a).is_none(), "the order is spent");
}

#[test]
fn a_ship_without_a_harpoon_or_a_friendly_target_cannot_be_ordered_to_board() {
    let (mut app, a, b) = order_world(false, Side::Enemy);
    app.world_mut().write_message(BoardMsg::Order { boarder: a, target: b });
    tick(&mut app, 0.1);
    assert!(app.world().get::<order::BoardOrder>(a).is_none() && app.world().get::<GrappleOrder>(a).is_none() && held(&mut app, a).is_empty(), "no harpoon: nothing happens");
    let (mut app, a, b) = order_world(true, Side::Player);
    app.world_mut().write_message(BoardMsg::Order { boarder: a, target: b });
    tick(&mut app, 0.1);
    assert!(app.world().get::<order::BoardOrder>(a).is_none() && held(&mut app, a).is_empty(), "an ally is not boarded");
}

#[test]
fn a_board_order_ends_when_the_grapple_is_lost_and_waits_while_the_target_is_not_boardable() {
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.world_mut().get_mut::<Boardable>(b).unwrap().on = false;
    app.world_mut().write_message(BoardMsg::Order { boarder: a, target: b });
    for _ in 0..30 {
        tick(&mut app, 0.1);
    }
    assert!(app.world().get::<order::BoardOrder>(a).is_some() && app.world().get::<Boarding>(a).is_none(), "grappled, but the target may not be boarded: it waits");
    app.world_mut().get_mut::<Boardable>(b).unwrap().on = true;
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    assert!(app.world().get::<Boarding>(a).is_some(), "once Boardable is set the boarding starts");
    // A lost grapple drops the order.
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.world_mut().get_mut::<Boardable>(b).unwrap().on = false;
    app.world_mut().write_message(BoardMsg::Order { boarder: a, target: b });
    tick(&mut app, 0.1);
    drop_grapples(&mut app, a);
    tick(&mut app, 0.1);
    assert!(app.world().get::<order::BoardOrder>(a).is_none(), "the hook is gone: the order lapses");
}

#[test]
fn a_board_order_ends_when_the_target_is_no_longer_an_enemy_and_an_abandoned_ship_takes_none() {
    // The hook holds on a target that may not be boarded yet; someone else captures it meanwhile (it now fights for the boarder's side).
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.world_mut().get_mut::<Boardable>(b).unwrap().on = false;
    app.world_mut().write_message(BoardMsg::Order { boarder: a, target: b });
    for _ in 0..30 {
        tick(&mut app, 0.1);
    }
    assert!(app.world().get::<order::BoardOrder>(a).is_some() && held(&mut app, a).iter().any(|g| g.0 == b && g.1), "hooked and waiting");
    app.world_mut().get_mut::<Ship>(b).unwrap().side = Side::Player;
    tick(&mut app, 0.1);
    assert!(app.world().get::<order::BoardOrder>(a).is_none(), "not an enemy any more: the order does not wait forever");
    // A ship whose crew left cannot be told to board, and loses an order it had.
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.world_mut().entity_mut(a).insert(crate::lifeboats::Abandoned);
    app.world_mut().write_message(BoardMsg::Order { boarder: a, target: b });
    tick(&mut app, 0.1);
    assert!(app.world().get::<order::BoardOrder>(a).is_none() && app.world().get::<GrappleOrder>(a).is_none() && held(&mut app, a).is_empty());
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.world_mut().get_mut::<Transform>(b).unwrap().translation = Vec3::new(0.0, 0.0, -5000.0); // out of harpoon range: the order steers
    app.world_mut().write_message(BoardMsg::Order { boarder: a, target: b });
    tick(&mut app, 0.1);
    assert!(app.world().get::<GrappleOrder>(a).is_some());
    app.world_mut().entity_mut(a).insert(crate::lifeboats::Abandoned);
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    assert!(app.world().get::<order::BoardOrder>(a).is_none() && app.world().get::<GrappleOrder>(a).is_none(), "abandoned on the way: both orders end");
}

/// Two fights at once draw their casualty coins from the one `SimRng` in the boarders' spawn order, whatever order the entities were
/// created (and the query lists them) in: the same battle gives the same losses on every run (#369).
#[test]
fn two_fights_at_once_draw_in_spawn_order_not_query_order() {
    let run = |first_pair_first: bool| {
        let class = crate::fixed_tests::synthetic_class();
        let mut app = App::new();
        app.add_message::<Settled>()
            .add_message::<Sfx>()
            .insert_resource(Time::<()>::default())
            .insert_resource(Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() })
            .insert_resource(SimRng::new(11))
            .add_systems(Update, fights);
        // A fight: boarder `n` (spawn number n) on its grappled target, both hulls at one spot, the crews already fighting.
        let pair = |app: &mut App, n: u32, at: Vec3| {
            let hull = |app: &mut App, side: Side, index: u32| {
                let health = Health::new(&app.world().resource::<Library>().classes[0]);
                let boardable = Boardable { on: true, strength: Strength::ship(SCHOONER, Skill::Average.member()), skill: Skill::Average, counts: SCHOONER, points: vec![] };
                app.world_mut().spawn((Transform::from_translation(at), Ship::new(0, side), health, Drift::default(), boardable, crate::scenario::SpawnIndex(index))).id()
            };
            let (b, t) = (hull(app, Side::Player, n), hull(app, Side::Enemy, 10 + n));
            app.world_mut().spawn(Grapple::bitten(b, t, Vec3::ZERO));
            app.world_mut().entity_mut(b).insert(Boarding { target: t, ordered: false, interval: 0.0, since: 0.0, live: true, fx: vec![] });
            (b, t)
        };
        let (a, c) = if first_pair_first {
            let a = pair(&mut app, 0, Vec3::ZERO);
            (a, pair(&mut app, 1, Vec3::X * 500.0))
        } else {
            let c = pair(&mut app, 1, Vec3::X * 500.0);
            (pair(&mut app, 0, Vec3::ZERO), c)
        };
        for _ in 0..12 {
            tick(&mut app, 0.033);
        }
        let left = |e: Entity| app.world().get::<Boardable>(e).map(|b| (b.strength.attack, b.strength.defend));
        [left(a.0), left(a.1), left(c.0), left(c.1)]
    };
    let (one, other) = (run(true), run(false));
    assert_eq!(one, other);
    assert!(one[0] != one[2] || one[1] != one[3], "the two fights drew different coins, so their order shows: {one:?}");
}

/// A won fight hands the target to the captor in one place, its side: a base's owner (its guns and flag follow it) and a ship's (its
/// fleet, flag and banner colour follow it). The rules hear the two owners by the names the table gives their sides. Asset-free.
#[test]
fn a_capture_changes_the_one_owner_of_a_base_and_a_ship() {
    let mut app = App::new();
    app.add_message::<Settled>().add_message::<Captured>().add_message::<Sfx>().insert_resource(SimRng::new(7)).init_resource::<Got>();
    let mut table = crate::alliance::Alliances::default();
    table.add_player("player0", Side::Player);
    table.add_player("player1", Side(1));
    app.insert_resource(table).add_systems(Update, (fight::settled, collect).chain());
    let boarder = app.world_mut().spawn((Ship::new(0, Side::Player), Boardable::base("x", 2, true), crate::ship::FleetMember(0))).id();
    let base = app.world_mut().spawn((MissionBase::new(4, Side(1)), Boardable::base("x", 2, true))).id();
    let ship = app.world_mut().spawn((Ship::new(0, Side(1)), Boardable::base("x", 2, true), crate::ship::FleetMember(3))).id();
    app.world_mut().write_message(Settled { boarder, target: base, outcome: Outcome::Won });
    app.world_mut().write_message(Settled { boarder, target: ship, outcome: Outcome::Won });
    app.update();
    let b = app.world().get::<MissionBase>(base).unwrap();
    assert_eq!((b.side, b.start), (Side::Player, Side(1)), "the base fights for the captor; it started as player1's");
    assert_eq!(app.world().get::<Ship>(ship).unwrap().side, Side::Player, "the ship fights for the captor");
    assert!(app.world().get::<crate::ship::FleetMember>(ship).unwrap().0 > 3, "and sails behind the captor's own ships");
    let got = &app.world().resource::<Got>().0;
    assert_eq!(got, &vec![(crate::names::Owner::from("player0"), "player1".to_string()); 2], "the rules hear both owners by name");
}

/// The original never ends a fight over the grapple: once the crews have met it goes on, line or no line, until the range test fails
/// or the players become allied (#836). A fight still waiting for the hulls to close gives up when the line goes (PROVISIONAL). Asset-free.
#[test]
fn a_fight_whose_crews_met_outlives_the_grapple() {
    let class = crate::fixed_tests::synthetic_class();
    let mut app = App::new();
    app.add_message::<Settled>()
        .add_message::<Sfx>()
        .insert_resource(Time::<()>::default())
        .insert_resource(Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() })
        .insert_resource(SimRng::new(3))
        .add_systems(Update, fights);
    let pair = |app: &mut App, live: bool| {
        let hull = |app: &mut App, side: Side, at: Vec3| {
            let health = Health::new(&app.world().resource::<Library>().classes[0]);
            let boardable = Boardable { on: true, strength: Strength::ship(SCHOONER, Skill::Elite.member()), skill: Skill::Elite, counts: SCHOONER, points: vec![] };
            app.world_mut().spawn((Transform::from_translation(at), Ship::new(0, side), health, Drift::default(), boardable)).id()
        };
        let (b, t) = (hull(app, Side::Player, Vec3::ZERO), hull(app, Side::Enemy, Vec3::new(0.0, 0.0, -5.0)));
        app.world_mut().entity_mut(b).insert(Boarding { target: t, ordered: false, interval: 100.0, since: 0.0, live, fx: vec![] });
        b
    };
    let met = pair(&mut app, true);
    let waiting = pair(&mut app, false);
    tick(&mut app, 0.033);
    assert!(app.world().get::<Boarding>(met).is_some(), "no grapple, but the crews met and the hulls are in range: the fight goes on");
    assert!(app.world().get::<Boarding>(waiting).is_none(), "no grapple to close the hulls: the waiting fight is given up");
    let t = app.world().get::<Boarding>(met).unwrap().target();
    app.world_mut().get_mut::<Transform>(t).unwrap().translation.z = -40.0;
    tick(&mut app, 0.033);
    assert!(app.world().get::<Boarding>(met).is_none(), "out of range: the range test ends it");
}

/// The side recorded at the bite is + only strictly on the + side, and the line breaks only when the partner is strictly across: a
/// partner exactly on the dividing plane keeps it (#836). Asset-free.
#[test]
fn the_side_test_is_strict() {
    let tf = Transform::default();
    assert_eq!(side_of(&tf, Vec3::new(0.0, 0.0, -10.0)), Vec3::NEG_Z, "dead ahead: the bow-stern axis, - side");
    assert_eq!(side_of(&tf, Vec3::new(10.0, 0.0, 3.0)), Vec3::X, "abeam: the beam axis");
    assert_eq!(side_of(&tf, Vec3::new(0.0, 0.0, 0.0)), Vec3::NEG_Z, "on the plane: the - side");
    assert!(!crossed(&tf, Vec3::new(10.0, 0.0, 0.0), Vec3::NEG_Z), "on the dividing plane: holds");
    assert!(crossed(&tf, Vec3::new(10.0, 0.0, 0.1), Vec3::NEG_Z), "just across: breaks");
}

/// The Grapple order fires the harpoon's second bullet, the grappling harpoon, as a shell from the mount carrying the line (#885).
/// The line is drawn from the gun to the shell while it flies, and the grapple is made only when the shell strikes: there, at the hit
/// point, fixed in the struck ship's frame. A harpoon spent without a hit takes its line with it. Asset-free.
#[test]
fn the_grappling_harpoon_flies_and_bites_where_it_strikes() {
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.init_resource::<Ropes>().add_systems(Update, ropes.after(hook_flight));
    app.world_mut().write_message(BoardMsg::Grapple { grappler: a, target: b });
    tick(&mut app, 0.1);
    let fired: Vec<_> =
        app.world().resource::<Messages<crate::combat::Shoot>>().iter_current_update_messages().map(|s| (s.bullet.clone(), s.tether.is_some(), s.vel.length())).collect();
    assert_eq!(fired, [("Bullet_GrapplingHarpoon".to_string(), true, 45.0)], "the second bullet, at the gun's muzzle speed, carrying the line");
    tick(&mut app, 0.1);
    assert!(held(&mut app, a).iter().any(|g| g.0 == b && !g.1), "in flight: no link yet");
    assert_eq!(app.world().resource::<Ropes>().0.len(), 1, "the line is drawn to the harpoon in flight");
    // It strikes a point on the target's hull: the far end is fixed there in the target's frame.
    let line = app.world_mut().query::<(Entity, &Grapple)>().iter(app.world()).find(|(_, g)| g.grappler == a).unwrap().0;
    let flying: Vec<Entity> = app.world_mut().query_filtered::<Entity, With<TestHook>>().iter(app.world()).collect();
    for e in flying {
        app.world_mut().despawn(e);
    }
    let local = Vec3::new(1.0, 0.5, 2.0);
    app.world_mut().write_message(crate::combat::Tethered { tether: line, victim: b, at: Vec3::new(0.0, 0.0, -40.0) + local });
    tick(&mut app, 0.1);
    assert!(held(&mut app, a).iter().any(|g| g.0 == b && g.1), "it struck: the link is made");
    app.world_mut().get_mut::<Transform>(b).unwrap().rotate_y(1.0);
    tick(&mut app, 0.1);
    let rope = app.world().resource::<Ropes>().0[0];
    let tf = *app.world().get::<Transform>(b).unwrap();
    assert!(rope.1.distance(tf.transform_point(local)) < 1e-3, "the line ends at the hit point, turning with the hull");
    // A harpoon that is spent without a hit lets its line go.
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.insert_resource(MissAll(true));
    app.world_mut().write_message(BoardMsg::Grapple { grappler: a, target: b });
    for _ in 0..(HOOK_FLIGHT / 0.1) as usize + 3 {
        tick(&mut app, 0.1);
    }
    assert!(held(&mut app, a).is_empty(), "missed: no grapple, the line went with the harpoon");
}

/// A grappling harpoon that strikes another hostile ship holds that one; one that strikes a friend lets its line go. Asset-free.
#[test]
fn the_grappling_harpoon_holds_the_ship_it_strikes() {
    for (side, holds) in [(Side::Enemy, true), (Side::Player, false)] {
        let (mut app, a, b) = order_world(true, Side::Enemy);
        let health = Health::new(&app.world().resource::<Library>().classes[0]);
        let victim = app.world_mut().spawn((Transform::from_xyz(30.0, 0.0, -30.0), Ship::new(0, side), health, Drift::default())).id();
        app.world_mut().write_message(BoardMsg::Grapple { grappler: a, target: b });
        tick(&mut app, 0.1);
        let line = app.world_mut().query::<(Entity, &Grapple)>().iter(app.world()).find(|(_, g)| g.grappler == a).unwrap().0;
        let at = app.world().get::<Transform>(victim).unwrap().translation;
        app.world_mut().write_message(crate::combat::Tethered { tether: line, victim, at });
        tick(&mut app, 0.1);
        let expected: &[(Entity, bool)] = if holds { &[(victim, true)] } else { &[] };
        assert_eq!(held(&mut app, a), expected, "{side:?}: a hostile ship it struck is held; a friend's hit lets the line go");
    }
}

/// The Grapple order's reach is hull surface to hull surface: big hulls whose centres can never come within the harpoon's
/// LongRange (45) still fire once their surfaces are inside it. Asset-free.
#[test]
fn the_grapple_order_reaches_from_the_hull_surface() {
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.world_mut().resource_mut::<Library>().classes[0].radius = 20.0; // centres 40 + 20 apart is a surface of 20
    app.world_mut().get_mut::<Transform>(b).unwrap().translation.z = -60.0;
    app.world_mut().write_message(BoardMsg::Grapple { grappler: a, target: b });
    tick(&mut app, 0.1);
    assert!(held(&mut app, a).iter().any(|g| g.0 == b), "centres 60 apart, surfaces 20: within reach, fired");
}

/// With no harpoon whose arc covers the target, the order does not fire through its own hull: it turns slowly to bring the
/// nearest harpoon to bear, then fires from it. Asset-free.
#[test]
fn the_grapple_order_turns_a_harpoon_onto_the_target_before_firing() {
    let (mut app, a, b) = order_world(true, Side::Enemy);
    // One harpoon on the starboard beam (x), 60 degrees wide; the target dead ahead (-z).
    let beam = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
    app.world_mut().resource_mut::<Library>().classes[0].mounts[0].rot = beam;
    app.world_mut().resource_mut::<Library>().classes[0].mounts[0].arc = 60f32.to_radians();
    app.world_mut().write_message(BoardMsg::Grapple { grappler: a, target: b });
    tick(&mut app, 0.1);
    assert!(held(&mut app, a).is_empty(), "nothing bears: no harpoon fired");
    assert!(app.world().get::<GrappleOrder>(a).is_some(), "the order goes on");
    let ship = app.world().get::<Ship>(a).unwrap();
    assert_eq!(ship.order, crate::EngineOrder::Slow);
    let to = ship.waypoints[0];
    assert!(to.x < -1.0 && to.z.abs() < 1e-3, "turning to port puts the starboard harpoon on a target ahead, not {to}");
    // Turned that way, the harpoon bears and fires.
    *app.world_mut().get_mut::<Transform>(a).unwrap() = Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
    tick(&mut app, 0.1);
    assert!(held(&mut app, a).iter().any(|g| g.0 == b), "bearing now: fired");
    assert!(app.world().get::<GrappleOrder>(a).is_none());
}

/// A ship whose harpoon gun is missing from the data drops the order (with a warning) instead of stopping dead. Asset-free.
#[test]
fn a_grapple_order_without_a_known_harpoon_gun_is_dropped_without_stopping() {
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.world_mut().resource_mut::<Library>().guns.clear();
    app.world_mut().get_mut::<Ship>(a).unwrap().order = crate::EngineOrder::Full;
    app.world_mut().entity_mut(a).insert(GrappleOrder(b));
    tick(&mut app, 0.1);
    assert!(app.world().get::<GrappleOrder>(a).is_none() && held(&mut app, a).is_empty());
    assert_eq!(app.world().get::<Ship>(a).unwrap().order, crate::EngineOrder::Full, "not halted");
}

/// #288: the Grapple order is an order like the others. Starting it pushes it; a new order pushed over it ends the routine before it
/// fires; and the routine's own end (the harpoon fired) ends the order. Asset-free.
#[test]
fn a_new_order_ends_the_grapple_order_before_it_fires() {
    use crate::helm::Order;
    let (mut app, a, b) = order_world(true, Side::Enemy);
    app.world_mut().get_mut::<Transform>(b).unwrap().translation.z = -400.0; // out of reach: it sails for the target
    app.world_mut().write_message(BoardMsg::Grapple { grappler: a, target: b });
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Order>(a), Some(&Order::Grapple(b)), "the grapple is the ship's order");
    app.world_mut().get_mut::<Transform>(b).unwrap().translation.z = -40.0; // in reach now
    app.world_mut().get_mut::<Order>(a).unwrap().push(Order::Move(Vec3::X));
    tick(&mut app, 0.1);
    assert!(app.world().get::<GrappleOrder>(a).is_none() && held(&mut app, a).is_empty(), "ended, nothing fired");
    assert_eq!(app.world().get::<Order>(a), Some(&Order::Move(Vec3::X)), "the new order stands");
    app.world_mut().write_message(BoardMsg::Grapple { grappler: a, target: b });
    tick(&mut app, 0.1);
    assert!(held(&mut app, a).iter().any(|g| g.0 == b), "fired");
    assert_eq!(app.world().get::<Order>(a), Some(&Order::None), "the routine's end ends its order");
}

/// #288: a routine's component replaced by another (a computer's own fight over an ordered one) ends the old order: the hooks run on
/// discard, not only on removal. Asset-free.
#[test]
fn a_fight_replaced_by_another_ends_the_old_board_order() {
    use crate::helm::Order;
    let mut world = World::new();
    let (t1, t2) = (world.spawn_empty().id(), world.spawn_empty().id());
    let me = world.spawn(Order::None).id();
    let fight = |target, ordered| Boarding { target, ordered, interval: 1.0, since: 0.0, live: false, fx: vec![] };
    world.entity_mut(me).insert(fight(t1, true));
    assert_eq!(world.get::<Order>(me), Some(&Order::Board(t1)));
    world.entity_mut(me).insert(fight(t2, false));
    assert_eq!(world.get::<Order>(me), Some(&Order::None), "the ordered fight is over; the new one has no order");
    world.entity_mut(me).insert(fight(t1, true));
    world.entity_mut(me).insert(GrappleOrder(t2));
    assert_eq!(world.get::<Order>(me), Some(&Order::Grapple(t2)), "the last order pushed is the order");
    world.entity_mut(me).remove::<Boarding>();
    assert_eq!(world.get::<Order>(me), Some(&Order::Grapple(t2)), "a routine's end leaves another order");
}
