//! Not retail: manual detonation (#257). The original's player cannot set a shell off; a mod's bullet lets them with `detonate` (the
//! shell bursts where it is) or with a `cluster` entry marked `manual` (that separation goes off at once). PROVISIONAL: every rule here
//! is the engine's own.
//!
//! Which shells a click sets off: every shell in flight that a gun of the clicked bank of the player's command ship fired, whose bullet
//! still has something to set off (`detonate`, or a `manual` separation that has not gone off). A separation's children are not fired by
//! a gun and carry no fuse; neither do an island's shells. While the bank has such a shell, a click on its icon sets them off instead of
//! what it does otherwise (a single volley, or arming an indirect bank): `panels::hud_input` sends `commands::Kind::Detonate`, applied
//! on the tick like the other orders (`light`), and `shells::shells` sets the shells off in that tick's step. The computer captains never
//! use it.
use super::*;

/// A shell the player may set off early: the bank of the firing ship whose icon does it, and whether that was ordered (`light`) and
/// waits for the shell's next step.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fuse {
    pub(super) bank: usize,
    pub(super) lit: bool,
}

impl Fuse {
    pub(super) fn new(bank: usize) -> Self {
        Fuse { bank, lit: false }
    }
}

/// Whether a click would still set something off on shell `s` of bullet `bd`: it has `detonate`, or a `manual` separation that has not
/// gone off yet.
pub(super) fn live(s: &Shell, bd: &BulletDef) -> bool {
    bd.detonate || bd.cluster.iter().enumerate().any(|(i, sep)| sep.manual && s.split & (1 << i) == 0)
}

/// The banks of the local player's command ship with a shell in flight a click would set off (sorted): what the HUD shows (the icon's
/// `item.detonate`) and what a click on the icon does (`panels::hud_input`).
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct FusedBanks(pub Vec<usize>);

/// Before the HUD's click reads it (`panels::hud_input`); a shell already spent (queued for removal) no longer counts, so its bank's
/// icon goes back to its usual click at once.
pub fn fused_banks(mut banks: ResMut<FusedBanks>, lib: Res<Library>, me: Query<Entity, With<crate::PlayerShip>>, shells: Query<(&Shell, &Fuse), Without<crate::battle::Removed>>) {
    let mut list: Vec<usize> = me
        .single()
        .ok()
        .map(|me| shells.iter().filter(|(s, _)| s.shooter == me && lib.bullets.get(&s.bullet).is_some_and(|bd| live(s, bd))).map(|(_, f)| f.bank).collect())
        .unwrap_or_default();
    list.sort_unstable();
    list.dedup();
    if banks.0 != list {
        banks.0 = list;
    }
}

/// The detonation order (`commands::Kind::Detonate`): every fused shell of `ship`'s `bank` goes off in its next step, those the bank
/// fired after the click and before the order's tick included (the order lands before that tick's guns fire).
pub fn light(world: &mut World, ship: Entity, bank: usize) {
    let mut q = world.query::<(&Shell, &mut Fuse)>();
    for (s, mut f) in q.iter_mut(world) {
        if s.shooter == ship && f.bank == bank {
            f.lit = true;
        }
    }
}
