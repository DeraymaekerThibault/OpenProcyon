//! The boarding fight: boarders, messages, casualties per tick and capture.
use super::*;
use bevy::math::ops;

/// What the menu and the AI need to know about boarding; the original's boarding tests in one place.
#[derive(SystemParam)]
pub struct Boarders<'w, 's> {
    bodies: Query<'w, 's, (Body<'static>, &'static Boardable)>,
    owners: Query<'w, 's, (Option<&'static MissionShip>, Option<&'static MissionBase>)>,
    base_sides: Query<'w, 's, &'static crate::combat::BaseSide>,
    fighters: Query<'w, 's, (Entity, &'static Boarding)>,
    grapples: Query<'w, 's, (Entity, &'static Grapple)>,
    ships: Query<'w, 's, (&'static Ship, &'static Health, Option<&'static crate::combat::GunStates>)>,
    abandoned: Query<'w, 's, (), With<crate::lifeboats::Abandoned>>,
    lib: Res<'w, Library>,
    table: crate::alliance::Hostility<'w>,
}
impl Boarders<'_, '_> {
    fn who(&self, e: Entity) -> Option<Side> {
        thing_side(&self.table, self.ships.get(e).ok().map(|s| s.0), self.owners.get(e).ok().and_then(|o| o.1), self.base_sides.get(e).ok())
    }
    pub fn hostile(&self, a: Entity, b: Entity) -> bool {
        hostile_pair(&self.table, self.who(a), self.who(b))
    }
    pub fn table(&self) -> &crate::alliance::Alliances {
        &self.table
    }
    /// Whether `a`'s line of fire to `end` is held for a friendly ship or scenery (line_of_fire.rs); `target` is exempt from the scenery test.
    pub fn line_blocked(
        &self,
        a: Entity,
        end: Vec3,
        target: Entity,
        ships: &Query<(Entity, &Transform, &Ship)>,
        scenery: &Query<(Entity, &crate::collision::Obstacle, Option<&Visibility>, Has<crate::combat::Asteroid>), (Without<Ship>, Without<crate::combat::GunPart>)>,
    ) -> bool {
        let Ok((_, tf, ship)) = ships.get(a) else { return false };
        let class = &self.lib.classes[ship.class];
        let friends = ships.iter().filter(|o| o.0 != a).filter_map(|(e, otf, os)| {
            let oc = &self.lib.classes[os.class];
            let friendly = class.is_lifeboat || oc.is_lifeboat || !hostile_pair(&self.table, self.who(a), self.who(e));
            friendly.then(|| (otf.transform_point(oc.sphere.0), oc.sphere.1))
        });
        crate::line_of_fire::friend_in_line(tf.translation, end, friends)
            || crate::line_of_fire::scenery_in_line(
                tf.translation,
                end,
                class.radius,
                scenery.iter().filter(|(_, _, v, _)| *v != Some(&Visibility::Hidden)).map(|(e, o, _, rock)| crate::line_of_fire::Scenery {
                    sphere: o.sphere(),
                    mesh: (!rock).then_some(o),
                    target: e == target,
                }),
            )
    }
    pub fn grappled(&self, a: Entity, b: Entity) -> bool {
        self.grapples.iter().any(|(_, g)| g.holds() && ((g.grappler == a && g.target == b) || (g.grappler == b && g.target == a)))
    }
    /// `e` is held in a link with another ship: a grapple whose hook has bitten, or a boarding fight, either end (the menu greys Tow).
    pub fn held(&self, e: Entity) -> bool {
        self.grapples.iter().any(|(_, g)| g.holds() && (g.grappler == e || g.target == e)) || self.fighters.iter().any(|(b, f)| b == e || f.target == e)
    }
    pub fn boarding(&self, boarder: Entity, target: Entity) -> bool {
        self.fighters.iter().any(|(e, f)| e == boarder && f.target == target)
    }
    /// Hostile, not already fighting, the target's Boardable flag on, and a grapple (ship) / in range (base). A base takes part only
    /// with a combat strength (its Setup Island's; docs/re/boarding.md §1).
    pub fn can_board(&self, boarder: Entity, target: Entity) -> bool {
        let (Ok((bb, _)), Ok((tb, t))) = (self.bodies.get(boarder), self.bodies.get(target)) else { return false };
        let alive = |e: Entity| self.ships.get(e).is_ok_and(|s| !s.1.destroyed);
        t.on && !(t.strength.base && t.strength.full <= 0)
            && boarder != target
            && alive(boarder)
            && (tb.1.is_none() || alive(target))
            && !self.boarding(boarder, target)
            && self.hostile(boarder, target)
            && if tb.1.is_some() { self.grappled(boarder, target) } else { in_range(&self.lib, &bb, &tb, &t.points) }
    }
    /// The ship has a harpoon (a live gun section) and fewer live grapples (flying or bitten) than its limit.
    pub fn can_grapple(&self, e: Entity) -> bool {
        self.ships.get(e).is_ok_and(|(s, h, guns)| {
            !h.destroyed && has_harpoon(&self.lib, s, h, guns) && self.grapples.iter().filter(|(_, g)| g.grappler == e).count() < grapple_limit(&self.lib, s, h, guns)
        })
    }
    pub fn grappling(&self, grappler: Entity, target: Entity) -> bool {
        self.grapples.iter().any(|(_, g)| g.grappler == grappler && g.target == target)
    }
    /// Not retail: the crew of `e` left it (`OP Abandon Ship`).
    pub fn abandoned(&self, e: Entity) -> bool {
        self.abandoned.contains(e)
    }
    /// `e` is a live ship (a base or a destroyed hull has nothing to grapple).
    pub fn live_ship(&self, e: Entity) -> bool {
        self.ships.get(e).is_ok_and(|s| !s.1.destroyed)
    }
}

const CREW_LINES: [(&str, &[&str]); 11] = [
    ("boarding_party", &["hmfirstmate02", "hmfirstmate02b"]),
    ("landing_party", &["hmfirstmate16", "hmfirstmate16b"]),
    ("repell_boarders", &["hmfirstmate01", "hmfirstmate01b"]),
    ("own_ship_boarded", &["hmfirstmate23"]),
    ("enemy_ship_conquered", &["hmfirstmate19"]),
    ("enemy_base_conquered", &["hmfirstmate18"]),
    ("own_ship_conquered", &["hmfirstmate22"]),
    ("allied_base_conquered", &["hmfirstmate21"]),
    ("boarding_repelled", &["hmfirstmate27", "hmfirstmate27b"]),
    ("retreat", &["hmfirstmate20", "hmfirstmate20b"]),
    ("grappled", &["hmfirstmate24"]),
];
/// PROVISIONAL: the Navy human-male first mate speaks (as the helmsman does), the event picked by meaning rather than the original's id;
/// `r` (0..1) picks between a line's variants.
/// Plays a crew line on this machine. `r` picks among the line's takes and comes from a cosmetic generator (`Local<Rng>`), never the
/// battle one: the original's speech dispatch draws from its front-end generator, and each machine speaks for its own ship (#699).
pub(super) fn say(commands: &mut Commands, assets: Option<&AssetServer>, event: &str, r: f32) {
    let (Some(assets), Some((_, files))) = (assets, CREW_LINES.iter().find(|l| l.0 == event)) else { return };
    commands.spawn((
        AudioPlayer::new(assets.load(format!("voice/{}.ogg", files[(r * files.len() as f32) as usize % files.len()]))),
        PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(crate::menu::volume(crate::menu::Setting::Dialogue))),
    ));
}

fn end_fight(commands: &mut Commands, e: Entity, fx: &[Entity]) {
    for f in fx {
        if let Ok(mut c) = commands.get_entity(*f) {
            c.despawn();
        }
    }
    commands.entity(e).remove::<Boarding>();
}

pub(super) fn handle_messages(
    mut msgs: MessageReader<BoardMsg>,
    mut commands: Commands,
    assets: Option<Res<AssetServer>>,
    mut rng: ResMut<SimRng>,
    mut voice: Local<crate::combat::Rng>,
    boarders: Boarders,
    local: Query<Entity, With<PlayerShip>>,
) {
    let me = local.single().ok();
    for m in msgs.read() {
        match *m {
            BoardMsg::Board { boarder: b, target } => {
                if !boarders.can_board(b, target) {
                    continue;
                }
                let (Ok((_, bt)), Ok((_, tt))) = (boarders.bodies.get(b), boarders.bodies.get(target)) else { continue };
                let tick = interval(&bt.strength, &tt.strength, rng.f());
                info!("boarding: {b} boards {target} (attack {} against defend {}, a casualty every {tick:.2}s)", bt.strength.attack, tt.strength.defend);
                commands.entity(b).insert(Boarding { target, interval: tick, since: 0.0, live: false, fx: vec![] });
            }
            BoardMsg::Unboard { boarder: b } => {
                if let Some((_, f)) = boarders.fighters.iter().find(|(e, _)| *e == b) {
                    end_fight(&mut commands, b, &f.fx);
                    if Some(b) == me {
                        say(&mut commands, assets.as_deref(), "retreat", voice.f());
                    }
                }
            }
            BoardMsg::Grapple { grappler: g, target } => {
                if g != target && boarders.can_grapple(g) && !boarders.grappling(g, target) && boarders.hostile(g, target) && boarders.ships.contains(target) {
                    commands.entity(g).insert(GrappleOrder(target));
                }
            }
            BoardMsg::Ungrapple { grappler: g } => {
                commands.entity(g).remove::<GrappleOrder>();
                for (h, _) in boarders.grapples.iter().filter(|(_, gr)| gr.grappler == g) {
                    commands.entity(h).despawn();
                }
                // A fight needs the grapple: it ends with it.
                for (e, f) in boarders.fighters.iter().filter(|(e, f)| (*e == g || f.target == g) && boarders.bodies.get(f.target).is_ok_and(|b| b.0.1.is_some())) {
                    end_fight(&mut commands, e, &f.fx);
                }
            }
            BoardMsg::Boardable(..) => {}
            BoardMsg::Order { boarder, target } => order::begin(&mut commands, &boarders, boarder, target),
        }
    }
}

pub(super) fn set_flags(mut msgs: MessageReader<BoardMsg>, mut flags: Query<&mut Boardable>) {
    for m in msgs.read() {
        if let BoardMsg::Boardable(e, on) = *m
            && let Ok(mut b) = flags.get_mut(e)
        {
            b.on = on;
        }
    }
}

/// A chance per tick (0.033 s) turned into one for a frame of `dt` seconds.
pub(super) fn per_tick(chance: f32, dt: f32) -> f32 {
    1.0 - ops::powf(1.0 - chance, dt / crate::TICK_SECS)
}

/// Runs the casualties of every fight and ends those whose conditions lapsed.
pub(super) fn fights(
    mut commands: Commands,
    time: Res<Time>,
    lib: Res<Library>,
    (mut rng, mut voice): (ResMut<SimRng>, Local<crate::combat::Rng>),
    assets: Option<Res<AssetServer>>,
    fxl: Option<Res<FxLib>>,
    mut sfx: MessageWriter<Sfx>,
    (players, members, table): (Option<Res<crate::commands::Players>>, Query<&crate::ship::FleetMember>, crate::alliance::Hostility),
    mut settled: MessageWriter<Settled>,
    mut fighters: Query<(Entity, &mut Boarding)>,
    grapples: Query<(Entity, &Grapple)>,
    local: Query<Entity, With<PlayerShip>>,
    mut things: Query<(&Transform, Option<&Ship>, Option<&Drift>, &mut Boardable, Option<&Health>, Option<&MissionShip>, Option<&MissionBase>, Option<&crate::combat::BaseSide>)>,
    spawn_order: Query<&crate::scenario::SpawnIndex>,
) {
    // `me` is the local player's ship, for the crew's lines only (cosmetic, `voice`).
    let (dt, me) = (time.delta_secs(), local.single().ok());
    // In the boarders' spawn order: every fight draws its casualty coin from the shared `SimRng`, and two fights at once must draw in
    // the same order on every run, not in query order (#369).
    let order = crate::scenario::in_spawn_order(&spawn_order, fighters.iter().map(|(e, _)| e), |e| *e);
    let mut walk = fighters.iter_many_mut(&order);
    while let Some(item) = walk.fetch_next() {
        let Ok((b, mut f)) = item else { continue };
        let t = f.target;
        let Ok([mut bi, mut ti]) = things.get_many_mut([b, t]) else {
            end_fight(&mut commands, b, &f.fx);
            continue;
        };
        let alive = |h: Option<&Health>| h.is_none_or(|h| !h.destroyed);
        let hostile = hostile_pair(&table, thing_side(&table, bi.1, bi.6, bi.7), thing_side(&table, ti.1, ti.6, ti.7));
        let near = in_range(&lib, &(bi.0, bi.1, bi.2), &(ti.0, ti.1, ti.2), &ti.3.points);
        // The original drops a fight only on alliance or the range test, and never looks at the grapple: a fight whose crews have met
        // goes on after the line is lost. PROVISIONAL (the remake's wait below): a fight still waiting for the hulls to close is given
        // up when no grapple holds the pair any more, since nothing would bring them together.
        let held = ti.1.is_none() || grapples.iter().any(|(_, g)| g.holds() && ((g.grappler == b && g.target == t) || (g.grappler == t && g.target == b)));
        if !alive(bi.4) || !alive(ti.4) || !hostile || (f.live && !near) || (!f.live && !held) {
            let (surface, rel) =
                (bi.0.translation.distance(ti.0.translation) - radius(&lib, bi.1) - radius(&lib, ti.1), (velocity(&(bi.0, bi.1, bi.2)) - velocity(&(ti.0, ti.1, ti.2))).length());
            info!("boarding: {b} breaks off {t} (hostile {hostile}, met {}, grappled {held}, surface {surface:.1}, relative speed {rel:.1})", f.live);
            end_fight(&mut commands, b, &f.fx);
            if Some(b) == me {
                say(&mut commands, assets.as_deref(), "retreat", voice.f());
            }
            continue;
        }
        // PROVISIONAL: the order to board a grappled ship waits for the winch to close the hulls instead of failing at once.
        if !near {
            continue;
        }
        if !f.live {
            // The crews meet: the fight effect plays on every boarding point of the target, and the first mates speak.
            f.live = true;
            f.fx = fxl.as_ref().map_or(vec![], |fxl| {
                ti.3.points
                    .iter()
                    .filter_map(|p| {
                        let local = Transform::from_translation(*p);
                        crate::fx::spawn(&mut commands, fxl, "Boarding_Fight", Some(t), local, *ti.0 * local, false)
                    })
                    .collect()
            });
            sfx.write(Sfx { name: "Ship_Boarding_Party".into(), at: Some(bi.0.translation), vol: 1.0, max: 600.0 });
            let line = if Some(b) == me {
                Some(if ti.1.is_some() { "boarding_party" } else { "landing_party" })
            } else if Some(t) == me {
                Some("repell_boarders")
            } else if ti.1.is_some() && local_owns(players.as_deref(), ti.5, members.get(t).ok()) {
                Some("own_ship_boarded")
            } else {
                None
            };
            if let Some(line) = line {
                say(&mut commands, assets.as_deref(), line, voice.f());
            }
        }
        f.since += dt;
        if f.since < f.interval {
            continue;
        }
        f.since = 0.0;
        if casualty(&mut bi.3.strength, &mut ti.3.strength, rng.f() >= 0.5) {
            let outcome = settle(&mut bi.3.strength, &mut ti.3.strength);
            info!("boarding: {b} against {t}: {outcome:?} (attack {} / defend {} left)", bi.3.strength.attack, ti.3.strength.defend);
            end_fight(&mut commands, b, &f.fx);
            settled.write(Settled { boarder: b, target: t, outcome });
        }
    }
}

/// The consequences of a finished fight: a won fight captures the target (new owner, stopped, crewed afresh by the captor's skill, a base
/// back at full strength; the grapple is released), the rules get a capture, and the player's crew speaks.
pub(super) fn settled(
    mut msgs: MessageReader<Settled>,
    mut commands: Commands,
    assets: Option<Res<AssetServer>>,
    mut voice: Local<crate::combat::Rng>,
    mut sfx: MessageWriter<Sfx>,
    mut captured: MessageWriter<Captured>,
    mut things: Query<(Option<&mut Ship>, Option<&mut MissionShip>, Option<&mut MissionBase>, &mut Boardable, Option<&mut crate::combat::BaseFlag>)>,
    (members, spawn_order, players): (Query<&crate::ship::FleetMember>, Query<&crate::scenario::SpawnIndex>, Option<Res<crate::commands::Players>>),
    grapples: Query<(Entity, &Grapple)>,
    mut tows: Option<ResMut<crate::docking::Tows>>,
) {
    for s in msgs.read() {
        let Ok([(bship, bms, _, bflag, _), (tship, tms, tbase, mut tflag, tbanner)]) = things.get_many_mut([s.boarder, s.target]) else { continue };
        let side_of = |ship: &Option<Mut<Ship>>| ship.as_ref().map(|x| x.side);
        // The crew speaks only for the local player's ships (#719): its boarder won or lost, or its ship (or, PROVISIONAL, a base it was
        // not boarding) was the target.
        let mine = |ms: &Option<Mut<MissionShip>>, e: Entity| local_owns(players.as_deref(), ms.as_deref(), members.get(e).ok());
        let ours = bship.is_some() && mine(&bms, s.boarder);
        let (theirs, is_ship) = (if tship.is_some() { mine(&tms, s.target) } else { !ours && bship.is_some() }, tship.is_some());
        let r = voice.f();
        match s.outcome {
            Outcome::Won => {
                let owner = |ms: &Option<Mut<MissionShip>>, mb: &Option<Mut<MissionBase>>, ship: &Option<Mut<Ship>>| -> crate::names::Owner {
                    ms.as_ref()
                        .map(|m| m.owner.clone())
                        .or_else(|| mb.as_ref().map(|m| m.owner.as_str().into()))
                        .unwrap_or_else(|| if side_of(ship) == Some(Side::Player) { "Player".into() } else { "Enemy".into() })
                };
                // A captor or a captured ship without a rules name (a skirmish fleet without a map script) goes by its fleet's owner.
                let by = members.get(s.boarder).ok().filter(|_| bms.is_none()).map_or_else(|| owner(&bms, &None, &bship), |m| m.0.clone());
                let victim = members.get(s.target).ok().filter(|_| tms.is_none() && tbase.is_none()).map_or_else(|| owner(&tms, &tbase, &tship), |m| m.0.clone());
                info!("boarding: {} captured {}", by, victim);
                captured.write(Captured { by: by.clone(), victim: victim.to_string(), unit: s.target, boarder: s.boarder });
                if let Some(mut m) = tms {
                    m.owner = by.clone();
                    m.ordered = None;
                    m.attack.clear();
                }
                // A base changes owner, and so sides, guns included; a capture also repaints its flag.
                if let Some(mut b) = tbase {
                    b.owner = by.to_string();
                }
                if let Some(mut banner) = tbanner {
                    banner.shows = by.to_string();
                }
                if let (Ok(member), true) = (members.get(s.boarder), is_ship) {
                    let mut member = member.clone();
                    // Behind the fleet's own ships in roster order, captured ships among themselves in creation order.
                    member.1 = (1 << 32) + crate::scenario::SpawnIndex::of(&spawn_order, s.target).0 as usize;
                    commands.entity(s.target).insert((member, crate::ship::FleetPilot::default()));
                }
                if let Some(mut sh) = tship {
                    sh.halt();
                    if let Some(side) = side_of(&bship) {
                        sh.side = side;
                    }
                }
                tflag.strength = if is_ship { Strength::ship(tflag.counts, bflag.skill.member()) } else { Strength::base(tflag.strength.full) };
                for (h, _) in grapples.iter().filter(|(_, g)| g.grappler == s.boarder || g.grappler == s.target) {
                    commands.entity(h).despawn();
                }
                // The captor's tow links go with the grapple.
                if let Some(t) = tows.as_mut() {
                    t.drop_of(s.boarder);
                }
                if ours {
                    sfx.write(Sfx::ui("HUD_Options_Dock"));
                    say(&mut commands, assets.as_deref(), if is_ship { "enemy_ship_conquered" } else { "enemy_base_conquered" }, r);
                } else if theirs {
                    say(&mut commands, assets.as_deref(), if is_ship { "own_ship_conquered" } else { "allied_base_conquered" }, r);
                }
            }
            Outcome::Lost if ours => say(&mut commands, assets.as_deref(), "retreat", r),
            Outcome::Lost if theirs => say(&mut commands, assets.as_deref(), "boarding_repelled", r),
            _ => {}
        }
    }
}

/// Whether a ship belongs to the player this machine plays: its mission owner, else its fleet's, is `Players.local`'s. The boarding
/// crew lines are spoken only for the local player's ships (#719); cosmetic, nothing in the simulation reads it. Without a players table
/// (unit tests) nobody's.
fn local_owns(players: Option<&crate::commands::Players>, ms: Option<&MissionShip>, member: Option<&crate::ship::FleetMember>) -> bool {
    let Some(local) = players.and_then(|p| p.list.get(&p.local)) else { return false };
    ms.map(|m| &m.owner).or(member.map(|m| &m.0)) == Some(&local.owner)
}

#[cfg(test)]
mod local_owner_tests {
    use super::*;

    /// #719: only the local player's ships speak; with two humans, the other human's ship is silent here, and without a players table
    /// nobody's ship speaks.
    #[test]
    fn the_crew_speaks_only_for_the_local_players_ships() {
        use crate::commands::{Player, PlayerId, Players};
        let human = |owner: &str, side| Player { owner: owner.into(), side, human: true };
        let mut players = Players { list: [(PlayerId(0), human("A", Side::Player)), (PlayerId(1), human("B", Side(1)))].into(), local: PlayerId(1), ..Default::default() };
        let member = |o: &str| crate::ship::FleetMember(o.into(), 0);
        assert!(local_owns(Some(&players), None, Some(&member("B"))) && !local_owns(Some(&players), None, Some(&member("A"))));
        players.local = PlayerId(0);
        assert!(local_owns(Some(&players), None, Some(&member("A"))));
        assert!(!local_owns(None, None, Some(&member("A"))), "no table: nobody's");
        assert!(!local_owns(Some(&players), None, None), "a ship of no player");
    }
}
