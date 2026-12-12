//! #950: islands (bases, volcanoes, armed asteroids) and dragons take every hit through the ships' one hit routine. Asset-free.
use super::*;
use crate::commands::{Player, PlayerId, Players};

/// A wooden section: a 10 x 10 square facing +Z at the origin (a shell flying down -Z meets it), with `hp` hit points.
fn wall(hp: f32, vital: bool) -> Section {
    let (a, b, c, d) = (Vec3::new(-5.0, -5.0, 0.0), Vec3::new(5.0, -5.0, 0.0), Vec3::new(5.0, 5.0, 0.0), Vec3::new(-5.0, 5.0, 0.0));
    Section {
        label: "Tower_wood".into(),
        material: "Hull Wood".into(),
        hp,
        vital,
        core_pct: 100.0,
        min: Vec3::new(-5.0, -5.0, -0.5),
        max: Vec3::new(5.0, 5.0, 0.5),
        tris: vec![[a, b, c], [a, c, d]],
        ..default()
    }
}

/// An island class of one section (`vital` or not) and `core` core hit points.
fn island(core: f32, vital: bool) -> Class {
    let mut c = crate::fixed_tests::synthetic_class();
    c.name = "Island".into();
    c.sections = vec![wall(1000.0, vital)];
    c.core_hp = core;
    c
}

/// A shell that deals 10 to wood and dragon scale, has no fire chance and never ricochets.
fn bullets() -> std::collections::HashMap<String, BulletDef> {
    let shell = serde_json::json!({"lifetime": 10.0, "hitpoints": 1.0, "impact_vol": 1.0, "impact_max": 100.0, "impact_snd": {},
        "damage": {"Wood": [10, 10, 0, 0, 0], "Dragon": [10, 10, 0, 0, 0]}});
    let blast = serde_json::json!({"lifetime": 10.0, "hitpoints": 1.0, "impact_vol": 1.0, "impact_max": 100.0, "impact_snd": {},
        "damage": {"Wood": [10, 10, 0, 0, 0], "Dragon": [10, 10, 0, 0, 0]}, "blast": {"radius": 100.0, "duration": 1.0}});
    [("Bullet_Test".to_string(), crate::data::bullet_def(&shell)), ("Bullet_Blast".to_string(), crate::data::bullet_def(&blast))].into()
}

fn lib(class: Class) -> Library {
    Library { classes: vec![class], guns: default(), bullets: bullets(), names: default(), clips: default() }
}

/// The human plays side 0, a computer side 1; the map's own base player (Border Dispute's) is an owner of neither.
fn players() -> Players {
    let player = |side, human| Player { side, human };
    Players { list: [(PlayerId(0), player(Side::Player, true)), (PlayerId(1), player(Side(1), false))].into(), local: PlayerId(0), ..Default::default() }
}

/// #950 Tests: on Normal, a hit by the human's ship on a hostile base takes x2 and a computer base's hit on the human's ship x0.5; a
/// base of the map's own base player (Border Dispute's measured x1) takes none: the factor goes by owners only, no exception for bases.
#[test]
fn the_difficulty_factor_on_base_hits_goes_by_owners_only() {
    let players = players();
    let f = super::difficulty::Factors::new(1, Some(&players), None);
    let (human, computer, map_base) = (Side::Player, Side(1), Side(7));
    let scale = |attacker: Side, victim: Side| f.scale(Some(f.human(None, attacker)), f.human(None, victim));
    assert_eq!(scale(human, computer), 2.0, "the human's ship on a hostile base");
    assert_eq!(scale(computer, human), 0.5, "a computer base on the human's ship");
    assert_eq!(scale(map_base, computer), 1.0, "a map-owned base on a computer ship");
    assert_eq!(scale(human, human), 0.5, "the human's own base takes the incoming factor");
}

/// A shell world: `shells` alone, one island of `class` at the origin owned by `owner`.
fn shell_app(class: Class, owner: Side) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(players())
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .add_systems(Update, (crate::tick_start, shells).chain());
    let hp = Health::new(&class);
    app.insert_resource(lib(class));
    let base = app.world_mut().spawn((Transform::default(), ArmedBase { class: 0 }, crate::campaign::MissionBase::new(1, owner), hp)).id();
    (app, base)
}

/// Fires one test shell of `side` from 20 units out straight at the island's wall; what the wall lost.
fn shoot(app: &mut App, base: Entity, side: Side, shooter: Option<Entity>) -> f32 {
    let before = app.world().get::<Health>(base).unwrap().sections[0];
    let shooter = shooter.unwrap_or_else(|| app.world_mut().spawn_empty().id());
    let shell = Shell { vel: Vec3::new(0.0, 0.0, -200.0), side, ..super::tests::test_shell(app.world().resource::<Library>(), "Bullet_Test", shooter) };
    app.world_mut().spawn((shell, Transform::from_xyz(0.0, 0.0, 20.0)));
    for _ in 0..3 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.1));
        app.update();
    }
    before - app.world().get::<Health>(base).unwrap().sections[0]
}

/// #950 Tests: an allied shell damages a base section (no side test on islands), through the hit routine and its difficulty factor;
/// an island's own shots leave it for their first second.
#[test]
fn any_shell_that_meets_an_island_section_damages_it() {
    let (mut app, base) = shell_app(island(-858993460.0, false), Side::Player);
    assert_eq!(shoot(&mut app, base, Side::Player, None), 5.0, "the human's own base: struck, at the incoming factor");
    let (mut app, base) = shell_app(island(-858993460.0, false), Side(1));
    assert_eq!(shoot(&mut app, base, Side(1), None), 10.0, "a computer's shell on its own base: struck, x1");
    assert_eq!(shoot(&mut app, base, Side::Player, None), 20.0, "the human's shell on a hostile base: x2 on Normal");
    assert_eq!(shoot(&mut app, base, Side(1), Some(base)), 0.0, "its own fresh shot passes");
    app.world_mut().entity_mut(base).insert(Visibility::Hidden);
    assert_eq!(shoot(&mut app, base, Side::Player, None), 0.0, "an island a rule has hidden is not there");
    app.world_mut().entity_mut(base).insert(Visibility::Inherited);
    app.world_mut().get_mut::<Health>(base).unwrap().destroyed = true;
    let shells = |app: &mut App| app.world_mut().query::<&Shell>().iter(app.world()).count();
    let flying = shells(&mut app);
    assert_eq!(shoot(&mut app, base, Side::Player, None), 0.0, "a dead island takes no damage");
    assert_eq!(shells(&mut app), flying, "but its part still stops the shot");
}

/// A blast world: `blasts` alone, one island of `class` owned by side 1, struck by a blast of the human's 10 units away.
fn blast_hit(class: Class) -> (App, Entity) {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(5))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(players())
        .add_message::<Hit>()
        .add_message::<Splashed>()
        .add_message::<Destroyed>()
        .add_message::<Sfx>()
        .add_systems(Update, lob::blasts);
    let hp = Health::new(&class);
    app.insert_resource(lib(class));
    let base = app.world_mut().spawn((Transform::default(), ArmedBase { class: 0 }, crate::campaign::MissionBase::new(1, Side(1)), hp)).id();
    let shooter = app.world_mut().spawn_empty().id();
    let blast = lob::Blast::new("Bullet_Blast", Some(shooter), Some(Side::Player), 100.0, 1.0);
    app.world_mut().spawn((blast, Transform::from_xyz(0.0, 0.0, 10.0)));
    for _ in 0..40 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
        app.update();
    }
    (app, base)
}

/// A lob blast strikes an island section through the hit routine: the human's blast on a hostile base takes the outgoing factor and the
/// roll is whole.
#[test]
fn a_blast_strikes_an_island_through_the_hit_routine() {
    let (app, base) = blast_hit(island(-858993460.0, false));
    // 10 x (1 - 10 / 100) x 2 = 18.
    assert_eq!(app.world().get::<Health>(base).unwrap().sections[0], 1000.0 - 18.0);
}

/// A destroyed-check world: `deaths` after `note_damagers`.
fn deaths_app(class: Class) -> App {
    let mut app = App::new();
    app.insert_resource(lib(class))
        .init_resource::<LastDamager>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<crate::lifeboats::ShipLost>()
        .add_systems(Update, (note_damagers, deaths).chain());
    app
}

/// #950 Tests: a large armed asteroid (a vital section) breaks up once that section is gone and the core bleed reaches 0, credited to
/// its last shooter; a medium one (no vital section) never bleeds, and a base whose core a rule sets to 0 is only marked dead.
#[test]
fn an_armed_asteroid_breaks_up_once_its_vital_section_and_core_are_gone() {
    let class = island(185.0, true);
    let mut hp = Health::new(&class);
    let mut rng = Rng::default();
    let mut app = deaths_app(class.clone());
    let shooter = app.world_mut().spawn_empty().id();
    while hp.core > 0.0 {
        apply_hit(&class, &mut hp, 0, &|_| [300.0, 300.0, 0.0, 0.0, 0.0], 0.0, Profile::UNCREWED, &mut rng);
    }
    assert_eq!(hp.core, 0.0, "the bleed is clamped at 0");
    let rock = app.world_mut().spawn((ArmedBase { class: 0 }, hp)).id();
    app.world_mut().write_message(Hit { shooter, victim: rock, side: Some(Side::Player) });
    app.update();
    let sent: Vec<_> = app.world_mut().resource_mut::<Messages<Destroyed>>().drain().map(|d| (d.by, d.victim, d.side)).collect();
    assert_eq!(sent, vec![(shooter, rock, Some(Side::Player))], "a kill credited to its last shooter");
    assert!(app.world().get::<Health>(rock).unwrap().destroyed && app.world().get::<Sinking>(rock).is_some(), "it breaks up like a ship");

    let class = island(75.0, false);
    let mut hp = Health::new(&class);
    for _ in 0..10 {
        apply_hit(&class, &mut hp, 0, &|_| [300.0, 300.0, 0.0, 0.0, 0.0], 0.0, Profile::UNCREWED, &mut rng);
    }
    assert_eq!((hp.sections[0], hp.core), (0.0, 75.0), "no vital section: the core never bleeds");
    let mut app = deaths_app(class.clone());
    let medium = app.world_mut().spawn((ArmedBase { class: 0 }, hp)).id();
    let base = app.world_mut().spawn((ArmedBase { class: 0 }, Health { core: -858993460.0, ..Health::new(&class) })).id();
    app.update();
    assert!(!app.world().get::<Health>(medium).unwrap().destroyed && !app.world().get::<Health>(base).unwrap().destroyed, "neither dies");
    app.world_mut().get_mut::<Health>(base).unwrap().core = 0.0;
    app.update();
    assert!(app.world().get::<Health>(base).unwrap().destroyed, "a core of 0 marks it dead");
    assert!(app.world().get::<Sinking>(base).is_none(), "nothing is shown: no breakup");
    assert!(app.world_mut().resource_mut::<Messages<Destroyed>>().drain().next().is_none(), "and no kill");
}

/// A dragon at the origin of the import's class (here the fallback: one 500 Dragon Scale section, no core), owned by nobody human.
fn spawn_dragon(app: &mut App) -> Entity {
    let dragon = crate::dragons::Dragon::test();
    let hp = Health::new(dragon.class(app.world().resource::<Library>()));
    let animal = crate::environment::SpaceAnimal::new("Dragons", 9.0, Vec3::ZERO, 0, true);
    app.world_mut().spawn((Transform::default(), Visibility::Inherited, animal, dragon, hp)).id()
}

/// #950 Tests: a shell strikes a dragon through the hit routine (the human's shot: x2 on Normal); a dragon at 0 hit points stays in the
/// world (not destroyed, not hidden, no kill) and flees.
#[test]
fn a_dragon_at_0_stays_in_the_world_and_flees() {
    let (mut app, _) = shell_app(island(100.0, false), Side(1));
    app.init_resource::<LastDamager>().add_message::<crate::lifeboats::ShipLost>().add_systems(Update, deaths.after(shells));
    let dragon = spawn_dragon(&mut app);
    assert_eq!(shoot(&mut app, dragon, Side::Player, None), 20.0, "the human's shell: x2");
    app.world_mut().get_mut::<Health>(dragon).unwrap().sections[0] = 5.0;
    assert_eq!(shoot(&mut app, dragon, Side::Player, None), 5.0, "down to 0");
    let world = app.world();
    let hp = world.get::<Health>(dragon).expect("still in the world");
    assert!(hp.sections[0] == 0.0 && hp.core == 0.0 && !hp.destroyed, "at 0, never destroyed");
    assert!(world.get::<Visibility>(dragon) == Some(&Visibility::Inherited) && world.get::<crate::environment::SpaceAnimal>(dragon).unwrap().visible, "still shown");
    assert!(world.get::<Sinking>(dragon).is_none(), "no breakup");
    let d = world.get::<crate::dragons::Dragon>(dragon).unwrap();
    assert!(d.flees(d.class(world.resource::<Library>()), hp), "it flees at the default threshold");
    assert!(world.resource::<Messages<Destroyed>>().is_empty(), "no kill");
}

/// #950 Tests: a lob blast within its radius damages a dragon (it walked ships and islands only before).
#[test]
fn a_blast_within_its_radius_damages_a_dragon() {
    let (mut app, _) = blast_hit(island(100.0, false));
    // A second blast of the human's, 10 units from a dragon at the origin.
    let dragon = spawn_dragon(&mut app);
    let shooter = app.world_mut().spawn_empty().id();
    app.world_mut().spawn((lob::Blast::new("Bullet_Blast", Some(shooter), Some(Side::Player), 100.0, 1.0), Transform::from_xyz(0.0, 0.0, 10.0)));
    for _ in 0..40 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
        app.update();
    }
    // 10 x (1 - 10 / 100) x 2 = 18.
    assert_eq!(app.world().get::<Health>(dragon).unwrap().sections[0], 500.0 - 18.0);
}
