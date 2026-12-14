//! Read-only ship status derived from guns and sections (HUD banks, icons, damage speed/turn penalties).
use super::*;

/// Retail: loss = destroyed / total sections carrying the flag, capped at 0.9; the ship's physics multiplies
/// max speed and thrust by (1 - loss) for vitalToMaxVelocity and the rudder torque by (1 - loss) for vitalToManeuverability.
pub fn loss(c: &Class, h: &Health, flag: fn(&Section) -> bool) -> f32 {
    let total = c.sections.iter().filter(|s| flag(s)).count();
    if total == 0 {
        return 0.0;
    }
    let lost = c.sections.iter().zip(&h.sections).filter(|(s, hp)| flag(s) && **hp <= 0.0).count();
    (lost as f32 / total as f32).min(0.9)
}

/// One energy net on a ship (docs/re/sound.md "Energy nets"): seconds left, the share of speed it dissipates, and the cloth section it
/// lies on (the nearest to the hit, `shells::net_section`). The net lasts only while that section has hit points (#781).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Net {
    pub left: f32,
    pub dissipated: f32,
    pub section: usize,
}

/// Energy nets holding a ship.
#[derive(Component, Default)]
pub struct Netted(pub Vec<Net>);

/// Speed factor of the active nets: they stack multiplicatively.
pub fn net_factor(nets: &[Net]) -> f32 {
    nets.iter().map(|n| 1.0 - n.dissipated).product()
}

/// Steps the nets by `dt` and returns this tick's speed factor. A net ends when its time runs out, or once its sail is at 0 hit points
/// (`sections`: the ship's section hit points), so netting a destroyed sail slows the ship for one tick at most and shooting a netted
/// sail away frees the ship early (read from the original's code, unchecked in play). PROVISIONAL: that the destroyed-sail net still
/// counts for the tick it is removed in (the original's order inside a tick is not read).
pub fn step_nets(nets: &mut Vec<Net>, sections: &[f32], dt: f32) -> f32 {
    nets.iter_mut().for_each(|n| n.left -= dt);
    nets.retain(|n| n.left > 0.0);
    let factor = net_factor(nets);
    nets.retain(|n| sections.get(n.section).is_some_and(|hp| *hp > 0.0));
    factor
}

pub fn tick_nets(mut commands: Commands, time: Res<Time>, mut ships: Query<(Entity, &mut Netted, &mut Ship, &Health, Option<&crate::cloak::Cloak>)>) {
    for (e, mut nets, mut ship, health, cloak) in &mut ships {
        let factor = step_nets(&mut nets.0, &health.sections, time.delta_secs());
        ship.net = factor * cloak.map_or(1.0, |c| c.speed_factor()); // the cloak's slowing rides on the same multiplier
        if nets.0.is_empty() {
            commands.entity(e).remove::<Netted>();
        }
    }
}

pub fn speed_factor(c: &Class, h: &Health) -> f32 {
    1.0 - loss(c, h, |s| s.speed)
}

pub fn turn_factor(c: &Class, h: &Health) -> f32 {
    1.0 - loss(c, h, |s| s.turn)
}

pub fn is_indirect(lib: &Library, gun: &str) -> bool {
    lib.family(gun).is_indirect()
}

/// The lob weapons that have a targeting cursor; the discriminant indexes the cursor and marker art.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobKind {
    GravCharge = 0,
    NovaMortar = 1,
    StarMortar = 2,
}
impl LobKind {
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Lob weapon of a bullet (None: not a lob weapon with a targeting cursor).
pub fn lob_kind(bullet: GunFamily) -> Option<LobKind> {
    match bullet {
        GunFamily::GravCharge => Some(LobKind::GravCharge),
        GunFamily::NovaMortar => Some(LobKind::NovaMortar),
        GunFamily::StarMortar => Some(LobKind::StarMortar),
        _ => None,
    }
}

/// The armed lob bank's aim under the mouse (docs/re/gunnery.md "Lob targeting cursor"); None when not armed or no ground point.
#[derive(Resource, Default)]
pub struct LobAim(pub Option<LobAimed>);
#[derive(Clone, Copy, PartialEq)]
pub struct LobAimed {
    pub kind: LobKind,
    pub solution: bool,
    pub point: Vec3,
}
impl LobAimed {
    /// The hud.hdt cursor sprite (retail draws the plain move arrow for all six).
    pub fn cursor(&self) -> &'static str {
        const C: [[&str; 2]; 3] = [
            ["Cursor_PrimaryShip_SetLobTarget_GravCharge", "Cursor_PrimaryShip_SetLobTarget_GravCharge_HAS_NO_FIRING_SOLUTION"],
            ["Cursor_PrimaryShip_SetLobTarget_NovaMortar", "Cursor_PrimaryShip_SetLobTarget_NovaMortar_HAS_NO_FIRING_SOLUTION"],
            ["Cursor_PrimaryShip_SetLobTarget_StarMortar", "Cursor_PrimaryShip_SetLobTarget_StarMortar_HAS_NO_FIRING_SOLUTION"],
        ];
        C[self.kind.index()][!self.solution as usize]
    }
}

/// Firing solution for a lob bank: any live gun of the bank has the point within its maximum horizontal range and mount arc
/// (no minimum range, height, reload or line-of-sight test).
pub fn lob_solution(lib: &Library, class: &Class, health: &Health, guns: &GunStates, tf: &Transform, bank: usize, point: Vec3) -> bool {
    class.mounts.iter().enumerate().filter(|(_, m)| m.bank == bank && m.parent.is_none_or(|p| health.sections[p] > 0.0)).any(|(i, m)| {
        let offset = point - tf.transform_point(m.pos);
        let local = (tf.rotation * m.rot).inverse() * offset;
        Vec2::new(offset.x, offset.z).length() <= lib.guns[guns.gun(i)].range[2] && crate::geom::arc_covers(local, m.arc)
    })
}

/// Weapon-panel banks as (bank number, first mount); point-defence guns are not shown.
pub fn banks(lib: &Library, c: &Class) -> Vec<(usize, usize)> {
    panel_banks(c.mounts.iter().map(|m| (m.bank, lib.guns[&m.gun].point_defense)))
}

/// The weapon-panel banks of a ship whose mounts, in order, are `(bank, is point defence)`: each bank once, in the order of its first
/// mount that is not point defence, as (bank number, that mount's index). The one grouping the HUD ([`banks`]) and
/// `authoring::panel_banks` use.
pub fn panel_banks(mounts: impl IntoIterator<Item = (usize, bool)>) -> Vec<(usize, usize)> {
    let mut v: Vec<(usize, usize)> = vec![];
    for (i, (bank, point_defense)) in mounts.into_iter().enumerate() {
        if !point_defense && !v.iter().any(|b| b.0 == bank) {
            v.push((bank, i));
        }
    }
    v
}

/// The states of a bank's guns that still have their mount section.
fn live_guns<'a>(g: &'a GunStates, c: &'a Class, h: &'a Health, bank: usize) -> impl Iterator<Item = &'a GunState> {
    c.mounts.iter().zip(&g.0).filter(move |(m, _)| m.bank == bank && m.parent.is_none_or(|p| h.sections[p] > 0.0)).map(|(_, s)| s)
}

/// Panel frame of a bank; the discriminant indexes the frame art.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankState {
    /// Ready and in range.
    Ready = 0,
    Recharging = 1,
    Destroyed = 2,
    /// Ready, nothing in range.
    OutOfRange = 3,
}
impl BankState {
    pub fn index(self) -> usize {
        self as usize
    }
}

pub fn bank_state(g: &GunStates, c: &Class, h: &Health, bank: usize) -> BankState {
    let live: Vec<&GunState> = live_guns(g, c, h, bank).collect();
    if live.is_empty() {
        BankState::Destroyed
    } else if live.iter().any(|s| s.cooldown > 0.0) {
        BankState::Recharging
    } else if live.iter().any(|s| s.in_range) {
        BankState::Ready
    } else {
        BankState::OutOfRange
    }
}

/// Recharge progress of a bank for the panel's bar: 0 just fired .. 1 loaded (the slowest live gun decides; 0 when no gun is left).
pub fn bank_recharge(lib: &Library, g: &GunStates, c: &Class, h: &Health, bank: usize) -> f32 {
    live_guns(g, c, h, bank).map(|s| if s.cooldown <= 0.0 { 1.0 } else { 1.0 - s.cooldown / lib.guns[&s.gun].reload.max(0.01) }).reduce(f32::min).unwrap_or(0.0).clamp(0.0, 1.0)
}

/// HUD icon name for a gun definition name (e.g. Gun_CannonBall_Med -> WeaponBar_GunIcon_Cannon_Medium).
pub fn gun_icon(g: &str) -> String {
    let size = if g.contains("Heavy") {
        "Heavy"
    } else if g.contains("Light") {
        "Light"
    } else {
        "Medium"
    };
    let dual = if g.contains("Dual") { "Dual_" } else { "" };
    let kind = match g {
        _ if g.contains("Harpoon") => "Harpoon".into(),
        _ if g.contains("GravCharge") => "GravityCharge".into(),
        _ if g.contains("EnergyNet") => "EnergyNetLauncher".into(),
        _ if g.contains("Gattling") => "GattlingGun".into(),
        _ if g.contains("ArcturianFire") => "FireLauncher".into(),
        _ if g.contains("NovaMortar") => "NovaMortar".into(),
        _ if g.contains("StarMortar") => "StarMortar".into(),
        _ if g.contains("StarMine") => "StarMine".into(),
        _ if g.contains("Torpedo") => "Torpedo".into(),
        _ if g.contains("Lancer") => format!("Lancer_{dual}{size}"),
        _ if g.contains("Plasma") => format!("PlasmaGun_{dual}{size}"),
        _ if g.contains("Carronade") => format!("Carronaid_{}", if size == "Medium" { "Mediuam" } else { size }), // sic: retail typo
        _ => format!("Cannon_{size}"),
    };
    format!("WeaponBar_GunIcon_{kind}")
}

pub fn guns_ready(g: &GunStates, c: &Class, h: &Health) -> (usize, usize) {
    let live = c.mounts.iter().enumerate().filter(|(_, m)| m.parent.is_none_or(|p| h.sections[p] > 0.0)).map(|(i, _)| i);
    let (mut ready, mut total) = (0, 0);
    for i in live {
        total += 1;
        if g.0[i].cooldown <= 0.0 {
            ready += 1;
        }
    }
    (ready, total)
}

pub fn section_lines(c: &Class, h: &Health) -> String {
    c.sections.iter().zip(&h.sections).map(|(s, hp)| format!("{:<22} {:>3.0}/{:.0}\n", s.label, hp, s.hp)).collect()
}

#[cfg(test)]
mod net_tests {
    use super::{Net, net_factor, step_nets};

    fn net(left: f32, section: usize) -> Net {
        Net { left, dissipated: 0.55, section }
    }

    #[test]
    fn nets_stack_multiplicatively() {
        assert_eq!(net_factor(&[]), 1.0);
        assert!((net_factor(&[net(10.0, 0)]) - 0.45).abs() < 1e-6);
        assert!((net_factor(&[net(10.0, 0), net(1.0, 0)]) - 0.2025).abs() < 1e-6);
    }

    #[test]
    fn a_net_ends_the_tick_after_its_sail_is_destroyed() {
        let dt = crate::TICK_SECS;
        let mut nets = vec![net(35.0, 1), net(35.0, 2)];
        let mut hp = vec![100.0, 50.0, 50.0];
        assert!((step_nets(&mut nets, &hp, dt) - 0.2025).abs() < 1e-6, "both sails netted");
        hp[1] = 0.0; // the first netted sail is shot away
        assert!((step_nets(&mut nets, &hp, dt) - 0.2025).abs() < 1e-6, "counts for the tick it goes");
        assert_eq!(nets, vec![Net { left: 35.0 - 2.0 * dt, ..net(0.0, 2) }]);
        assert!((step_nets(&mut nets, &hp, dt) - 0.45).abs() < 1e-6, "only the net on the intact sail is left");
    }

    #[test]
    fn a_net_on_a_destroyed_sail_slows_for_one_tick_at_most() {
        let dt = crate::TICK_SECS;
        let mut nets = vec![net(35.0, 0)];
        assert!((step_nets(&mut nets, &[0.0], dt) - 0.45).abs() < 1e-6);
        assert!(nets.is_empty());
        assert_eq!(step_nets(&mut nets, &[0.0], dt), 1.0);
    }

    #[test]
    fn a_net_still_runs_out_on_an_intact_sail() {
        let mut nets = vec![net(0.05, 0)];
        assert_eq!(step_nets(&mut nets, &[10.0], 0.1), 1.0);
        assert!(nets.is_empty());
    }
}
