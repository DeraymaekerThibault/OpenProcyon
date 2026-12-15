//! Boarding and grappling (docs/re/boarding.md): crew strengths, the grapple link, the boarding fight and capture.
//! A ship boards a hostile ship only while grappled to it (harpoon), a base only while beside one of its boarding points and slow;
//! the fight then runs as in the original: one casualty per interval, a coin flip for who takes it, until a side's
//! strength is gone. The winner captures: the loser's owner changes (mission rules count it) and the grapple is released.
//! PROVISIONAL: crew skill (generic crew combat ability, no leader bonus, no per-man crews), the harpoon's aim (led like a gunner's
//! shot, no spread) and what a miss does to its rope (it goes with the shell), the winch that pulls grappled hulls together, AI boarding of boardable
//! bases (the original has no AI path to the command), first-mate lines picked by meaning, and the boarding status bar placement.
use crate::Nearest;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use serde_json::Value;
use std::sync::OnceLock;

use crate::audio::Sfx;
use crate::campaign::{MissionBase, MissionShip};
use crate::collision::Drift;
use crate::combat::{Health, Library, SimRng};
use crate::data::conv;
use crate::fx::FxLib;
use crate::rules::BattleScript;
use crate::{PlayerShip, Ship, Side, assets_dir};

mod ai;
mod fight;
mod grapple;
mod odds;
mod order;
use ai::ai_boarding;
pub use fight::Boarders;
use fight::{fights, handle_messages, per_tick, say, set_flags, settled};
pub use grapple::Ropes;
#[cfg(test)]
pub(crate) use grapple::fires_harpoon;
use grapple::{
    Body, cancel_grapple_order, fire_hook, grapple_limit, grapple_orders, harpoon_bears, has_harpoon, hook_flight, in_range, radius, ropes, velocity, winch_pull, winch_upkeep,
};
use odds::points;
pub use odds::{Outcome, Skill, Strength, casualty, counts, interval, register, settle};
use order::board_orders;
/// A ship or base that can be boarded. `on` is the target's Boardable flag (WOT 'Boardable' / 'Set Group/Unit Boardable').
#[derive(Component, Clone, Debug)]
pub struct Boardable {
    pub on: bool,
    pub strength: Strength,
    pub skill: Skill,
    counts: [u32; 8],
    points: Vec<Vec3>,
}
impl Boardable {
    pub fn ship(entity: &str, skill: Skill, on: bool) -> Self {
        let counts = counts(entity);
        Self { on, strength: Strength::ship(counts, skill.member()), skill, counts, points: points(entity) }
    }
    fn replace_strength(&mut self, mut strength: Strength) {
        let losses = (self.strength.full - self.strength.defend).max(0);
        strength.defend = (strength.defend - losses).max(0);
        strength.normalise();
        self.strength = strength;
    }

    pub fn reset_crew(&mut self) {
        self.replace_strength(Strength::ship(self.counts, self.skill.member()));
    }

    /// Named crew replace generic hands; `bonus` (`crew_arms::leadership_bonus`) lifts every slot but the captain's and first mate's.
    pub fn apply_posts(&mut self, posts: &crate::crew_arms::CrewPosts, bonus: f32) {
        let mut totals = [0.0; 8];
        for (role, total) in totals.iter_mut().enumerate() {
            let b = if matches!(role, 1 | 2) { 0.0 } else { bonus };
            let members = posts.combat(role, self.skill.member());
            let hands = self.counts[role].saturating_sub(members.len() as u32) as f32;
            *total = members.iter().map(|v| (v + b).min(1.0)).sum::<f32>() + hands * (self.skill.member() + b).min(1.0);
        }
        let fighters = (totals[6] * 10.0).round() as i32;
        let crew = (totals.iter().enumerate().filter(|(i, _)| *i != 6).map(|(_, v)| v).sum::<f32>() * 10.0).round() as i32;
        self.replace_strength(Strength { fighters, crew, attack: crew / 2 + fighters, defend: crew + fighters, full: crew + fighters, base: false });
    }

    pub fn base(entity: &str, combat: i32, on: bool) -> Self {
        Self { on, strength: Strength::base(combat), skill: Skill::Average, counts: [0; 8], points: points(entity) }
    }
}

/// The boarding fight this ship (the boarder) is in. One a player or a rule ordered is the routine of the ship's board order
/// (`helm::Order::Board`, pushed when this is inserted, ended when it goes); a new order leaves the fight running (Stop does,
/// docs/re/docking-and-orders.md). A computer captain's own fight comes with no order (docs/re/boarding.md §5).
#[derive(Component)]
#[component(on_insert = fight_started, on_discard = fight_ended)]
pub struct Boarding {
    target: Entity,
    /// A player's or a rule's board order started it (`BoardMsg::Board`), not the computer's grapple-and-board (`BoardMsg::Engage`).
    ordered: bool,
    interval: f32,
    since: f32,
    /// False while the order waits for the grapple to bring the hulls into range; once in range, leaving it ends the fight.
    live: bool,
    fx: Vec<Entity>,
}
impl Boarding {
    pub fn target(&self) -> Entity {
        self.target
    }
    /// The hulls are in range and the crews are fighting.
    pub fn live(&self) -> bool {
        self.live
    }
}

fn fight_started(mut world: bevy::ecs::world::DeferredWorld, ctx: bevy::ecs::lifecycle::HookContext) {
    let Some(target) = world.get::<Boarding>(ctx.entity).filter(|b| b.ordered).map(|b| b.target) else { return };
    crate::helm::routine_started(&mut world, ctx.entity, crate::helm::Order::Board(target));
}
fn fight_ended(mut world: bevy::ecs::world::DeferredWorld, ctx: bevy::ecs::lifecycle::HookContext) {
    let Some(target) = world.get::<Boarding>(ctx.entity).map(|b| b.target) else { return };
    crate::helm::routine_ended(&mut world, ctx.entity, &crate::helm::Order::Board(target));
}

/// What a boarding status bar shows: the friendly side's share of the two strengths still standing (the boarder's attack, the
/// target's defend).
pub fn friendly_share(boarder: &Strength, target: &Strength, target_friendly: bool) -> f32 {
    let (a, d) = (boarder.attack.max(0) as f32, target.defend.max(0) as f32);
    let (mine, theirs) = if target_friendly { (d, a) } else { (a, d) };
    if mine + theirs > 0.0 { mine / (mine + theirs) } else { 0.5 }
}
/// A grappling harpoon in flight (`bite` None; its shell carries `combat::Tether` of this entity) or the grapple it became: `grappler`
/// holds `target`. Each grapple is its own entity, so a ship with several harpoon banks can hold several (up to `grapple_limit`), at
/// most one on a given target.
#[derive(Component)]
pub struct Grapple {
    grappler: Entity,
    target: Entity,
    /// Where the harpoon bit, in the target's frame; None while it flies.
    bite: Option<Vec3>,
    /// The firing gun's mount point in the grappler's frame: the rope's near end.
    muzzle: Vec3,
    /// Seconds since the harpoon was fired, and whether its shell has been seen in flight (`hook_flight`).
    aloft: f32,
    seen: bool,
    /// Centre distance when the hook bit (0 until then).
    span: f32,
    /// Rope length: the distance at the hit, shortened while a boarding reels (0 until the hook bit).
    length: f32,
    /// Per end (grappler, target): the hull axis the other ship lay along when the hook bit, pointing toward it.
    sides: [Vec3; 2],
    /// The boarding mark: set once a fight is registered on the pair, and kept when that fight is dropped, so the line goes on
    /// reeling the hulls in (docs/re/boarding.md §5).
    reeling: bool,
}
impl Grapple {
    fn fired(grappler: Entity, target: Entity, muzzle: Vec3) -> Self {
        Grapple { grappler, target, bite: None, muzzle, aloft: 0.0, seen: false, span: 0.0, length: 0.0, sides: [Vec3::ZERO; 2], reeling: false }
    }
    /// A grapple whose harpoon already bit at `at` (target frame).
    #[cfg(test)]
    fn bitten(grappler: Entity, target: Entity, at: Vec3) -> Self {
        Grapple { bite: Some(at), ..Self::fired(grappler, target, Vec3::ZERO) }
    }
    /// The harpoon bit: the two ships are linked.
    fn holds(&self) -> bool {
        self.bite.is_some()
    }
}

/// The hull axis (local bow-stern or beam, signed) closest to the direction toward `other`: "grappled on the front" or "on the side".
/// The sign is + only when the partner lies strictly on the axis's + side; on the dividing plane it is - (docs/re/boarding.md §5).
fn side_of(tf: &Transform, other: Vec3) -> Vec3 {
    let d = tf.rotation.inverse() * (other - tf.translation);
    let sign = |v: f32| if v > 0.0 { 1.0 } else { -1.0 };
    if d.z.abs() >= d.x.abs() { Vec3::Z * sign(d.z) } else { Vec3::X * sign(d.x) }
}
/// Whether the partner at `other` now lies strictly on the other side of the hull axis `side` recorded at the bite: lying exactly on
/// the dividing plane never breaks the line.
fn crossed(tf: &Transform, other: Vec3, side: Vec3) -> bool {
    (tf.rotation * side).dot(other - tf.translation) < 0.0
}
/// The Grapple order: steer for `target` until it is inside harpoon range, then fire. The routine of the ship's grapple order
/// (`helm::Order::Grapple`, pushed when this is inserted, ended when it goes); a new order ends it (`grapple::grapple_orders`).
#[derive(Component)]
#[component(on_insert = grapple_started, on_discard = grapple_ended)]
pub struct GrappleOrder(pub(crate) Entity);

fn grapple_started(mut world: bevy::ecs::world::DeferredWorld, ctx: bevy::ecs::lifecycle::HookContext) {
    let Some(target) = world.get::<GrappleOrder>(ctx.entity).map(|g| g.0) else { return };
    crate::helm::routine_started(&mut world, ctx.entity, crate::helm::Order::Grapple(target));
}
fn grapple_ended(mut world: bevy::ecs::world::DeferredWorld, ctx: bevy::ecs::lifecycle::HookContext) {
    let Some(target) = world.get::<GrappleOrder>(ctx.entity).map(|g| g.0) else { return };
    crate::helm::routine_ended(&mut world, ctx.entity, &crate::helm::Order::Grapple(target));
}

#[derive(Message, Debug)]
pub enum BoardMsg {
    /// Every order names its ship: the original has no "the player's ship" default (#699). A board order (`helm::Order::Board`).
    Board {
        boarder: Entity,
        target: Entity,
    },
    /// The computer's grapple-and-board starts a fight as `Board` does, with no order (`ai::ai_boarding`).
    Engage {
        boarder: Entity,
        target: Entity,
    },
    Unboard {
        boarder: Entity,
    },
    Grapple {
        grappler: Entity,
        target: Entity,
    },
    Ungrapple {
        grappler: Entity,
    },
    /// 'Set Group/Unit Boardable'.
    Boardable(Entity, bool),
    /// Not retail: the mission rule `OP Board Ship`. The boarder takes the order a player gives by hand, a grapple and then the
    /// boarding once the hook has bitten (`order::board_orders`); a boarder with no harpoon, or a target it is not hostile to, only logs.
    Order {
        boarder: Entity,
        target: Entity,
    },
}
/// A capture by boarding (the two owners' player names, `alliance::Alliances::owner`). The rules read `by` and `unit` for 'Team has
/// captured' and the group rule; no boarding feeds 'Player Vs Player capture count', the lifeboat tally (#941).
#[derive(Message)]
pub struct Captured {
    pub by: crate::names::Owner,
    pub victim: String,
    pub unit: Entity,
    /// The ship whose crew won the fight (the summary credits its row; a captured ship takes its cloth, `flag::recloth`).
    pub boarder: Entity,
}
#[derive(Message)]
struct Settled {
    boarder: Entity,
    target: Entity,
    outcome: Outcome,
}

/// What the player's ship can do to each ship right now, for the options menu (refreshed every frame).
#[derive(Resource, Default)]
pub struct BoardStatus {
    can_grapple: bool,
    /// Per ship: (the player is boarding it, the player may board it, the player holds a grapple on it).
    targets: std::collections::HashMap<Entity, (bool, bool, bool)>,
}
impl BoardStatus {
    /// The Board slot: (shows stop, enabled). Stop is always enabled.
    pub fn board(&self, target: Entity) -> (bool, bool) {
        self.targets.get(&target).map_or((false, false), |s| if s.0 { (true, true) } else { (false, s.1) })
    }
    /// The Grapple slot: (shows stop, enabled).
    pub fn grapple(&self, target: Entity) -> (bool, bool) {
        self.targets.get(&target).map_or((false, false), |s| if s.2 { (true, true) } else { (false, self.can_grapple) })
    }
}
/// The boarding menu's state for the local player's ship (view).
fn status(boarders: Boarders, mut st: ResMut<BoardStatus>, ships: Query<Entity, With<Ship>>, player: Query<Entity, With<PlayerShip>>) {
    st.targets.clear();
    let Ok(me) = player.single() else { return };
    st.can_grapple = boarders.can_grapple(me);
    for e in ships.iter().filter(|e| *e != me) {
        st.targets.insert(e, (boarders.boarding(me, e), boarders.can_board(me, e), boarders.grappling(me, e)));
    }
}

pub fn plugin(app: &mut App) {
    // Backspace's grapple cancel is an order (`commands::Kind::DropGrapple`).
    app.add_message::<BoardMsg>()
        .init_resource::<crate::commands::Outbox>()
        .add_message::<Captured>()
        .add_message::<Settled>()
        .init_resource::<BoardStatus>()
        .init_resource::<Ropes>()
        // Orders only record an order (step 3); fights and the rope's break and reel test are the mission tick (6); the rope's pull is the
        // link keeper (7.1); the computer's decision to board runs after collision (8).
        .add_systems(FixedUpdate, (handle_messages, set_flags, grapple_orders, board_orders).chain().in_set(crate::battle::Step::Orders).in_set(crate::battle::BattleActive))
        .add_systems(FixedUpdate, (hook_flight, winch_upkeep, fights, settled).chain().in_set(crate::BattleSet::MissionTick).in_set(crate::battle::BattleActive))
        .add_systems(FixedUpdate, winch_pull.in_set(crate::battle::Step::Links).after(crate::docking::docked_hold).in_set(crate::battle::BattleActive))
        .add_systems(FixedUpdate, ai_boarding.in_set(crate::battle::Step::AlwaysOn).in_set(crate::battle::BattleActive))
        .add_systems(Update, (dev_board, cancel_grapple_order, status, ropes).chain().before(crate::input).in_set(crate::battle::BattleActive));
}

/// Whether two objects (none for a thing that is neither a ship nor a base) are hostile by the relation test.
fn hostile_pair(table: &crate::alliance::Alliances, a: Option<crate::alliance::Party>, b: Option<crate::alliance::Party>) -> bool {
    a.zip(b).is_some_and(|(a, b)| table.hostile(a, b))
}
/// A ship (its owner, and whether it is a lifeboat), else a base, as the relation test sees it.
fn thing_party(lib: &Library, ship: Option<&Ship>, base: Option<&MissionBase>) -> Option<crate::alliance::Party> {
    ship.map(|s| crate::alliance::Party::ship(s, lib)).or_else(|| base.map(|b| b.side.into()))
}
/// The owner of a ship, else of a base.
fn thing_side(ship: Option<&Ship>, base: Option<&MissionBase>) -> Option<Side> {
    ship.map(|s| s.side).or_else(|| base.map(|b| b.side))
}

/// Dev hook `--script board`: the player grapples the nearest enemy and boards it as soon as the menu would allow (smoke test, screenshots).
fn dev_board(
    cfg: Res<crate::Config>,
    status: Res<BoardStatus>,
    mut msg: MessageWriter<BoardMsg>,
    mut step: Local<u8>,
    me: Query<(Entity, &Transform), With<PlayerShip>>,
    foes: Query<(Entity, &Transform, &Ship), Without<crate::lifeboats::Lifeboat>>,
) {
    if cfg.script != Some(crate::smoke::Script::Board) || cfg.frame < 5 {
        return;
    }
    let Ok((e, me)) = me.single() else { return };
    let Some((foe, ..)) = foes.iter().filter(|f| f.2.side != Side::Player).nearest_to(me.translation, |a| a.1.translation) else {
        return;
    };
    match *step {
        0 => {
            msg.write(BoardMsg::Grapple { grappler: e, target: foe });
            *step = 1;
        }
        1 if status.board(foe).1 => {
            msg.write(BoardMsg::Board { boarder: e, target: foe });
            *step = 2;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
