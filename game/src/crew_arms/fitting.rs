//! Guns and banks: fits, prices, compatibility and applying an outfit to ships.
use super::*;

/// One ship's crew and arms record: the named crew of each post (`ROLES` order) and the guns swapped onto its weapon banks (bank to
/// gun; a bank left out keeps its stock gun). The original keeps one such record per ship and applies it through one routine at every
/// launch, whatever it came from: the campaign roster (`Outfit`, one entry per ship), the lobby (a human's picks or the computer's fleet
/// roll) or a map's Setup Ship, which then adjusts it (`generic`). `apply` is that routine: whenever a ship's record changes it becomes
/// the ship's posts, handling, sight, boarding crews and guns. A ship's gunners, engineers and the rest come from these posts alone:
/// there is no roster-wide or per-mode fallback (docs/re/crew.md "One crew and arms record").
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct CrewArms {
    pub crew: [Vec<String>; 8],
    pub banks: BTreeMap<usize, String>,
    /// A Setup Ship's `Crew Skill Level` on a computer's ship that brings no named crew: its level's generic crew of its hull's faction
    /// sits in every slot (`generic_posts`), with the level's saved handling and sight (`Skill::handling`, `Skill::scan`). Not saved.
    pub generic: Option<crate::boarding::Skill>,
}
impl CrewArms {
    /// The generic crew of a Setup Ship's `Crew Skill Level` and the stock guns.
    pub fn generic(skill: crate::boarding::Skill) -> Self {
        CrewArms { generic: Some(skill), ..default() }
    }
    /// The posts this record seats on a ship of `class`: the named crew up to each post's capacity, or its generic crew.
    pub fn posts(&self, class: &crate::data::Class) -> CrewPosts {
        let caps = crate::boarding::counts(&class.name);
        match self.generic {
            Some(skill) => generic_posts(skill, &caps, &class.race),
            None => CrewPosts(std::array::from_fn(|r| self.crew[r].iter().take(caps[r] as usize).cloned().collect())),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outfit {
    pub hired: Vec<String>,
    pub ships: BTreeMap<String, CrewArms>,
}
impl Outfit {
    pub fn from_json(v: &Value) -> Self {
        let mut out = Self { hired: crate::campaign::string_list(&v["hired"]), ..default() };
        for (key, ship) in v["ships"].as_object().into_iter().flatten() {
            let mut fit = CrewArms::default();
            for (i, slot) in fit.crew.iter_mut().enumerate() {
                *slot = crate::campaign::string_list(&ship["crew"][i]);
            }
            for (bank, gun) in ship["banks"].as_object().into_iter().flatten() {
                if let (Ok(bank), Some(gun)) = (bank.parse(), gun.as_str()) {
                    fit.banks.insert(bank, gun.into());
                }
            }
            out.ships.insert(key.clone(), fit);
        }
        out
    }
    pub fn to_json(&self) -> Value {
        let ships: BTreeMap<_, _> = self.ships.iter().map(|(k, s)| (k, serde_json::json!({"crew": s.crew, "banks": s.banks}))).collect();
        serde_json::json!({"hired": self.hired, "ships": ships})
    }
    pub(super) fn location(&self, id: &str) -> Option<(&str, usize)> {
        self.ships.iter().find_map(|(key, fit)| fit.crew.iter().position(|r| r.iter().any(|c| c == id)).map(|r| (key.as_str(), r)))
    }
    pub(super) fn assign(&mut self, key: &str, role: usize, capacity: u32, id: &str) -> Result<(), String> {
        if role >= ROLES.len() || !self.hired.iter().any(|c| c == id) {
            return Err("Recruit this crew member first.".into());
        }
        if self.location(id) == Some((key, role)) {
            return Err("Already assigned to this post.".into());
        }
        // A hire onto a post the default hand holds takes its seat.
        let full = self.ships.get(key).map_or(0, |s| s.crew[role].iter().filter(|c| *c != DEFAULT_CREWMAN).count()) >= capacity as usize;
        if full {
            return Err("This post is full; return a member to reserve first.".into());
        }
        for fit in self.ships.values_mut() {
            for slot in &mut fit.crew {
                slot.retain(|c| c != id);
            }
        }
        let post = &mut self.ships.entry(key.into()).or_default().crew[role];
        while post.len() >= capacity as usize
            && let Some(hand) = post.iter().position(|c| c == DEFAULT_CREWMAN)
        {
            post.remove(hand);
        }
        post.push(id.into());
        Ok(())
    }
}

/// Campaign: Jim Hawkins captains the command ship and Mister Onyx is its first mate, always (posts by `ROLES` index). Neither serves
/// on another ship; other posts and guns carry over between missions (docs/re/crew.md "The campaign command ship's fixed captain and
/// first mate").
pub const COMMAND_CREW: [(usize, &str); 2] = [(1, "Crew_Navy_JimHawkins"), (2, "Crew_Navy_Onyx")];

/// The Navy default hand (rating 1 in every skill, worth 0 points): what a slot Jim or Onyx leave holds. Never hired, offered or paid.
pub const DEFAULT_CREWMAN: &str = "Crew_Navy_ZeroValue";

impl Outfit {
    /// This outfit with the command crew alone at their posts on the ship `command` names (`ship_key`) and on no other ship: every
    /// slot they leave holds the default hand, and a crewman they replace goes back to the pool unpaid (out of `hired`, his cost lost).
    /// PROVISIONAL: the rule in docs/re/crew.md (#986), unchecked against play.
    pub fn pinned(&self, command: Option<&str>) -> Outfit {
        let mut out = self.clone();
        for slot in out.ships.values_mut().flat_map(|f| f.crew.iter_mut()).flatten() {
            if is_command_crew(slot) {
                *slot = DEFAULT_CREWMAN.into();
            }
        }
        out.hired.retain(|c| c != DEFAULT_CREWMAN); // a save from before #986 could have recruited him
        let Some(key) = command else { return out };
        for (role, id) in COMMAND_CREW {
            let post = std::mem::replace(&mut out.ships.entry(key.into()).or_default().crew[role], vec![id.into()]);
            for gone in post.iter().filter(|c| *c != DEFAULT_CREWMAN && !is_command_crew(c)) {
                out.hired.retain(|c| c != gone);
                for slot in out.ships.values_mut().flat_map(|f| f.crew.iter_mut()) {
                    slot.retain(|c| c != gone);
                }
            }
            if !out.hired.iter().any(|c| c == id) {
                out.hired.push(id.into());
            }
        }
        out
    }
}

/// Whether `id` is one of the command ship's fixed crew.
pub fn is_command_crew(id: &str) -> bool {
    COMMAND_CREW.iter().any(|(_, c)| *c == id)
}

/// Ship identity, not ECS IDs: survives mission restart/save, without applying one hull's mounts to another hull.
pub(super) fn ship_key(class: &crate::data::Class, mission: &crate::campaign::MissionShip) -> String {
    format!("{}:{}", class.name, if mission.name.is_empty() { mission.id.to_string() } else { mission.name.clone() })
}

/// Why a weapon fit was refused.
#[derive(Debug, PartialEq)]
pub(super) enum FitError {
    WrongMount,
    NotEnough,
}

/// Price change of fitting `gun` on `bank` (`first` is its first mount) over what it carries now (`fit`, else the stock gun): the price
/// difference times the guns in the bank. `None` when the gun does not fit the bank.
pub(super) fn bank_delta(lib: &Library, class: &crate::data::Class, fit: &BTreeMap<usize, String>, (bank, first): (usize, usize), gun: &str) -> Option<i64> {
    let old = fit.get(&bank).unwrap_or(&class.mounts[first].gun);
    Some(i64::from(bank_cost(lib, class, bank, gun)?) - i64::from(bank_cost(lib, class, bank, old).unwrap_or(0)))
}

/// Fits `gun` to every bank in `targets` ((bank, first mount) pairs), all or nothing against `points`: the summed price change is
/// charged at once, or nothing changes. Returns the change.
pub(super) fn fit_guns(lib: &Library, class: &crate::data::Class, fit: &mut BTreeMap<usize, String>, targets: &[(usize, usize)], gun: &str, points: i64) -> Result<i64, FitError> {
    let deltas: Option<Vec<i64>> = targets.iter().map(|&t| bank_delta(lib, class, fit, t, gun)).collect();
    let deltas = deltas.filter(|d| !d.is_empty()).ok_or(FitError::WrongMount)?;
    let total: i64 = deltas.iter().sum();
    if total > points {
        return Err(FitError::NotEnough);
    }
    for &(bank, _) in targets {
        fit.insert(bank, gun.to_string());
    }
    Ok(total)
}

/// The banks of the ship `gun` can be fitted to (the same mount type): what shift-click fits at once.
pub(super) fn banks_for(lib: &Library, class: &crate::data::Class, gun: &str) -> Vec<(usize, usize)> {
    weapon_banks(lib, class).into_iter().filter(|(bank, _)| bank_compatible(lib, class, *bank, gun)).collect()
}

/// A price change as the lists show it: `+8`, `-8`, `0`.
pub(super) fn signed(d: i64) -> String {
    if d == 0 { "0".into() } else { format!("{d:+}") }
}

/// The Arms screen's message for a fit: retail's 'Total Cost: <change>' block, or why it was refused.
pub(super) fn fit_message(said: &dyn Fn(&str) -> String, result: Result<i64, FitError>) -> String {
    match result {
        Err(FitError::WrongMount) => said("IDGS_TPFRONTENDTEXT02_WEAPON_WRONG_MOUNT"),
        Err(FitError::NotEnough) => said("IDGS_TPFRONTENDTEXT02_WEAPON_NOT_ENOUGH_VICTORY_POINTS"),
        Ok(delta) => format!("{} {}\n{}", said("IDGS_TPFRONTENDTEXT02_TOTAL_COST"), delta, said("IDGS_TPFRONTENDTEXT02_WEAPON_UPGRADE_SUCCESSFUL")),
    }
}

pub(super) fn family(gun: &str) -> &str {
    for suffix in ["_Light", "_Med", "_Medium", "_Heavy"] {
        if let Some(family) = gun.strip_suffix(suffix) {
            return family;
        }
    }
    gun
}
/// Whether the Arms screen lets `gun` replace the stock gun `stock` of a bank on a ship of race `race` (each a name and its entry),
/// price aside: `gun` is no point-defence gun and not excluded for the race, the stock gun is no point-defence gun, and their
/// `Mount Type`s are the same text, the stock one not a fixed (`Non-Selectable`) mount. Mount types and race restrictions are
/// authored; when either gun has no mount type the names must match once a `_Light`, `_Med`, `_Medium` or `_Heavy` ending is
/// dropped (PROVISIONAL: legacy and mod guns without mount metadata).
pub fn swaps_for((stock, s): (&str, &crate::data::GunDef), (gun, g): (&str, &crate::data::GunDef), race: &str) -> bool {
    if g.exclusion.as_deref() == Some(race) || g.point_defense || s.point_defense {
        return false;
    }
    match (&s.mount_type, &g.mount_type) {
        (Some(a), Some(b)) => !crate::data::is_fixed_mount(a) && a == b,
        _ => family(stock) == family(gun),
    }
}

/// Whether `gun` fits every mount of `bank` ([`swaps_for`] each mount's stock gun).
pub fn bank_compatible(lib: &Library, class: &crate::data::Class, bank: usize, gun: &str) -> bool {
    let Some(g) = lib.guns.get(gun) else { return false };
    let mut mounts = class.mounts.iter().filter(|m| m.bank == bank).peekable();
    mounts.peek().is_some() && mounts.all(|m| swaps_for((&m.gun, &lib.guns[&m.gun]), (gun, g), &class.race))
}

pub fn bank_cost(lib: &Library, class: &crate::data::Class, bank: usize, gun: &str) -> Option<u32> {
    let g = lib.guns.get(gun)?;
    if !bank_compatible(lib, class, bank, gun) {
        return None;
    }
    g.points?.checked_mul(u32::try_from(class.mounts.iter().filter(|m| m.bank == bank).count()).ok()?)
}
/// Victory points a skirmish ship's fitting costs beyond its stock guns: per bank, the price of the fitted guns minus the stock ones
/// (negative when cheaper). Measured on the original: swapping a four-gun heavy bank from a 10-point gun to an 8-point gun showed
/// 'Total Cost: -8' and returned 8 points.
pub fn fitting_delta(lib: &Library, class: &crate::data::Class, fit: &BTreeMap<usize, String>) -> i64 {
    fit.iter()
        .map(|(&bank, gun)| {
            let stock = class.mounts.iter().find(|m| m.bank == bank).and_then(|m| bank_cost(lib, class, bank, &m.gun)).unwrap_or(0);
            i64::from(bank_cost(lib, class, bank, gun).unwrap_or(stock)) - i64::from(stock)
        })
        .sum()
}
pub(super) fn upgrade(points: &mut CampaignPoints, lib: &Library, class: &crate::data::Class, key: &str, bank: usize, gun: &str) -> Result<(), String> {
    let offered = points.offered_arms();
    if !offered.is_empty() && !offered.iter().any(|g| g == gun) {
        return Err("This gun is not unlocked.".into());
    }
    let cost = bank_cost(lib, class, bank, gun).ok_or("Gun is incompatible or has no price.")?;
    if points.outfit.ships.get(key).and_then(|s| s.banks.get(&bank)).is_some_and(|g| g == gun)
        || (points.outfit.ships.get(key).and_then(|s| s.banks.get(&bank)).is_none() && class.mounts.iter().filter(|m| m.bank == bank).all(|m| m.gun == gun))
    {
        return Err("Already equipped.".into());
    }
    // PROVISIONAL: full destination price per gun, no trade-in refund.
    spend(points, cost)?;
    points.outfit.ships.entry(key.into()).or_default().banks.insert(bank, gun.into());
    Ok(())
}

/// What the cursor carries between a list row and a post or mount: a click on a row picks it, a release or a click on a post places it.
#[derive(Clone, PartialEq)]
pub(super) enum Carry {
    Crew(String),
    Gun(String),
}

/// The one apply step: turns every ship's changed crew and arms record into its posts (`CrewPosts`), handling (`Ship::crew_speed`,
/// `crew_turn`), sight (`ScanFactor`, the lookouts' for every ship), boarding crews and guns. Only a change runs it, so boarding
/// casualties already taken stay (`Boardable::apply_posts` keeps them).
pub(super) fn apply(
    spawn_order: Query<&crate::scenario::SpawnIndex>,
    mut commands: Commands,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    mut ships: Query<
        (Entity, &mut crate::Ship, &crate::combat::Health, &CrewArms, &mut crate::combat::GunStates, &mut crate::boarding::Boardable, Option<&crate::scenario::try_weapon::TryGun>),
        Changed<CrewArms>,
    >,
) {
    for (e, mut ship, health, record, mut guns, mut boarding, tried) in &mut ships {
        if health.destroyed {
            continue;
        }
        let class = &lib.classes[ship.class];
        let caps = crate::boarding::counts(&class.name);
        let posts = record.posts(class);
        let scan = match record.generic {
            Some(skill) => {
                (ship.crew_speed, ship.crew_turn) = (skill.handling(), skill.handling());
                boarding.skill = skill;
                boarding.reset_crew();
                skill.scan()
            }
            None => {
                (ship.crew_speed, ship.crew_turn) = posts.handling(&caps);
                boarding.skill = crate::boarding::Skill::Average;
                boarding.apply_posts(&posts, leadership_bonus(crate::scenario::SpawnIndex::of(&spawn_order, e), &posts));
                posts.scan(&caps)
            }
        };
        commands.entity(e).insert((crate::environment::ScanFactor(scan), posts));
        for (i, mount) in class.mounts.iter().enumerate() {
            // A try-weapon battle's gun goes on every mount, whatever its mount type (`scenario::try_weapon`).
            let gun = tried.map(|t| &t.0).or_else(|| record.banks.get(&mount.bank).filter(|g| bank_compatible(&lib, class, mount.bank, g))).unwrap_or(&mount.gun);
            if guns.gun(i) != gun {
                guns.replace(&mut commands, &assets, &lib, e, mount, i, gun);
            }
        }
    }
}

/// The campaign roster as the source of the human's ships' records: each takes its outfit entry (`Outfit`, the command crew pinned
/// on the command ship), or an empty record when it has none, while a campaign run is played (`campaign::CampaignRun`). Rewritten when
/// the saved points, the run or the command ship change (the Crew & Arms screen changes the points), and for ships that just spawned. A ship with a generic crew (one captured
/// from a computer) keeps it. PROVISIONAL: the original gives a captured ship a fresh generic crew (docs/re/crew.md); which level is not
/// read, so it keeps its own.
pub(super) fn campaign_records(
    lib: Res<Library>,
    points: Res<CampaignPoints>,
    run: Option<Res<crate::campaign::CampaignRun>>,
    mut ships: Query<(Entity, &crate::Ship, &crate::combat::Health, Ref<crate::campaign::MissionShip>, &mut CrewArms), Without<crate::lifeboats::Lifeboat>>,
    command: Query<(), With<crate::commands::Commander>>,
    new_command: Query<(), Added<crate::commands::Commander>>,
) {
    let Some(run) = run else { return };
    // The outfit only changes with the saved points, the run or the command ship; otherwise only ships that just spawned need fitting.
    let dirty = points.is_changed() || run.is_changed() || !new_command.is_empty();
    if !dirty && !ships.iter().any(|(.., ms, _)| ms.is_added()) {
        return;
    }
    let command_key = ships
        .iter()
        .find(|(e, ship, h, ..)| command.contains(*e) && !h.destroyed && ship.side == crate::Side::Player)
        .map(|(_, ship, _, ms, _)| ship_key(&lib.classes[ship.class], &ms));
    let outfit = points.outfit.pinned(command_key.as_deref());
    for (_, ship, health, ms, mut record) in &mut ships {
        // The human's ships (its side in a mission; lifeboats are none of them, #940).
        if health.destroyed || !(dirty || ms.is_added()) || ship.side != crate::Side::Player || record.generic.is_some() {
            continue;
        }
        let class = &lib.classes[ship.class];
        let fit = outfit.ships.get(&ship_key(class, &ms));
        let caps = crate::boarding::counts(&class.name);
        let mut used = std::collections::HashSet::new();
        // Up to each post's capacity, so a crewman listed past it is not taken as used and can still sit at a later post.
        let crew = std::array::from_fn(|role| {
            fit.map(|f| {
                f.crew[role]
                    .iter()
                    .filter(|id| member(id).is_some() && (**id == DEFAULT_CREWMAN || (outfit.hired.contains(id) && used.insert((*id).clone()))))
                    .take(caps[role] as usize)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
        });
        record.set_if_neq(CrewArms { crew, banks: fit.map(|f| f.banks.clone()).unwrap_or_default(), generic: None });
    }
}
