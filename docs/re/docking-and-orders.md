# World clicks, the options menu and docking

Source: observed behaviour of the original game and its retail data (`hud.hdt`, WOTs), described in our own words; **[?]** marks inferences not yet confirmed.

## 1. There is no "right-click menu" in the sense of a text popup
The retail game has **context cursors** (left click) and an **icon "options menu"** (right click on a ship). Both live in the HUD
class family whose data is in `hud.hdt` (`Cursor_*`, `OPTIONS_MENU_*`).

### Cursors (hud.hdt components)
Enum order: 0 DoNothing, 1 MOVEMENT_OUT_OF_BOUNDS, 2 PrimaryShip_Select, 3 PrimaryShip_AttackShip,
4 PrimaryShip_SimpleMove, 5 PrimaryShip_WaypointMove, 6–8 SetLobTarget (GravCharge/StarMortar/NovaMortar), 9–11 the same
`_HAS_NO_FIRING_SOLUTION`, 12 SecondaryShip_Select, 13 SecondaryShip_AttackShip, 14 SecondaryShip_Move,
15 Cant_Do_Anything_To_WorldObject_Under_Cursor, 16 Dock_With_WorldObject_Under_Cursor, 17 Focus_On_WorldObject_Under_Cursor.
Each has an `Offset_Cursor_*` hot-spot in hud.hdt. Further HUD sprites registered next to them: `Primary/Secondary_ShipSelected_Icon(+_West/East/North/South)`,
`ShipTargeted_Icon_Enemy/Friendly`, `ShipNameBackdrop_*`.

### Hover decision — one intent per frame from the object `o` under the cursor
Tests in order:
1. no object → nothing. In lob-target mode (probably) → focus.
2. `o` is **hostile to the selection** → attack: with the primary when the primary is selected, with the selected secondary otherwise;
   a base/island with no attackable part under the cursor → "can't do anything".
3. otherwise: `o` is the **selected ship** → focus the camera on it; `o` is the **primary ship** (while another ship is selected) → select
   the primary; `o` is another own selectable ship → select it; **if the selected ship can dock with `o` and is in range → dock**; else
   "can't do anything".
Dock-ability test: the two players are **allied**, `o` is dockable (every ship and island can be), its dock points are enabled
("Can Be Docked With") and it has at least one, and its owner is not destroyed. For a base the cursor must also be on the part that
carries a dock point.
**Defaults**: a ship is dockable *and* repairs ("Repair When
Docked With") only when its WOT `Is Tender` is true; islands/bases always. "Set Group/Unit Dockable" writes only the dockable flag.
**Docks lost with their section**: every dock point of a base or island sits on one of its damage sections. When any such section is
destroyed, all docks of that object close for good (a later "Set Group/Unit Dockable" TRUE does not reopen them) and the crane parts
of that point stop. Ships never lose their docks this way. Remake: built; the crane parts keep playing.
**There is no dock range.** The range check is a *sight* test (also used to enable the menu's Focus item): the AI entity's `Default SightRange` (400-600
for most ships; crew multiplier applied elsewhere). It passes when the surface distance (centre distance minus both
collision radii) from the selected ship, or any ship of its group, is below that ship's sight range and the object is not hidden.

### Clicks
**Left click** on an object: an enemy → attack order; camera-focus click → focus; an own ship → select it; a dockable ally →
**dock order for (selected ship, object)**. So docking is a plain left click on the ally.
The [fleet-control notes](fleet-controls.md) distinguish the selected ship from the primary.
Do not substitute primary ownership for the selected actor in world-click commands.
**Right click**: open the options menu for the object under the cursor. Camera drag with the right button is separate
[? click vs drag threshold not checked; the repo already rotates on right-drag per the manual].

## 2. Options menu (builders, layout)
A small panel at the cursor drawn from four corner sprites plus icon buttons (hud.hdt `OPTIONS_MENU_*`):

| item | HUD sprite | order given on click |
|---|---|---|
| Dock | `OPTIONS_MENU_BUTTON_DOCK` | dock with the object |
| Tow start / stop | `…TOW_START` / `…TOW_STOP` | tow it / break the tow (the same order as docking, in another mode) |
| Grapple start / stop | `…GRAPPLE_START` / `…GRAPPLE_STOP` | grapple / release |
| Board start / stop | `…BOARD_START` / `…BOARD_STOP` | board / call off the boarding |
| Focus | `…FOCUS` | camera focus |
| Hold position | `…AI_LOCK_POSITION` / `…AI_NOT_LOCK_POSITION` (chosen by the ship's current hold state) | set / clear hold position |
| Stop | `…STOP` | cancel the ship's current actions |
| Cloak start / stop | `…CLOAK_START` / `…CLOAK_STOP` | cloak / decloak |

Three variants, chosen when the menu opens (background corner sprites in brackets):
- **Enemy ship** (hostile) [`OPTIONS_MENU_ENEMY_SHIP_BACKGROUND_*`]: Focus (always), Board start/stop, Grapple start/stop.
  - Board shows *stop* when a boarding is under way between them, otherwise *start*, enabled by:
    not allied, no fight yet, both objects can take part in boarding, the *target's* Can Be Boarded flag is on, the boarder is not a base, and a grapple
    holds (ship target) / the boarder is in range of a boarding point (base target); see [boarding.md](boarding.md) §3.
  - Grapple shows *stop* when a grapple holds them, otherwise *start*, enabled when the primary has a grapple gun whose
    live grapples are fewer than its limit.
- **Own primary ship** [`…SELECTED_SHIP_BACKGROUND_*`]: Focus, Stop, Hold-position toggle (enabled for ships whose AI can hold), Cloak start/stop
  (cloak items only when the ship's cloak state allows it).
- **Any other ship/base** (friendly or neutral) [`…FRIENDLY_SHIP_BACKGROUND_*`]: Focus, Tow start/stop (stop when a tow link between them exists;
  start enabled when the target is towable and no link exists), **Dock** (enabled by the dock test above).
Strings for these items are icons only (no text). Selecting an item closes the menu; clicking elsewhere closes it.
Sounds: `HUD_Options_Open` when the menu opens; the click handler plays
`HUD_Options_Focus` / `_Stop` / `_Dock` / `_TowStart` / `_TowStop` / `_GrappleStart|Stop` / `_BoardStart|Stop` / `_CloakStart|Stop` for the item
and `HUD_Options_NoSelection` when no item is under the cursor; `HUD_Options_MouseOver` plays on hovering a button [? exactly when]. `HUD_Options_Dock` is also played by the dock routine when a ship docks.

## 3. Orders and ship activities
A dock order names the docker, the dockee and a mode: **tow**, **break tow** or **dock**. Giving it puts the ship under explicit
orders and starts the matching activity: towing, or docking; break tow drops the tow link (and ends the towing activity if it was
running). Grapple, Board and Stop likewise start grappling-then-boarding, boarding, or an idle activity. A ship runs one activity at a
time: dock, dock-for-repairs, tow, board, grapple-and-board.
Rule actions `Dock Ships`, `Tow Ships`, `Board Ships`, `Break Tow`, `Set Dock Time` and conditions `Group/Unit Has Docked`,
`Is Ship In Tow` use one shared list of links between two objects (kind, docker, dockee; kinds: tow, grapple, dock/board).
`Group/Unit Is Docked` is the exception: it reads each docker's own dock routine (see the PROVISIONAL note below).

## 4. Dock routine phases
None → waiting to dock → approach → pre-docked → docked → moving away from the dock → turning to return → returning. Behaviour:
- **0 NONE**: remember the ship's current position (the return point), go to 1.
- every tick (states 1-5): if the reserved point is not the nearest point (free or not) and the nearest is free, the reservation is
  dropped and the routine goes back to 1.
- **1 waiting / approach**: with a reservation or a free point: reserve the nearest *free* point; within **10 units** →
  state 3 directly, else plan the approach (below) and go to 2. With every point taken: compare own distance to the nearest point with its
  holder's distance (both divided by the *docker's own* speed, 999 when it is ~0, so a stopped ship never wins); if nearer, take the point
  over and send the holder back to waiting (1); otherwise hold (path cleared) inside **80 units** of the point, or path toward it.
  Holding is only a stop: the ship coasts on with throttle 0 until its drag and the stop below 1 u/s halt it (a Frigate cut at 8.1 u/s
  rests 46.3 from the point, measured 2026-11-28; [collision.md](collision.md)).
- **Approach point**: on the dock-point node's own forward axis, on the side the docker is on (axis flipped when the docker is
  ≥ 90° off it), **1.5 × dockee length** out for a ship dockee, **1 × docker length** for a base (lengths = collision-box y extents).
- **2 dock approach** (unchecked against play, 2026-10-31): within **10 units** → 3. The approach point is recomputed every think (twice a
  second; the side follows the docker) and sailed as a one-point course through the collision avoider ([movement.md](movement.md#collision-avoidance-read-from-the-originals-code-2026-10-31));
  nothing checks whether it lies on land, and there is no route planning. Above **0.6π** seen from a ship dockee's centre the course is only
  reset. Once the approach point is reached (within **2 × the docker's radius**) the ship **glides**: normal sailing is off, the heading turns
  toward the dock point at up to **0.5 rad/s** (in proportion inside 20°) and the ship moves along its own heading at **4 units/s** while
  turning, **min(top speed, 8)** once lined up; no avoidance. It is not turned to the dock point's heading at the end.
- **3 docked (entry)**: stamps the start time, plays `HUD_Options_Dock`; for repairing dockees runs the repair setup (below);
  registers the dock relation (docker, dockee, point index; **not for base dockees**) so rules see "is docked"; the dock
  duration is `max(dock time (5.0 s default, 'Set Dock Time'), repair time)`; the result is stored back as the ship's dock time, so later
  dockings of that ship keep the longer time (the remake keeps it on the ship, `docking::DockTime`, on every map; a later 'Set Dock Time'
  replaces it).
- **4 docked**: wait for the duration, then release: free the dock slot, remove the relation and clear dock state. AI ships
  go to 5 and then 6/7; the **human ship just stays where it is** (no return trip).
- **5 moving away**: ship dockees only (bases → 6 at once): target = dock point + node axis × ⅔·(dockee length + docker length), axis
  flipped when the docker faces > 90° away from it; done within 5 units or after 10 s. → 6.
- The move-away leg (5) is the same glide.
- **6 turning to return**: turns in place (glide, no movement) toward the start; done within 0.1 rad or after 10 s, then a one-point course
  **100 units toward the start** (not to the start itself). **7 returning**: sail it (with the avoider) until it ends → 0.
Tow: the tower sails at the towee's centre (unchecked against play; not its tow nodes); **inside 50 units of surface distance the tow link is registered**
(`ToweePoint = front_tow`, `TowerPoint = back_tow` mesh nodes). The remake now uses these nodes for approach and a shared mass-weighted cable constraint; retail spring/damping remain PROVISIONAL.

### Docking a towed ship (unchecked against play; no run)
Nothing stops a towed ship from docking: neither the dock-ability test nor the dock order looks for tow links. The link the dock routine
registers for a ship dockee is the same kind as a tow link, and it is only added when no such link already joins the pair (in either order).
When the dock time ends, or the dock order is cancelled, any link joining docker and dockee is removed.
- Docking at a tender other than the tower: the towed ship has two links for the dock's duration; the release removes only the tender's. The tow stays.
- Docking at the own tower (or the tower docking at its towee): no second link is added, and the release removes the tow. **Docking at one's own tower ends the tow.**
- A base dockee gets no link at all.
Remake: a dock release (or cancel) breaks any tow between the pair (`Script::break_tow_between`); the dock link itself is still kept apart from the tow list
(the docked flag the rules read), so a tow link does not read as "docked" to the rules. Unchecked in the running original.

### Repair on docking
Per-ship WOT field **`Repair Effect Name`** picks the size class: `Repair_Small` → small; `Repair_Medium`, `Repair_IC_Small` →
medium; `Repair_Large`, `Repair_IC_Medium` → large; `Repair_IC_Large` → large ironclad; `Repair_Tender` sets nothing. `hud.hdt`
"Repair Speed Info" gives times (seconds, repair / effect): small solarsail 4 / 7, medium 10 / 15, large 20 / 25, large ironclad 30 / 35;
effect fade-out distance 600. The effect objects are attached to the docker (one per repair job for ship dockees, one for bases);
the effect file is presumably the ship's `Repair Effect Name` (`Effects/Repair_*.eft` exist with matching lengths) [? not confirmed]. Docking creates one repair job per damaged section and starts the repair sound.
The base dock time is the larger of 5 s and that repair time. Whether every section ends at full health and what torpedoes/ammo get refilled
is **[? not confirmed]**; the rule action `Toggle Island Repair When Docked` flips a per-dockee flag, so islands/bases repair only when enabled
(ships that are tenders repair [? player-setting exception unverified]). Mesh nodes on dockees: `Port_DockPoint` / `Star_DockPoint`
(ships), `DockPoint1/2` or `Dock_Point` with an association name such as `CRANES` (bases/islands), described by WOT `MeshAttributes` entries with `AttributeName 'DockPoint'`.

### Computer ships docking for repair
Computer players' ships (not the human's, not ones under explicit orders, never a Persistent-stance captain) decide on their own to dock for repair: once **at
least two of their damage sections are at or below half their hit points** (destroyed sections do not count), they pick the
nearest (by surface gap) friendly dockable ship or island that repairs, only within the ship's scan range on a map whose campaign flag `IsCampaign`
is set and at any distance otherwise, and run the dock routine above on it
(unchecked against play). The choice is re-made every think, so a ship can switch docks on the way; once started the routine runs to its end
even if repairs are no longer needed, and there is no give-up timer. Overall hull share is not the test, which is why a skirmish computer ship at 80 % hull with its damage
spread thin never docked ([movement.md](movement.md#computer-captains-measured-2026-10)). Remake: `docking::ai_repair_dock` picks the nearest by surface gap (centre distance minus both
collision radii) at every think while the ship has not yet docked, so a nearer dock replaces its earlier pick; a dock ordered by the player or a rule is not replaced, and
once docked the routine runs to its end. (The sources say both "can switch tenders mid-approach" and "never abandoned once started"; the remake reads
"started" as docked.) Mission 10 shows why the stance matters: its convoy is Persistent, and
without the check the damaged lead merchant left its scripted route for a repair dock, so the convoy never reached the next objective.

### Dock-point markers
While an object is dockable every dock point carries an effect on its node; when it stops being dockable they are removed. The
effect is taken to be `Effects/Docking_Point.eft` [? not confirmed].

A dock point's position is the node's own position, which is already in the model's frame. Unlike gun mounts, the parent layer's
offset must not be added: doing so put the lights tens to hundreds of units from the piers on almost every base (checked against the
model geometry: every base's dock points now lie within about 25 units of the model; Dolinor's were 200-300 off). Re-import after
updating.

In the remake every map object and ship type with exported dock points gets them when it spawns, on every map type
(skirmish, historical and campaign). A base hostile to the docker is not dockable, in a skirmish too
(an enemy-side skirmish base shows no dock lights and refuses the dock; seen in play). How the original's dock test reaches that for bases no
rule assigns an owner to is not read.

## 5. Not reversed yet
Boarding fight / grapple mechanics (reversed, see [boarding.md](boarding.md)), where `ShipStatus_Icon_Docking_*` (animated docking status icon) is drawn, cloak effect,
waypoint-mode click behaviour, and what the two `RepairVitalSection` rule actions do per section.

## Hold and Stop orders

Unchecked against play (not yet checked against a staged run, so PROVISIONAL in the details below).
- **Hold position** (the toggle, not a stance): setting it zeroes rudder and throttle and ends the current order; while it is on,
  the ship neither steers nor follows a path. Move, dock, tow and board orders clear it; attack orders, Stop, panic and bank attacks
  do not (a held ship ordered to attack stays put and fires). Remake: the Hold item halts the ship (course, heading goal, order,
  a captain's destination) and a held ship is halted every frame, the player's too, so nothing steers it; the marker is cleared by a
  move click (single or plotted path), by a dock order (a left click on a dock, or the menu's Dock), and by the menu's Tow start and Board start. Whether a grapple-attack order clears it
  is not stated; the remake leaves it. Mission-script moves do not clear it here (not read). The rules' `Set Group/Unit Hold Position`
  is this same hold, on every map (#939): TRUE stops rudder and throttle, ends the order and sets the hold; FALSE clears it, whoever set
  it. Ships only: the action does not reach dragons. The remake's rule and menu share one routine (`ship::hold_stop`). Mission 1 holds the
  player's ship at its tender cutscene and never releases it: here its engine keys then do nothing until a move click or a dock order
  (the left click on the tender docks and ends the hold). PROVISIONAL: whether the original's engine keys act on a held command ship is
  not observed.
- **Hold fire** is ended by an attack order on that ship (whether it came from the order itself or from fleet help). Remake: attacking
  clears the ship's hold-fire flag.
- **Stop** (cancel actions): ends the current order and activity, so path, throttle and rudder go to zero and a dock or tow approach
  is cancelled. It does not change a hold, the formation hold, hold fire or a grapple order. Remake: Stop halts the ship, ends a
  captain's destination and target and cancels the dock/tow approach; it no longer clears the formation hold or the grapple order.
  There is no boarding approach to cancel (a boarding fight is registered at once), so a fight under way is untouched.
  The original also clears a hold when the ended order was a move, dock, tow or board; a held ship has none of these here.

## Mission 2 base approach

Owner playtesting found the ship sailing through the abandoned island to its dock. The original has no route planner: the approach
point is sailed under the collision avoider, which takes the ship round the island (the remake's earlier corner-route planner is gone).
Regressions: the Mission 2 torpedo ship from the island's far side, and a Procyon Sloop at Border Dispute's centre island, whose approach
point the planner put on land (issue #192), both dock.

## Implementation status
Done: `tools/export_docks.py` → `assets/data/docks.json` (MSB `DockPoint` nodes with yaw, `tender`); ship JSON `sight` / `repair_fx`;
`docking.rs` with the routine above (wait / take-over / approach leg / final approach / docked / move away / turn / return), tender-and-base
default dockability, repair over the class repair time with the `Repair_*` effect, `HUD_Options_Dock` on docking, `Docking_Point` markers,
rules `Dock Ships`, `Set Dock Time`, `Set Group/Unit Dockable`, `Toggle Island Repair When Docked`, `Group/Unit Is Docked`; mission bases
addressed by rules (`MissionBase`); left-click / menu dock gated by the sight test (no range constant); `options_menu.rs` with the three
variants (any friendly ship gets the friendly menu), retail icons/backgrounds/slot offsets and menu sounds, Focus / Stop / Dock live and the
rest greyed; context cursors. Camera: right-drag still rotates, a short right click opens the menu.
PROVISIONAL in the remake: dock-point yaw sign, docked ships keeping station on a moving dockee, one repair effect at the ship centre, sight test by centre
distance minus our hull radii and the player's ship only (no group). The rules' `Group/Unit Is Docked` does not read the relation list: it reads each docker's dock routine (state docked, dockee in the targets group, every docker must match), so a base or island dockee counts like a ship (mission 11's Cydonia shipyard). The relation list is skipped for bases but is not what that condition reads.
Verified in Mission 1 (`--mission 1 --script dock|dock-click|dock-menu`: `Script::skip_to_tender` jumps to Objective 4 and puts the player,
half damaged, next to RLS Bounty; `dock` sends the order like the D key, `dock-click` / `dock-menu` drive the real left click / right-click
menu with synthetic mouse input): order accepted, approach ends on a dock point, Docked, repair to full, "Jim Has Docked With Tender" →
M01AMELIA12 → Objective 6 and the small ships leave for the asteroids, the player is released. On Wayland the synthetic cursor warp logs a
harmless winit error (the in-app cursor position is still set).
Tow (added): the Friendly menu's Tow start / stop (the tow / break-tow modes of the dock order) makes the selected ship steer for the towee and
registers the tow link inside 50 units of surface distance; Tow stop breaks the links of the selected ship. Tow works in every battle,
skirmish included, needs no weapon, and is greyed while the selected ship is held in a grapple (hook bitten) or a boarding fight, either
end (#774; read from the original's menu, PROVISIONAL until checked in a running game). A tow ends when either ship sinks. Approach aligns the
tower stern node with the cargo bow node. `collision.rs` replaces rigid following with a mass/torque-aware slack cable between those
points, preserving independent hull motion. PROVISIONAL: registration-distance cable length and inelastic tension instead of the
retail springs; a ship no `Set Towable` rule touches is towable (the owner's recollection of the original, not read from its data: PROVISIONAL). The links are one list for the
battle (`docking::Tows`), which the rules borrow while they run.
Docking status: the primary ship's looping `ShipStatus_Icon_Docking_Frame0..5` sits on its bottom-bar portrait, using
`PRIMARY_SHIP_STATUS_ICON_OFFSET_FROM_PRIMARYSHIPICON_TOPLEFT`. Placement follows a retail playtest observation;
8 fps remains PROVISIONAL and the `_Start` / `_Stop` icons are unused. It shows while waiting, approaching and docked, inherits
cinematic hiding and scenario cleanup from the panel tree, and is no longer projected above world ship labels.
Automatic docking routes hide both the course dashes and waypoint stars. Automatic speed changes produce neither helmsman
acknowledgements nor speed-dial / movement-order UI sounds; their state is still tracked so undocking does not replay a stale order.
Runtime smoke: `--mission 1 --script dock-click --shot-frame 180 --late-frame 0`, screenshot `local/mission1-docking-polish.png`.
Repair scaffold morphs are now rendered from six converted endpoints by the existing FX module, using each EFT's deploy/hold/retract
weight curve. Ironclad effects deliberately hold at fractional weights (0.5/0.6). GPU dock smoke reaches the repair phase and shows
scaffolding in `local/feedback-scaffold.png`; effect children and handles follow the existing FX/scenario cleanup.
Board and Grapple items: done (boarding.rs). Not done: cloak item, path planning, the base dock-part hover rule, repair-effect fade distance. `Repair Vital Section`
is not done: no mission in the exported data uses that rule action and the doc has no per-section semantics for it.

## Original plan
1. Exporter: dock-point node positions per ship/base (MSB/WOT `DockPoint` attributes) and `Repair Effect Name`, into the ship/map JSON.
2. `combat/`/new `docking.rs`: relation list + dock routine states above; rule conditions `Group/Unit Is Docked`, actions `Dock Ships`, `Set Dock Time`, `Toggle Island Repair When Docked`; replace the mission-1 `D`-key dock.
3. `options_menu.rs` (+ `classic/options_menu.rs` art): right-click options menu (three variants, icons from `OPTIONS_MENU_*`), dock cursor/left-click dock; hover cursor set.
4. Tests: pure routine/state tests, rule tests, plus a runtime smoke test.
