# Cloaking (the Procyon Submersible)

Sources: retail ship/gun data (`Is Cloakable` is true only on `Ship_Procyon_Submersible`; `Can Be Fired While Cloaked` only on
`Gun_Torpedo` and `Gun_Gattling_Light`), the effects `Cloaking`, `DeCloaking`, `FullyCloaked`, `Cloaked_Impact`, the rule action
`Set Group/Unit Cloak State` (mission 12, group `ProcSubs`) and a static read of the cloak's keeper. Implemented in `game/src/cloak.rs`.

## State machine
- Four states: off, cloaking, fully cloaked, decloaking. Cloak level L: cloaking `elapsed / 5 s`, fully cloaked 1, decloaking
  `1 - elapsed / D`, where D is the time already spent cloaking for a stop during cloaking, else 5 s. Cloaking and decloaking take 5 s
  each. So a stop during cloaking makes the level jump to 1 and then fall to 0 over the time already spent (it is not scaled by the
  level at the stop): a stop at 2 s reads 1.0, then 0.5 one second later and 0 two seconds later.
- A start needs a cloakable hull, the off state and at least 5 s since the ship was created or last finished decloaking. That idle gate
  is the only cooldown: no energy, no charge, no maximum duration. A stop is accepted while cloaking or fully cloaked.
- Menu: Start is shown while off or decloaking (greyed until a start is allowed), Stop while cloaking or fully cloaked.
- A decloak is forced by blast damage that hits a section (mortars, mines, star burst) and when the ship is destroyed. A direct hit
  does not decloak it. Firing does not touch the cloak.
- Rule action `Set Group/Unit Cloak State`: TRUE starts a cloak only through the start gate (so at world initialisation, inside the
  first 5 s, it does nothing: fire it again later), FALSE stops one that is closing or closed; `AI Can Override` is stored whatever
  happens. Only cloakable ships are touched: a ship that cannot cloak never gets a cloak. Every computer submarine may cloak by itself
  unless a rule clears that flag.

## Who sees it
- Each cloaked ship keeps a list of the players (sides) that know it. A viewer whose side is in the list sees the hull at
  `0.33 + 0.67 (1 - L)`; every other viewer sees `1 - L`, so it is gone at full cloak. Starting a cloak cuts the list down to the
  sides mutually allied with the owner (each counts the other an ally; PROVISIONAL: NO PLAYER is not every side's ally here); it
  never shrinks otherwise, not even at decloak. The ship's own side is not added at the start,
  so a new cloaker is hidden even from its owner (alpha 0, no banner, not pickable) until its first torpedo.
- The list is filled in exactly one place: each time a torpedo launcher of the ship fires (each launcher gun that fires, after its
  shells are out) while the ship is fully cloaked. Firing any other gun, the light Gattling included, never does it. For each side not
  yet in the list: a mutual ally, the ship's own side included, is added at once. Any other side: its ships are walked in order; a ship
  whose centre is closer to the cloaker than half its own scan range (class sight x lookout factor) takes one draw u in [0, 1) from the
  battle's single random stream, and the side is added when u < p; the walk of that side stops at its first success, a failed draw
  goes on to its next ship. The walk has no alive, sinking or visibility test: a destroyed ship draws until it is removed at the end of
  its break-up. There is no periodic detection.
- p = lookout factor - 1, taken at the draw: the mean over the observer's lookout slots of `0.5 min(v, 1)`, v = the crewman's
  Spotting / 10 (0 for a slot without a crewman) plus 0.1 while the captain's Leadership / 10 beats the ship's first leadership draw and
  0.05 likewise for the first mate. A ship without lookout slots takes its first mate's slots, failing that its captain's (without the
  bonus); with none of them p is 0 and it never spots. So p lies in 0 .. 0.5 (an unrated lookout scores 0.075 with both bonuses).
  PROVISIONAL: the original redraws the two leadership chances every tick; the remake uses each ship's fixed draws, as for its other
  crew bonuses; and the reach uses the ship's stored lookout factor (its scan range) while p is computed at the draw.
- Draw order: the draws are in the battle stream after the firing gun's own draws (its spread, then two per muzzle in muzzle order),
  side by side in the side order (PROVISIONAL: the player list's order is taken to be the side number's), ship by ship in creation
  order. Whether shell creation for a torpedo draws anything between the muzzles' draws is not read. PROVISIONAL: a launcher whose
  burst had several shots would spot once per shot (the retail launchers fire one shot a burst).
- A hidden (fully cloaked, unknown) ship is skipped by cursor picking, labels and reticles, contact lists and every target scan:
  captains, island and volcano gunners, a gun's own target finder, HUD lists. A viewer whose side knows it can target it. Only mines
  never home on a fully cloaked ship, whatever is known (not built here yet: the remake's mines do not test the cloak). Shells and torpedoes that reach it still hurt it.
- The moment a ship becomes fully cloaked, every ship holding it as target drops that target, an ordered one included, whether or
  not its team knows the ship is there; its guns lose it with it. A captain picks it again only once its team knows it. Without this
  a computer sub that was targeted before it dived finds itself targeted at full cloak and surfaces, then dives again 5 s later: a
  15 s loop the original does not have (#807).
- Guns whose "can be fired while cloaked" flag is false are held from the first moment of cloaking until the decloak is over: a held
  gun neither turns its turret nor fires. Only torpedoes and the light Gattling fire cloaked.
- Speed and thrust fall to 40% at full cloak (`1 - 0.6 L`). Engine flames and the wake fade with the hull (`1 - L`).
- The hull sinks: while cloaking the body's height is `-3.65 L`, while decloaking `-3.65 (1 - t / 5 s)` (always over the constant 5 s,
  even after a shortened decloak, so a stop at 2 s jumps to the full dive and leaves the ship part sunk until the next cloak). Hull,
  guns, crew and effects all sit lower; nothing else reads it.

## Effects and sounds
- No distortion shader: the hull is drawn with the alpha above.
- `Cloaking` (5 s) and `DeCloaking` (5 s, always the full 5 s) play at the hull's cloaking point (hull-space (0, 0, -0.3)): a blue bubble
  (mesh morph between `Cloak1_Layer1` and `Cloak2_Layer1`, `magma_1b` texture) whose alpha rises to 0.5 at 2 s and falls away by 5 s.
- `FullyCloaked` plays at the stern-top point (a trail of strength set from speed once, plus the white `Periscope_Layer1` mesh fading
  in over 3 s) and ends when the decloak starts. Effects and sounds are created with no team test, so enemies see the bubble, the
  periscope and the trail and hear the sounds.
- `Cloaked_Impact` (3 s, a purple-to-blue flash on the bubble mesh) plays at the cloaking point when a fully cloaked ship is hit.
- Sounds: `IC_Sub_Cloak` when cloaking starts, `IC_Sub_CloakingLoop` (loop) from fully cloaked until the next transition,
  `IC_Sub_UnCloak` when decloaking starts; UI `HUD_Options_CloakStart` / `HUD_Options_CloakStop`.
- Starmap, minimap and radar do not consult the cloak, so their icons are probably not hidden (inferred, not changed here).

## Forced decloak
Blast damage decloaks a ship as soon as one of its sections lies inside the blast radius (no damage threshold; direct hits never do).
A gravity-charge well decloaks every cloakable ship inside it, every tick; torpedoes and shells never do. A destroyed ship decloaks.
A flagged-section counter also forces a stop and blocks a start; its meaning (probably a destroyed or destroying section) is unresolved.

## Computer submarines
On the ship's think (every 0.5 s, the first one period plus 0.05 s x (spawn number mod 10) after its first tick, as the captain's), for
computer ships with a cloakable hull whose rules have not cleared `AI Can Override` (false skips the routine, so the rule's state
sticks). Contacts: the ships within its scan range but itself, its mutual allies and lifeboats. A contact whose hull overlaps this one
decloaks it (the original measures "within 1.5 x scan range" hull to hull but reads an unrelated field, about zero, so only overlapping
hulls count). Candidates: the contacts that are not inactive, fully cloaked and unknown to this side, destroyed or disabled. No
candidate decloaks it; fully cloaked with a candidate holding it as target decloaks it; otherwise it cloaks when some bank's first
live gun is not held (out of the cloak no gun is held). A start is ordered only through the start gate; any stop is a stop order.
There is no separate "which bank attacks while cloaked" routine: the banks fire at the held target as for any ship, held guns
skipped; a fully cloaked ship on the frontal approach uses 0.2 x range as its close-in limit and never breaks off. PROVISIONAL: "in
scan range" is the centre distance below sight x lookout factor, and "inactive" / "disabled" are read as script-hidden / abandoned.

## Mission 12 (group `ProcSubs`: Wraith, Shadow, Shade and two unnamed)
World init: Cloak TRUE with AI override FALSE (does nothing: inside the 5 s gate, so the subs start uncloaked), hidden, holding position. Player enters the parley
volume: visible, Cloak TRUE (the fade starts), aggressive, attack the player. First shot from the subs (a torpedo, so also the first
detection roll): NIS, throttle cap 25%, player invulnerable 10%. After the story speech: +2 s Cloak FALSE (override FALSE), +7 s NIS ends,
Cloak FALSE with override TRUE (the AI may re-cloak them). The end parley volume: Cloak FALSE, override FALSE.

## Not done / unknown
What the flagged-section counter is (the original's start gate also wants no destroyed section, and a destroyed or destructing
section forces a stop: not built); whether a shell hits the sunken hull; the hunt routine; live checks of every timing here.
