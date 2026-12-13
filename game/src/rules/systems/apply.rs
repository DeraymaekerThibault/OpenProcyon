//! Applying the effects a `Script::step` returned to the world: ship orders, flags, docking and tow messages, effects. One
//! implementation for the battle's rule update (`systems::update`) and the dev console, so a rule action does the same thing on every
//! map, as in the original (#939 step 7). An owner change moves a ship to its new owner's side in the alliance table the script holds
//! while it runs.

use super::*;
use crate::EngineOrder;
use bevy::math::ops;

/// Base queries as the rule dispatcher reads them (bases carry no `Ship`).
pub(in crate::rules) type Bases<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static mut MissionBase, &'static Transform, Option<(&'static crate::combat::ArmedBase, &'static mut Health)>),
    (Without<Ship>, Without<crate::environment::SpaceAnimal>),
>;
/// The dragons as the rule dispatcher reads them: the brain and the damage sections (#950).
pub(in crate::rules) type Dragons<'w, 's> =
    Query<'w, 's, (&'static mut crate::dragons::Dragon, Option<&'static mut Health>), (With<crate::environment::SpaceAnimal>, Without<Ship>)>;
/// The space animals (whales, with their movement, and dragons) as the rule dispatcher moves and shows them.
pub(in crate::rules) type Animals<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static mut crate::environment::SpaceAnimal, &'static mut Transform, &'static mut Visibility, Option<&'static mut crate::environment::swim::Swim>),
    Without<Ship>,
>;
pub(in crate::rules) type Mines<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Transform, &'static mut crate::combat::MapMine, Option<&'static mut crate::combat::Shell>),
    (Without<Ship>, Without<crate::environment::SpaceAnimal>),
>;

/// Everything the effects write to besides the ships and animals.
pub(in crate::rules) struct FxEnv<'a, 'w, 's> {
    /// The script the effects came from (dock times and hit counts live there; it holds the lent tow links).
    pub script: &'a mut Script,
    /// The map's or mission's `paths`.
    pub paths: &'a Value,
    pub lib: &'a Library,
    pub bases: &'a mut Bases<'w, 's>,
    pub dragons: &'a mut Dragons<'w, 's>,
    pub dock: &'a mut MessageWriter<'w, DockMsg>,
    pub board: &'a mut MessageWriter<'w, crate::boarding::BoardMsg>,
    pub asteroids: &'a mut MessageWriter<'w, crate::combat::AsteroidSetup>,
    pub meteors: &'a mut MessageWriter<'w, crate::nebula::MeteorRoute>,
    pub detonate: &'a mut MessageWriter<'w, crate::combat::Detonate>,
    pub event_fx: &'a Query<'w, 's, (Entity, &'static EventFx)>,
    pub fxlib: Option<&'a crate::fx::FxLib>,
    pub assets: Option<&'a AssetServer>,
    /// Who plays which fleet, to tell a human's ship from a computer's (`ship::is_human_ship`).
    pub players: Option<&'a crate::commands::Players>,
    pub fleets: Option<&'a crate::ship::Fleets>,
    pub sfx: Option<&'a mut Messages<crate::audio::Sfx>>,
    pub toggles: Option<&'a mut crate::panels::Toggles>,
    /// The difficulty factor's inputs (`combat::difficulty`), for damage the rules deal.
    pub difficulty: crate::combat::difficulty::Factors<'a>,
    /// The battle's orbit camera.
    pub orbit: Option<&'a mut Orbit>,
    /// The map's placed mines.
    pub mines: Option<&'a mut Mines<'w, 's>>,
}

/// The ECS access `apply` needs besides the ships and animals: one `SystemParam` for the rule update and the dev console, which build
/// their `FxEnv` from it.
#[derive(bevy::ecs::system::SystemParam)]
pub(in crate::rules) struct FxParam<'w, 's> {
    pub bases: Bases<'w, 's>,
    /// Not retail: the mines a custom mission's (or a skirmish map's) map places (`mines`), which its rules hand to players and address by group.
    pub mines: Mines<'w, 's>,
    pub dragons: Dragons<'w, 's>,
    pub difficulty: Option<Res<'w, crate::scenario::Difficulty>>,
    pub players: Option<Res<'w, crate::commands::Players>>,
    pub fleets: Option<Res<'w, crate::ship::Fleets>>,
    pub dock: MessageWriter<'w, DockMsg>,
    pub board: MessageWriter<'w, crate::boarding::BoardMsg>,
    pub asteroids: MessageWriter<'w, crate::combat::AsteroidSetup>,
    pub meteors: MessageWriter<'w, crate::nebula::MeteorRoute>,
    pub detonate: MessageWriter<'w, crate::combat::Detonate>,
    pub event_fx: Query<'w, 's, (Entity, &'static EventFx)>,
    pub fxlib: Option<Res<'w, crate::fx::FxLib>>,
    pub assets: Option<Res<'w, AssetServer>>,
    pub sfx: Option<ResMut<'w, Messages<crate::audio::Sfx>>>,
    pub toggles: Option<ResMut<'w, crate::panels::Toggles>>,
}

impl<'w, 's> FxParam<'w, 's> {
    /// The effect environment for `script`'s effects, with the battle's orbit camera.
    pub fn env<'a>(&'a mut self, script: &'a mut Script, paths: &'a Value, lib: &'a Library, orbit: Option<&'a mut Orbit>) -> FxEnv<'a, 'w, 's> {
        FxEnv {
            script,
            paths,
            lib,
            bases: &mut self.bases,
            dragons: &mut self.dragons,
            dock: &mut self.dock,
            board: &mut self.board,
            asteroids: &mut self.asteroids,
            meteors: &mut self.meteors,
            detonate: &mut self.detonate,
            event_fx: &self.event_fx,
            fxlib: self.fxlib.as_deref(),
            assets: self.assets.as_deref(),
            players: self.players.as_deref(),
            fleets: self.fleets.as_deref(),
            sfx: self.sfx.as_deref_mut(),
            toggles: self.toggles.as_deref_mut(),
            difficulty: crate::combat::difficulty::Factors::new(self.difficulty.as_deref().copied().unwrap_or_default().0, self.players.as_deref(), self.fleets.as_deref()),
            orbit,
            mines: Some(&mut self.mines),
        }
    }
}

/// Starts the speech line a `Script::step` returned (a sound file name) as a one-shot voice at the dialogue volume.
pub(in crate::rules) fn spawn_voice(commands: &mut Commands, assets: &AssetServer, file: &str) {
    commands.spawn((
        Scenario,
        crate::briefing::Voice,
        AudioPlayer::new(assets.load(crate::audio::sound(file))),
        PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(crate::menu::volume(crate::menu::Setting::Dialogue))),
    ));
}

/// Applies `fxs` to the world.
pub(in crate::rules) fn apply(fxs: Vec<Fx>, env: &mut FxEnv, commands: &mut Commands, ships: &mut Query<RuleShip>, animals: &mut Animals) {
    for fx in fxs {
        match fx {
            Fx::Formation(owner, kind, hold) => {
                let side = env.script.alliances.side_or_neutral(&owner);
                commands.queue(move |w: &mut World| crate::ship::set_formation(w, side, kind, hold));
            }
            Fx::Primary(units) => {
                if let Some(e) = units.first().copied() {
                    commands.queue(move |w: &mut World| {
                        let player = rules_human(w, e);
                        crate::ship::promote(w, player, e, true);
                    });
                }
            }
            Fx::Asteroids { units, path, closest, mode, speed, tumble } => {
                let path = path_points(env.paths, &path);
                env.asteroids.write(crate::combat::AsteroidSetup { units, path, closest, mode, draw: Some(crate::combat::BeltDraw { speed, tumble }) });
            }
            Fx::Path { units, path, closest, mode, fleet } => {
                let path = path_points(env.paths, &path);
                follow_path(ships, animals, env.dragons, env.fleets, fleet, &units, &path, closest, mode);
                // The group's rocks on their own path controller, with the follow mode as it is (#951).
                env.asteroids.write(crate::combat::AsteroidSetup { units, path, closest, mode, draw: None });
            }
            Fx::MeteorPath { group, path, closest, mode } => {
                let path = path_points(env.paths, &path);
                env.meteors.write(crate::nebula::MeteorRoute::Path { group, path, closest, mode });
            }
            Fx::MeteorSpeed(group, speed) => {
                env.meteors.write(crate::nebula::MeteorRoute::Speed { group, speed });
            }
            // A whale's throttle (`Swim::set_speed`); a dragon takes no velocity from the rules.
            Fx::Velocity(u, v) => {
                for e in u {
                    if let Ok((.., Some(mut swim))) = animals.get_mut(e) {
                        swim.set_speed(v);
                    }
                }
            }
            Fx::Event(set, name, on) => event_effect(commands, env.event_fx.iter(), env.fxlib, &env.script.point_sets, &set, &name, on),
            Fx::WeaponBar(open) => {
                if let Some(t) = env.toggles.as_mut() {
                    t.weapons = open;
                }
            }
            Fx::Sound(name) => {
                if let Some(sfx) = env.sfx.as_mut() {
                    sfx.write(crate::audio::Sfx::ui(&name));
                }
            }
            Fx::Throttle(u, v) => each_ship(ships, u, |s| s.ship.cap = v),
            // 'Set Group Throttle Percent' sets the current throttle (0..1) of every ship of the group, the human's included, on every
            // map: no cap ('Set Max Throttle Percent' is the cap) and no exception for the human or the kind of map (#939 step 7). The
            // ship sails on at that share of its top speed until its captain, its path or the player's next engine order sets another
            // (a computer captain's next think, mission AI's path throttle, a human's engine order: `commands::Kind::Engine`).
            Fx::Speed(u, v) => each_ship(ships, u, |s| {
                s.ship.set_throttle(v);
                s.mission.throttle = s.ship.throttle;
            }),
            // An island's core goes to 0 and the destroyed check follows (`combat::deaths`, #950): an armed asteroid with a vital section
            // breaks up and leaves; a base or volcano is only marked dead (no longer a target, still drawn). A dragon is never destroyed:
            // its core is 0 already, and the check exempts it, so the action does nothing to it.
            Fx::Destroy(u) => {
                // The core to 0, then the destroyed check (`combat::deaths`, #950; PROVISIONAL: read, not measured): a ship or island with
                // a vital section starts the destruction sequence (breakup, lifeboats when its flag is set), one without is only
                // marked dead, a ship under a script floor is left at 0 until the floor goes, a dragon is untouched. A rule's
                // destruction is nobody's kill (`combat::RuleDestroyed`).
                each_island(env.bases, &u, |_, h| h.core = 0.0);
                let mut struck: Vec<Entity> = u.iter().copied().filter(|e| env.bases.get(*e).is_ok_and(|b| b.3.is_some())).collect();
                each_ship(ships, u, |s| {
                    s.health.core = 0.0;
                    struck.push(s.entity);
                });
                for e in struck {
                    commands.entity(e).insert(crate::combat::RuleDestroyed);
                }
            }
            // Retail `Teleport Group/Unit`: every member goes to the first point. This engine keeps the group's layout round it, moves a hull
            // that would land in another to the nearest free spot and leaves the ships at rest (docs/re/collision.md "Teleport and overlap").
            Fx::Teleport(u, p) => {
                let members: Vec<_> = u.iter().filter_map(|e| ships.get(*e).ok().map(|s| (*e, s.transform.translation))).collect();
                let targets = super::teleport::layout(&members.iter().map(|m| m.1).collect::<Vec<_>>(), p);
                // Hulls a teleported ship must not land in: every other ship in play, and each member once it has been placed.
                let mut hulls: Vec<_> = ships
                    .iter()
                    .filter(|s| !u.contains(&s.entity) && !s.health.destroyed && *s.visibility != Visibility::Hidden)
                    .map(|s| crate::collision::spot::hull(env.lib.classes[s.ship.class].collision_bounds, s.transform))
                    .collect();
                for ((e, _), at) in members.iter().zip(targets) {
                    place(*e, at, None, true, Some(&mut hulls), env, commands, ships, animals);
                }
                for e in u.into_iter().filter(|e| !members.iter().any(|m| m.0 == *e)) {
                    place(e, p, None, false, None, env, commands, ships, animals); // animals and scenery go to the point itself
                }
            }
            // Not retail: `OP Teleport`, the retail teleport's way of placing a unit, plus the heading and the speed.
            Fx::Place { units, heading } => {
                for (e, p) in units {
                    place(e, p, heading, true, None, env, commands, ships, animals);
                }
            }
            // Not retail: `OP Follow Group`. A later order of any kind (path, attack, ram, hold, clear) replaces it; the mission AI keeps the
            // station (rules/systems/mission_ai.rs).
            // PROVISIONAL (#288 step 2b): on a Captain_Human ship, which the mission AI never keeps on station, a player's move order
            // stands, as before the order slot.
            Fx::Follow { units, group, station, distance } => each_ship(ships, units, |s| {
                s.helmsman.stop_at_end = false;
                if s.mission.human && s.order.destination().is_some() {
                    return;
                }
                s.order.push(crate::helm::Order::Follow(crate::rules::FollowOrder { group: group.clone(), station, distance, leader: None }));
            }),
            Fx::Dock(dockers, dockees) => {
                for d in dockers {
                    // docking.rs steers and stops the docker itself
                    if let Ok(RuleShipItem { helmsman: mut hm, .. }) = ships.get_mut(d) {
                        hm.stop_at_end = false;
                    }
                    if let Some(t) = dockees.first() {
                        env.dock.write(DockMsg::Dock { docker: d, dockee: *t });
                    }
                }
            }
            Fx::Tow(tower, towee) => {
                let at = |e| ships.get(e).ok().map(|s| (super::sim_pos(s.transform, s.interp), env.lib.classes[s.ship.class].radius));
                if let (Some((p, rp)), Some((q, rq))) = (at(tower), at(towee))
                    && crate::docking::tow_in_range(p, q, rp, rq)
                {
                    env.script.tows.set(tower, towee, true); // tugs placed alongside their tow (missions 1, 4, 5, 13)
                } else {
                    // Mission 10's Plunder starts ~700 units from the merchant it tows. PROVISIONAL: the original's approach is not traced.
                    env.dock.write(DockMsg::TowStart { tower, towee });
                }
            }
            // Each boarder takes the nearest live ship of the target group through the order a player's menu gives (boarding.rs): a
            // grapple, then the boarding once the hook has bitten.
            Fx::Board(boarders, targets) => {
                let at = |e| ships.get(e).ok().filter(|s| !s.health.destroyed).map(|s| super::sim_pos(s.transform, s.interp));
                for b in boarders {
                    let Some(from) = at(b) else { continue };
                    let target = targets.iter().copied().filter(|t| *t != b).filter_map(|t| Some((t, at(t)?))).min_by(|x, y| x.1.distance(from).total_cmp(&y.1.distance(from)));
                    match target {
                        Some((target, _)) => {
                            env.board.write(crate::boarding::BoardMsg::Order { boarder: b, target });
                        }
                        None => debug!("OP Board Ship: no live ship in the target group for {b}"),
                    }
                }
            }
            // Not retail: the crews of the ships take to the boats and the hulls are left disabled (lifeboats.rs launches the boats when it
            // sees `Abandoned` added, by the ship's Create Lifeboats flag). A hull that is already abandoned or destroyed is skipped.
            Fx::Abandon(u) => each_ship(ships, u, |s| {
                if s.health.destroyed || s.abandoned {
                    return;
                }
                s.ship.halt();
                s.ship.cap = 0.0;
                s.mission.hold_fire = true;
                s.order.end_attack();
                s.mission.ordered = None;
                commands.entity(s.entity).insert(crate::lifeboats::Abandoned);
            }),
            // Not retail: `OP Place Mines`. The mines are the map's own kind (combat/minefield.rs arms them); one of an unknown bullet is skipped.
            Fx::Mines { set, bullet, owner } => {
                if !env.lib.bullets.contains_key(&bullet) {
                    warn!("OP Place Mines: no bullet '{bullet}'");
                    continue;
                }
                let side = Some(env.script.alliances.side_or_neutral(&owner));
                for p in env.script.point_sets[&set].as_array().into_iter().flatten() {
                    let mine = crate::combat::MapMine { id: -1, bullet: bullet.clone(), owner: owner.clone(), side };
                    commands.spawn((Scenario, mine, Transform::from_translation(game_to_bevy(&p["pos"]))));
                }
            }
            // Not retail: `OP Spawn Ship`. The map's own ship spawn (`spawn_ship`), then what a scripted ship carries: its fleet slot, its
            // rules identity, its crew and arms record. It stands where the rules put it, with no check for a hull already there.
            Fx::Spawn { class, owner, pos, heading, name } => {
                let (Some(assets), Some(fxl)) = (env.assets, env.fxlib) else {
                    warn!("OP Spawn Ship: no asset server or effects library here");
                    continue;
                };
                let Some(ci) = env.lib.classes.iter().position(|c| c.name == class && c.name.starts_with("Ship_") && !c.is_lifeboat) else {
                    warn!("OP Spawn Ship: no ship class '{class}'");
                    continue;
                };
                let side = env.script.alliances.side_or_neutral(&owner);
                // After the owner's ships in the roster; ships spawned in one frame share a slot and keep their spawn order.
                let slot = ships.iter().filter(|s| s.ship.side == side).count();
                let class = &env.lib.classes[ci].name;
                let e = crate::spawn_ship(commands, assets, env.lib, fxl, class, side, pos, heading.unwrap_or(0.0), Some(name.clone()));
                let member = crate::ship::FleetMember(slot);
                let human = crate::ship::is_human_ship(side, Some(&member), env.players, env.fleets);
                commands.entity(e).insert((member, MissionShip::placed(-1, name)));
                // A human's ship keeps the empty record `spawn_ship` gives it; a computer's has the Average generic crew, as a placed
                // ship without a Setup Ship.
                if !human {
                    commands.entity(e).insert(crate::crew_arms::CrewArms::generic(crate::boarding::Skill::Average));
                }
            }
            Fx::Dockable(u, on) => {
                for e in u {
                    env.dock.write(DockMsg::Enabled(e, on));
                }
            }
            Fx::Boardable(u, on) => {
                for e in u {
                    env.board.write(crate::boarding::BoardMsg::Boardable(e, on));
                }
            }
            // Ships only: bases, rocks and animals have no flag.
            Fx::Lifeboats(u, on) => each_ship(ships, u, |s| s.mission.create_lifeboats = on),
            Fx::IslandRepair(u, on) => {
                for e in u {
                    env.dock.write(DockMsg::Repairs(e, on));
                }
            }
            // The ship's own dock time (docking.rs keeps it): its next docking lasts that long, or the repair time if longer.
            Fx::DockTime(u, secs) => {
                for e in u.into_iter().filter(|e| ships.contains(*e)) {
                    commands.entity(e).insert(crate::docking::DockTime(secs));
                }
            }
            Fx::Stance(u, st) => {
                each_dragon(env.dragons, &u, |d| d.stance = st);
                each_ship(ships, u, |s| s.mission.stance = st);
            }
            Fx::Owner(u, o) => {
                // Not retail: a placed mine fights for the side its new owner has in the alliance table.
                let side = env.script.alliances.side_or_neutral(&o);
                let mine_side = Some(side);
                for e in u {
                    if let Ok((_, mut base, ..)) = env.bases.get_mut(e) {
                        // A rule's hand-over is no capture: the base's owner before any capture moves with it.
                        (base.side, base.start) = (side, side);
                    }
                    if let Ok((_, mut animal, ..)) = animals.get_mut(e) {
                        animal.owner = o.clone();
                    }
                    // A placed mine fights for its new owner's side.
                    if let Some(Ok((.., mut mine, shell))) = env.mines.as_mut().map(|m| m.get_mut(e)) {
                        mine.owner.clone_from(&o);
                        mine.side = mine_side;
                        if let (Some(mut shell), Some(side)) = (shell, mine_side) {
                            shell.side = side;
                        }
                    }
                    // A ship's one owner, a lifeboat's too (#940).
                    if let Ok(RuleShipItem { ship: mut sh, .. }) = ships.get_mut(e) {
                        sh.side = side;
                    }
                }
            }
            Fx::Visible(u, v) => {
                for e in u {
                    if env.bases.contains(e) {
                        commands.entity(e).insert(if v { Visibility::Inherited } else { Visibility::Hidden });
                    }
                    if let Ok((_, mut animal, _, mut vis, _)) = animals.get_mut(e) {
                        animal.visible = v;
                        *vis = if v { Visibility::Inherited } else { Visibility::Hidden };
                    }
                    if let Ok(RuleShipItem { mission: mut ms, visibility: mut vis, .. }) = ships.get_mut(e) {
                        ms.visible = v;
                        *vis = if v { Visibility::Inherited } else { Visibility::Hidden };
                        // The original sets the collidable state with the same value: a hidden ship collides with nothing, and
                        // showing it makes it collide again, undoing an earlier 'Set Collidable' FALSE (docs/re/collision.md).
                        marker(commands, vec![e], !v, crate::collision::Ghost);
                    }
                }
            }
            Fx::Invuln(u, v) => each_ship(ships, u, |s| s.mission.invuln = v),
            Fx::Flag(u, tex) => each_ship(ships, u, |s| s.mission.flag.clone_from(&tex)),
            Fx::Label(u, text) => {
                for e in u {
                    commands.entity(e).insert(crate::ShipName(text.clone()));
                }
            }
            Fx::Banner(u, bn) => each_ship(ships, u, |s| s.mission.banner.clone_from(&bn)),
            Fx::Ram(u, g) => each_ship(ships, u, |s| s.order.attack(&g, true)),
            Fx::Attack(u, g) => {
                each_dragon(env.dragons, &u, |d| add_once(&mut d.attack, &g));
                each_ship(ships, u, |s| s.order.attack(&g, false));
            }
            // Only script-given orders are cleared: the human's own course and throttle, and a player's move order to a captain, stay. A
            // dock, tow, grapple or board order stays too, as its routine did before it was an order (#288; PROVISIONAL: not read).
            Fx::Clear(u) => {
                each_dragon(env.dragons, &u, |d| d.attack.clear());
                each_ship(ships, u, |s| {
                    let primary = s.primary;
                    s.order.end_if(|o| !matches!(o, crate::helm::Order::Move(_)) && o.routine().is_none() && !(primary && matches!(o, crate::helm::Order::Course)));
                    if !s.primary {
                        s.ship.waypoints.clear();
                        s.ship.order = EngineOrder::Stop;
                        s.ship.goal = None;
                    }
                });
            }
            Fx::Damage(u, p) => {
                // Islands and dragons take it through the same hit routine (#950; PROVISIONAL, no retail script aims it at one): no
                // attacker, so only an island of a human player takes the factor (no dragon is a human player's).
                let (lib, difficulty) = (env.lib, env.difficulty);
                // The scars it scatters (#964): on each ship and island that is neither dying nor fully invulnerable.
                let mut scarred: Vec<Entity> = u.iter().copied().filter(|&e| matches!(env.bases.get(e), Ok((.., Some((_, h)))) if !h.destroyed)).collect();
                each_island(env.bases, &u, |(base, owner), h| {
                    let scale = difficulty.scale(None, difficulty.human(None, owner));
                    crate::combat::fraction_hit(&lib.classes[base.class], h, p, 0.0, scale, None);
                });
                for &e in &u {
                    if let Ok((d, Some(mut h))) = env.dragons.get_mut(e) {
                        crate::combat::fraction_hit(d.class(lib), &mut h, p, 0.0, difficulty.scale(None, false), None);
                    }
                }
                each_ship(ships, u, |s| {
                    // No attacker: only a human player's ships take the difficulty factor, by owner; an allied computer ship (mission 2's
                    // SS Coventry) takes the damage whole.
                    let human = env.difficulty.human(None, s.ship.side);
                    if !s.health.destroyed && s.mission.invuln < 1.0 {
                        scarred.push(s.entity);
                    }
                    let core = crate::combat::fraction_hit(&env.lib.classes[s.ship.class], &mut s.health, p, s.mission.invuln, env.difficulty.scale(None, human), Some(&s.ship));
                    // No attacker: the core it takes counts only as the owner's damage taken.
                    let victim = s.entity;
                    if core > 0.0 {
                        commands.queue(move |w: &mut World| {
                            if let Some(mut out) = w.get_resource_mut::<Messages<crate::stats::Tally>>() {
                                out.write(crate::stats::Tally::Core { by: None, victim, core });
                            }
                        });
                    }
                });
                commands.queue(move |w: &mut World| {
                    if let Some(mut out) = w.get_resource_mut::<Messages<crate::decals::Scatter>>() {
                        out.write_batch(scarred.into_iter().map(|owner| crate::decals::Scatter { owner, fraction: p }));
                    }
                });
            }
            // The ship's one hold, the right-click menu's Hold (`ship::set_hold`), on every map: the controls stop at once (a later
            // order in the same pass still counts), the marker follows. Ships only: a dragon is not held.
            Fx::Hold(u, on) => {
                for e in u {
                    let Ok(RuleShipItem { ship: mut sh, order: mut o, .. }) = ships.get_mut(e) else { continue };
                    if on {
                        crate::ship::hold_stop(&mut sh, &mut o);
                        commands.entity(e).insert(crate::ship::HoldPosition);
                    } else {
                        commands.entity(e).remove::<crate::ship::HoldPosition>();
                    }
                }
            }
            Fx::ResetHits(u) => {
                for e in u {
                    env.script.hits.remove(&e);
                    env.script.hits_by.retain(|k, _| k.1 != e);
                }
            }
            Fx::Border(u, zone) => {
                // A ship's or dragon's zone: the named polygon, or the world box when cleared (or the volume is unknown).
                let polygon = zone.as_deref().map(|z| env.script.volume(z)).filter(|r| r.len() >= 3);
                each_dragon(env.dragons, &u, |d| d.zone.set_polygon(polygon.cloned()));
                each_ship(ships, u, |s| s.ship.zone.set_polygon(polygon.cloned()));
            }
            Fx::ReturnPoint(u, p) => {
                each_dragon(env.dragons, &u, |d| d.zone.return_point = Some(p));
                each_ship(ships, u, |s| s.ship.zone.return_point = Some(p));
            }
            Fx::Towable(u, on) => marker(commands, u, !on, crate::docking::NoTow),
            Fx::Movable(u, on) => marker(commands, u, !on, crate::collision::Pinned),
            Fx::Collidable(u, on) => marker(commands, u, !on, crate::collision::Ghost),
            Fx::Captain(u, human) => {
                let handed: Vec<Entity> = u.iter().copied().filter(|e| human && ships.contains(*e)).collect();
                each_ship(ships, u, |s| s.mission.human = human);
                // The original sets the owning player's control to human; here one human plays one fleet, so the ship's owner is
                // handed over by moving the ship into the human's fleet.
                // Each ship in turn becomes the primary, so the last one ends up commanding: it is promoted first, then the others join
                // the fleet under it (a promotion retires the command ship before it, which would remove a rule-placed one).
                if let Some(&last) = handed.last() {
                    commands.queue(move |w: &mut World| {
                        let player = rules_human(w, last);
                        crate::ship::promote(w, player, last, true);
                        let Some(side) = crate::commands::fleet_of(w, player) else { return };
                        for &e in &handed[..handed.len() - 1] {
                            if w.get::<Health>(e).is_some_and(|h| !h.destroyed)
                                && let Some(mut s) = w.get_mut::<Ship>(e)
                            {
                                s.side = side;
                            }
                        }
                        crate::ship::reconcile_fleets(w);
                    });
                }
            }
            Fx::Cloak(u, on, ai_override) => {
                // Through the cloak's own gates only (`cloak::rule_order`): a TRUE inside the 5 s idle gate does nothing.
                for e in u {
                    if ships.contains(e) {
                        commands.queue(move |w: &mut World| crate::cloak::rule_order(w, e, on, ai_override));
                    }
                }
            }
            Fx::WarningShots(u, on) => each_ship(ships, u, |s| s.mission.warning_shots = on),
            Fx::Current(name, path) => {
                commands.spawn((Scenario, crate::environment::Current::new(path).named(&name)));
            }
            // Not retail: `OP Etherium Current` changes the current of that path (retail or made by this action), or makes one.
            Fx::CurrentSet { name, path, strength, width, on } => commands.queue(move |w: &mut World| {
                let found = w.query::<(Entity, &crate::environment::Current)>().iter(w).find(|(_, c)| c.name() == name).map(|(e, _)| e);
                match found {
                    Some(e) => {
                        if let Some(mut c) = w.get_mut::<crate::environment::Current>(e) {
                            c.set(strength, width, on);
                        }
                    }
                    None => {
                        let mut c = crate::environment::Current::new(path).named(&name);
                        c.set(strength, width, on);
                        w.spawn((Scenario, c));
                    }
                }
            }),
            Fx::DarkMatter(volume) => {
                // The blast starts at the volume's centre (game x, y) at the ships' height.
                if let Some(c) = env.script.volume(&volume).centroid() {
                    env.detonate.write(crate::combat::Detonate { bullet: "Bullet_DarkMatterExplosion".into(), at: Vec3::new(c.x, 0.0, -c.y), shooter: None, owner: None });
                }
            }
            Fx::Longboat(u) => {
                // Launched from the human's command ship: alongside it, same heading.
                let from = ships.iter().find(|s| s.primary).map(|s| (super::sim_pos(s.transform, s.interp), s.ship.heading, env.lib.classes[s.ship.class].radius));
                if let Some((p, heading, r)) = from {
                    for (k, e) in u.into_iter().enumerate() {
                        if let Ok(RuleShipItem { ship: mut sh, transform: mut tf, .. }) = ships.get_mut(e) {
                            let side = Vec3::new(ops::cos(heading), 0.0, -ops::sin(heading));
                            tf.translation = p + side * (r + 8.0 + 6.0 * k as f32);
                            sh.heading = heading;
                            sh.waypoints.clear();
                            sh.speed = 0.0;
                        }
                    }
                }
            }
            Fx::DragonStance(u, st) => each_dragon(env.dragons, &u, |d| d.stance = st),
            Fx::DragonThreshold(u, t) => each_dragon(env.dragons, &u, |d| d.threshold = t),
            Fx::Orbit { unit, dist, angle } => {
                let Some(orbit) = env.orbit.as_mut() else { continue };
                orbit.focus = unit;
                orbit.dist = dist;
                let heading = unit.and_then(|e| ships.get(e).ok()).or_else(|| ships.iter().find(|s| s.primary)).map_or(0.0, |s| s.ship.heading);
                orbit.yaw = heading + angle.to_radians();
            }
        }
    }
}

/// The human a rule's ship handoff ('Set Fleet Primary Ship', Captain_Human) goes to: this machine's player outside a match. In a
/// match every machine must pick the same one: the human whose fleet the ship sails in, else the human of the lowest slot.
/// PROVISIONAL: which human the original hands a ship to in a multiplayer battle is not read.
fn rules_human(w: &World, ship: Entity) -> crate::commands::PlayerId {
    let Some(players) = w.get_resource::<crate::commands::Players>().filter(|p| p.is_match()) else { return crate::commands::local_player(w) };
    let side = w.get::<Ship>(ship).map(|s| s.side);
    let humans = || players.list.iter().filter(|(_, p)| p.human);
    humans().find(|(_, p)| Some(p.side) == side).or_else(|| humans().next()).map_or(players.local, |(id, _)| *id)
}

/// Moves one unit to `p` (the retail `Teleport Group/Unit`, with `heading` and `clear_speed` off): a ship loses its waypoints, an animal its
/// velocity, scenery moves with its collision body. Not retail: `heading` (radians about +Y; ships only) and `clear_speed` (a ship's speed and
/// turn rate, and the push of a contact or a current) are what `OP Teleport` adds. Not retail: `retail_fix` is the retail teleport's engine-added
/// handling of a ship; it lands on the nearest spot clear of `retail_fix`'s hulls (and joins them), and the
/// human's ship also drops its throttle, sail order and course (`teleport::stop`).
#[expect(clippy::too_many_arguments, reason = "one placement: the ship's handles plus where and how to place it")]
fn place(
    e: Entity,
    p: Vec3,
    heading: Option<f32>,
    clear_speed: bool,
    retail_fix: Option<&mut Vec<crate::collision::tree::Box3>>,
    env: &FxEnv,
    commands: &mut Commands,
    ships: &mut Query<RuleShip>,
    animals: &mut Animals,
) {
    if let Ok(RuleShipItem { ship: mut sh, transform: mut tf, mission, primary, mut order, .. }) = ships.get_mut(e) {
        tf.translation = p;
        sh.waypoints.clear();
        let human = mission.human || primary;
        if let Some(hulls) = retail_fix {
            let bounds = env.lib.classes[sh.class].collision_bounds;
            let rotation = heading.map_or(tf.rotation, Quat::from_rotation_y);
            tf.translation = crate::collision::spot::free_spot(bounds, rotation, p, hulls);
            hulls.push(crate::collision::spot::hull(bounds, &Transform { rotation, ..*tf }));
            super::teleport::stop(&mut sh, human);
            if human {
                order.end_move();
            }
        }
        if clear_speed {
            sh.speed = 0.0;
            sh.ang_vel = 0.0;
            commands.queue(move |w: &mut World| {
                if let Some(mut d) = w.get_mut::<crate::collision::Drift>(e) {
                    d.0 = Vec3::ZERO;
                }
            });
        }
        if let Some(h) = heading {
            sh.heading = h;
            tf.rotation = Quat::from_rotation_y(h);
        }
    } else if let Ok((_, _, mut tf, _, swim)) = animals.get_mut(e) {
        // Nothing else: a whale keeps its velocity and path (the original sets the position only), but a pending teleport-loop jump
        // would undo the rule's position.
        tf.translation = p;
        if let Some(mut swim) = swim {
            swim.placed();
        }
    } else if env.bases.contains(e) {
        // Scenery (wrecks): move the model and its collision body together.
        commands.queue(move |w: &mut World| {
            let Some(old) = w.get::<Transform>(e).map(|t| t.translation) else { return };
            let delta = (p - old).with_y(0.0);
            if let Some(mut t) = w.get_mut::<Transform>(e) {
                t.translation += delta;
            }
            if let Some(mut o) = w.get_mut::<crate::collision::Obstacle>(e) {
                o.translate(delta);
            }
        });
    }
}

/// Runs `f` on each of `units` that is a mission ship (bases, rocks and animals are skipped).
pub(in crate::rules) fn each_ship(ships: &mut Query<RuleShip>, units: Vec<Entity>, mut f: impl FnMut(&mut RuleShipItem)) {
    for e in units {
        if let Ok(mut s) = ships.get_mut(e) {
            f(&mut s);
        }
    }
}

/// Runs `f` on each of `units` that is an island with damage sections (#950: a base, volcano or armed asteroid), with its class and
/// owner, on its hit points; a dead one is left out.
fn each_island(bases: &mut Bases, units: &[Entity], mut f: impl FnMut((&crate::combat::ArmedBase, crate::Side), &mut Health)) {
    for &e in units {
        if let Ok((_, base, _, Some((armed, mut h)))) = bases.get_mut(e)
            && !h.destroyed
        {
            f((armed, base.side), &mut h);
        }
    }
}

/// Runs `f` on each of `units` that is a dragon.
pub(in crate::rules) fn each_dragon(dragons: &mut Dragons, units: &[Entity], mut f: impl FnMut(&mut crate::dragons::Dragon)) {
    for &e in units {
        if let Ok((mut d, _)) = dragons.get_mut(e) {
            f(&mut d);
        }
    }
}

/// Adds or removes a marker component on each of `units`.
fn marker<C: Component + Clone>(commands: &mut Commands, units: Vec<Entity>, on: bool, c: C) {
    for e in units {
        if on {
            commands.entity(e).insert(c.clone());
        } else {
            commands.entity(e).remove::<C>();
        }
    }
}

fn add_once(list: &mut Vec<String>, g: &str) {
    if !list.iter().any(|x| x == g) {
        list.push(g.to_string());
    }
}
