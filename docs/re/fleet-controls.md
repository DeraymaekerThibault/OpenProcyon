# Fleet controls: selection, command ship, ship bar and formations

Scope: UI-01, UI-02 and UI-03 of the project board "OpenProcyon fidelity: every rule of the original". Sections 1–3 record original evidence; §4 preserves the pre-implementation audit, §5 the ordered acceptance checklist, and §6 records the shared implementation and checks. **Implemented provisionally, not retail-parity validated.**

## Evidence and confidence

- **Manual:** the game's `Treasure_Planet_eManual.chm`, `Play/Advanced_Controls.htm` (Ship Bar, Ship Selection, Controlling Secondary Ships, Fleet Commands, Right-Click Commands), `Play/Basic_Controls.htm`, `Standard/Options.htm` (keyboard table). Text/images are not copied into this repository.
- **Data:** converted `assets/hud/hud.json`, `content/data/hud/bar.json`, map player formation fields and Mission01–13 rule lists in `assets/maps/mission*/mission.json`. HUD has faction-specific normal/hover/pressed/disabled art, selected slots, health strips, ship icons, status art, formation buttons and offsets. These establish available presentation, not functioning remake controls. TST front-end control labels/rebinding are not battle input semantics.
- **Original game behaviour:** how the original reacts to input and carries out orders, described in our own words.
- **Runtime comparison:** source review, not a new runtime test. Existing local modifications were left intact. No original executable was launched, and no Steam file was changed.

**Confirmed/manual** means explicitly described by the manual. **Confirmed/static** means the behaviour was established in the original game itself, not merely from a string match. **Unknown** means not yet recovered; do not turn it into a default retail rule.

## 1. UI-01 — three distinct states

The original keeps **one selected object**, **one fleet primary/command ship**, and **one camera focus** separately. Selection is not multiselect. A secondary remains captain-controlled when selected; selection alone does not promote it.

Confirmed/static:

| State/path | Established behaviour |
|---|---|
| Selected object | Stores the object identity; notifies deselect/select observers. Focuses the camera if a HUD flag is on **or the same object is selected again**; the flag's user-facing name/default remains unknown. |
| Selected ship | The selected object, required to be a ship (object flag bit 8). This is **not** the primary. |
| Primary ship | The local player's fleet primary, independently of the selection. |
| Secondary list / eligibility | Fleet members after index 0; eligibility is membership in that list, not merely an allied relationship. |
| Camera focus (FocusOnSelected input) | Focus changes camera state; F focuses the selected ship without changing command ownership. |

### Controls and order routing

- **Manual:** mission start selects the command ship; a blue disc marks the selected ship. Left-click an own secondary in the world or its ship-bar icon to select it. The manual describes automatic camera follow on selection, the secondary's name at the top, and unavailable command-ship controls while a secondary is selected. **Static refinement:** camera follow on a new selection is conditional on a flag; repeat selection still refocuses. Whether/how that flag is exposed as a preference is unknown.
- **Primary key / bottom primary portrait:** selects the primary through the common selection path. It selects the primary, not just the camera. Plays `HUD_SelectShip_Primary`.
- **Secondary keys:** each key selects one zero-based slot of the secondary list through the common path. There are **ten slots, 0–9**. Out-of-range slots do nothing, without the successful-selection sound. Successful indexed/bar selection plays `HUD_SelectShip_Secondary`. The bar need not be open for a number key to work.
- **Cycle next/previous:** use the complete local fleet list, **including primary**, and wrap last→first / first→last. They require the current selected object to be in that fleet; they do not repair an absent/foreign selection. Both use the common selection path. Cycling plays no selection sound (unlike primary/indexed selection).
- **World hover/click:** a hostile hit generates primary-attack intent when selected==primary, secondary-attack intent when selection is in the secondary list. Both give an attack order for the **selected ship** with the target/aim position: the ship takes the target, goes under explicit orders and starts attacking. A secondary captain executes the attack; it is not a direct manual weapon-bank click.
- **Manual:** a secondary can receive a destination and attack target, but not a plotted path or manually chosen speed. A move order puts the named ship under explicit orders and gives it a path; the primary's start speed depends on its control mode. This does not establish every world-plane input branch or arrival rule; those remain UI-04 / SIM-01 follow-up.
- **Important click distinction:** hover over the **already selected ship** means focus only; hover over the **primary while another ship is selected** means select it; another eligible secondary means select that one. Thus clicking primary returns selection to it. Focus-only actions on other objects must not redirect orders.
- Selection, cycling and ship-bar keyboard input are all blocked by three HUD states (two of them also block primary/indexed selection). **Unknown:** complete named meaning of all gates; do not equate all three to ordinary pause. Cinematic/modal blocking must be preserved, not bypassed by hotkeys.

### Default-key evidence and conflicts

The manual keyboard table gives primary `'`, secondary 1–9, next `]`, previous `[`, ship bar S, focus-selected F and change-primary P. The game has ten secondary slots; the remake's default table (not retail, chosen for play) puts the primary on 1 and secondary slots 1–10 on 2–9, 0 and `\`; the Backquote key is free for the developer console. The earlier table used Backquote for primary and 1–9, 0 for the secondaries. **Unknown in this pass:** retail primary-key scan-code / keyboard-layout mapping and the tenth slot's default key. Do not claim the manual establishes these defaults. Rebinding should feed these existing `Act` rows, not another hardcoded key path.

The pre-implementation runtime hardcoded **P for pause** and **[/] for simulation speed**, colliding with advertised fleet actions. These collisions are now removed: P and brackets consume the rebindable fleet actions. Pause remains on the existing HUD button / Esc menu; speed remains on the existing 1x–16x HUD button and `--speed`. The physical **Pause key** is an explicitly **non-retail convenience**, also used by the pause smoke driver; it is not a recovered replacement retail default.

### Changing the command ship

**Confirmed/manual:** P is available in skirmish/multiplayer only, not campaign. **Confirmed/static:** in a campaign the key does nothing; otherwise it orders the local player's selected ship to become the command ship. Manual and observation agree; whether anything else sets that campaign restriction is unknown.

The order checks that the candidate belongs to that player's fleet, then promotes it: it moves to the front of the fleet list, and fleet control and notifications are rebuilt:

- The chosen ship becomes index 0. Other entries retain their relative order, so the old primary becomes a secondary and secondary-number indices change.
- Removal/reset clears the promoted ship's formation/related flags and hold-fire (including gun-level flags). Rebuild puts the human fleet's new first ship into direct-control mode and former primary back into AI mode; a no-longer-primary direct-controlled ship has formation flags reset by that mode change.
- Primary- and secondary-fleet-change messages are broadcast. Ship bar subscribes to both, so its membership must rebuild; HUD ownership is not inferred from camera focus.
- Promotion reads the promoted ship's actual speed and maximum speed, keeps a clamped **0..1 speed fraction**, using 0 for near-zero maximum speed. It does not blindly reset a moving candidate to All Stop. Mapping that fraction to retail engine-order labels still belongs to SIM-01.
- The input leaves selection pointing at the same ship. Promotion neither moves the camera nor plays a special sound. Observer-driven HUD effects must not be confused with a guaranteed new camera jump.
- Membership excludes another player's allied ship. There is no explicit already-primary rejection: even the current primary can take the reset/reinsert path. There is no separate sight-distance, class, damage-percentage or tender ban for P. **Unknown:** general list maintenance/destruction checks, pending boarding/docking cancellation, and an extra removal case that depends on the ship's crew; do not assert all damaged/special ships always qualify.

**Script is a separate route:** `Set Fleet Primary Ship` promotes the named Group/Unit the same way; it does **not** go through the campaign-blocked P handler. Missions **5 and 9** use it, including Mission 9's `Players Ships,RLS St Roch`. The owner-transfer details for a candidate from another group are not fully recovered. Do not disable scripted changes just because user promotion is disabled in campaign.

### Selection edge cases still unknown

- Exact replacement selection/primary after destruction, loss by capture, despawn, or an empty fleet; initial no-primary flow (notably Mission 9) and which callbacks clear stale object IDs.
- Ordering after joins/capture besides the confirmed promotion reorder; how hidden/script-ineligible members enter/leave the fleet list.
- Exact per-widget secondary overlay/disabled behaviour, transition timing and off-screen selection feedback. The manual confirms restrictions, but not a complete widget inventory.
- Whether all world-click paths play the same sounds as indexed/bar selection. Selecting itself does not play those sounds.

## 2. UI-02 — secondary ship bar

**Confirmed/manual:** bottom-right toggle opens the secondary list; icons represent secondaries only. A left-side health strip runs from healthy green to damaged red; destroyed/captured ships disappear. Left-click selects/refocuses. The manual's Right-Click Commands section describes context options on world objects; right-click **bar icons** is established by the static handler below.

**Confirmed/static:**

- S input toggles `ShipBar` through **open / close**, with an open state and an animation start timestamp. They play `HUD_ShipBar_Open` / `_Close`. Retail toggle button has its own widget path (`ToggleShipBarButton`), not a world click.
- `ShipBar` subscribes to primary/secondary change messages; receivers **rebuild** it from the secondary list. Population is capped at **ten secondary entries**, not ten including primary. Do not interpret this as a proven global fleet-size limit.
- Layout: two columns, final lone cell centred; available-height-dependent placement and slide offset. It lays out secondary slots independently of the bottom primary icon. Up/down art and overflow-related layout branches exist, but full scroll semantics are **unknown**; arrows alone do not prove a scrolling implementation.
- Draw: the chosen slot is identified by comparison with the selected ship; uses selected-slot background independently of hover/pressed state, type icon from custom info, vertical health clipping and per-ship status art. Health calculation sums the platform's body and section health pools, not crew count or just one sail. Exact accessor-field interpretation and colour/rounding parity need a focused damage comparison before using the remake's aggregate health as identical.
- Left press sets a cell-local pressed latch; release selects only if left release remains inside that latched cell and then clears latches. Pressing outside or dragging out must not issue a world move/selection on release.
- Right click opens/toggles the existing object options menu; not a primary promotion shortcut. Slot hit-testing is separate from selecting that ship as command owner.
- Update closes when its HUD gate or absence of a primary makes it unavailable and records a reopen flag; when the gate clears and a primary exists, reopens if it had auto-closed. Closed/animating state also controls its input window. Do not keep invisible hit rectangles active.
- Converted HUD data includes `ShipBar_*`, `Offset_ShipBar_*`, `ShipBar_ShipIcon_*`, `ShipBar_Selected_SlotBackground`; animation fields are ShipBar 2.0, toggle open/close seconds 1.0. **Data-confirmed only:** the unit/curve of the first value is not confirmed; do not treat 2.0 as seconds without checking the animation evaluator.

**Classic drawing (remake):** the bar stands at the right edge `SHIPBAR_OFFSET_Y_FROM_TOGGLESHIPBAR_BUTTON` above the toggle button: `ShipBar_TopDetail`, one `ShipBar_StretchedCenter` per extra row, `ShipBar_BottomDetail`; slots (`ShipBar_SlotBackground` / `_Selected_` with their hover art) with the `ShipBar_ShipIcon_*` of the class's WOT icon at `Offset_ShipBar_ShipIcon`, the `ShipBar_Health` strip clipped from the top, and `ShipStatus_Icon_Docking/Boarding_*`. PROVISIONAL: column spacing and the 51 px row pitch are read from the art; no slide animation or arrows. The Fleet Commands window is a `FormationBar_*` frame as wide as the main bar, top at `MainBarExtension_TopLeft_Offset_From_MainBar_TopLeft`.y, formation icons from `Offset_FormationBar_Icons`, then attack and hold-fire `Offset_FleetHelpBar_Icons`.x further (PROVISIONAL: no retail capture of the open window).

**Unknown:** status-icon priority when multiple relations coexist (dock, board, held position, tow), all health-strip colour thresholds, tooltip/name formatting, overflow/scroll input, and capture/hidden-member filtering before the list getter. The existing primary status path is reusable but not proof that every secondary status uses the same precedence.

## 3. UI-03 — fleet formation commands and following

### Controls, hold and feedback

**Confirmed/manual:** the bottom Fleet Commands button opens the window. Six formation buttons, left-to-right **Line Abreast, Echelon Left, Echelon Right, Column, Diamond, Convoy**. Choosing one assembles secondaries around/following the command ship; active button is yellow. Repeat click disengages. An individual secondary move order releases that ship from formation. Two more buttons order secondaries to attack the primary's target and to cease fire. Position-lock in a secondary's options menu is a separate behaviour: it may fire but does not pursue/retreat/respond to fleet commands (UI-05).

**Confirmed/static:**

- A formation-bar click gives a **set-formation order**: player, formation type, hold yes/no. Open/close use separate state/timestamps and `HUD_FormationBar_Open/Close`; click plays the sound before dispatch.
- Click a **different** type: hold=true. Click the current type: invert the all-held test, which returns whether **all secondaries** currently hold formation. If even one left, clicking that same type reassembles the fleet instead of releasing the rest. Empty/primary-only fleet returns all-held=true; repeat-click therefore sends hold=false, harmlessly with no follower loop.
- The order stores the fleet type, recalculates the layout when members exist and the type is not None, then sets hold. Hold is **per secondary**, never applied to the primary. Enabling clears the ship's current activity before setting hold=true; disabling ends formation following if active. Formation type is retained when hold=false; disengaging is not equivalent to selecting None.
- Button art is active only when its type matches **and all secondaries hold**; a detached secondary removes the fleet-wide yellow indication even while others still follow. Selection alone does not clear hold.
- **Start of a skirmish (read from the code and the shipped map files, not watched):** each fleet gets its map slot's formation type and its ships stand in their spots, but hold is off for every ship. Only the first formation-bar click or a script rule turns hold on, so no escort keeps formation at the start; escorts pick their own targets.
- A move order stops that ship's formation following and clears its hold; other followers are untouched. Docking, towing and boarding orders (and some others) also release formation. A fleet attack can keep the ship **attacking while in formation** when hold is set, rather than forcing all attacks to detach. Do not collapse every explicit order into the same release rule.
- **Fleet help order:** attack the primary's target, hold fire, or resume fire. Hold-fire is a separate fleet / per-ship flag plus gun flags; the cease-fire button toggles hold/resume from the current state. Attack passes the primary's current target and an attack order to secondaries when a valid target exists. Targetless attack cannot invent a target. This is not hold-position and not hold-formation.
- **Mission rules:** `Set FleetFormation Type` takes Player Name, type string **and Hold Formation**, recalculates the layout and sets hold the same way. `Set Fleet Hold Formation` changes hold without changing type. These operate on the named fleet, including AI fleets, not only the human's selection.

### Layout and following

Formation types:

| Enum | Name | Confirmed construction before assignment post-pass |
|---|---|---|
| 0 | None | No generated layout. No formation-follow eligibility (requires nonzero type). |
| 1 | Custom | Records existing member positions relative to leader; does not replace them with LineAbreast. |
| 2 | LineAbreast | Leader at origin; member i uses slot max(i−2,0), alternating port/starboard steps of R+30. |
| 3 | EchelonRight | Chain from slot i−1, starboard-axis direction rotated −35°, step R+30. |
| 4 | EchelonLeft | Mirrored +35° chain from slot i−1, step R+30. |
| 5 | Column | Chain from slot i−1 aft along leader's forward axis, step **2R+30**. |
| 6 | Diamond | Alternating signed starboard-axis steps rotated ±35°, relative to max(i−2,0), step R+30. Do not substitute a generic four-point diamond. |
| 7 | Convoy | Same alternating construction, but ±45°, step R+30. |

R is the **largest retail member size field**. The measured Diamond slot (below) puts R at about 17 for a Man-O-War, its WOT bounding-sphere
radius, so the remake uses each class's bounding-sphere radius. Geometry is planar (z component cleared); slot 0 is leader position. Angles are 35° / 45°; spacing constant is 30. Direction signs here describe the original game axes (x starboard, y forward, z up), not Bevy yaw signs. Check those transforms when implementing.

The layout stores **leader-relative distance and angle**; reconstructs a slot from the leader's current pose. Thus slots rotate and translate with the leader, not fixed lateral offsets along every route point. A post-pass (except Custom and Column) swaps slot assignments using a distance/heading-cost calculation. The generated geometry is recovered, but **exact member-to-slot assignment/tie behaviour is still unknown**; do not freeze ECS iteration order as retail slot order.

After the layout (every type except Custom and Column) the slots get one swap pass, unchecked against play and not yet
measured. For each slot i from the second, the member, leader included, that fits that slot's point best (lowest index on a tie)
swaps its own slot with slot i if it fits the point strictly better than its own. Fit = 50 falling to 0 over an angle of 0..pi
between the member's heading and the leader's, plus 50 falling to 0 over a distance of 0..500 units from the member's current
position. So which ship takes which slot depends on where the ships are when the formation is ordered, not on roster order.
One pass, no repeat until stable.

Formation following checks fleet/type/membership, gets the current slot, adds a leader-velocity look-ahead, and chooses speed according to slot/heading conditions and leader/follower limits. It supplies a movement path and normalizes the desired speed against follower maximum speed. This is continuous following, not a one-off spawn arrangement or cloned group waypoints. Attacking in formation combines formation movement and attack handling.

**Measured (retail, Diablo Strait, Easy; one Cutter in a Diamond slot behind a stationary Man-O-War, 30 Hz logs):** the follower starts
moving about 5 s after the order, spends ~3.5 s at 1-1.8 units/s turning to face its slot, then runs at full speed (Cutter ~9) and holds it
until ~4 units from the slot, then stops dead (8.5 -> 2.1 -> 0 within 1 s, arriving at 0.0 units). There is no proportional slow-down on the
way in. In the slot it matches the leader's speed (2.3 with the leader at Ahead Full) and keeps its leader-relative offset within a few
units. The slot itself sat 46.7 units from the leader at 31 degrees off the stern for the second member (35 degrees nominal; the member
size R behind the spacing is therefore about 17 here). Remake: `follow_speed` (full speed beyond 4.5 units, then the leader's speed),
Speed is gated by heading: the Cutter held ~1.7 units/s (0.19 of its ~9 top speed, rising from 0 as it accelerates) while its heading
error to the slot was above about 4 degrees, and jumped to 6-9 once the error fell below that (error 45 -> 4 degrees in 3.5 s; speed 1.8 at
7.5 degrees, 6.3 at 3.7). Second run, leader sailing a continuous turn at ~4.2 degrees/s (speed 2.3, turn radius ~31): the follower's heading
error stayed at 76-145 degrees and its speed fell to 0.9 and lower, so it did not hold its slot through the turn (it ended up ahead of the
leader after a half circle); on the straight leg before it, its offset drifted ~11 units sideways over 60 s while its speed equalled the
leader's. **Re-plan cadence (measured):** a held follower reissues its movement path every **4.2 s** (events at 130.0, 134.2, 138.4, 142.6, 146.9,
151.1, 155.3 s and again at 193.8, 198.0, 202.2 s; the logger updates every 34 ms there, so it is not a sampling artefact). At each re-plan its
speed drops to exactly 0.00 for ~0.3-0.5 s and ramps back up (to 0.9 on those legs), only while it is off its slot: on a straight leg with
the slot reached there were none. A formation order is therefore picked up at the follower's next re-plan, 0-4.2 s later, and the follower
then needs ~3.5 s to turn and accelerate: the ~5 s "reaction" first measured is that wait, not a fixed latency. Remake: `REPLAN` = 4.2 s,
`FleetPilot::replan_in` free-runs for every member; a held follower with no plan yet does not move. The speed-to-zero restart at each
re-plan is not modelled. PROVISIONAL (inferred, not fitted): between re-plans the follower aims at the slot as it was at the last
one, carried along at the leader's velocity then (`SlotPlan`), which tracks a straight leader exactly and a turning one poorly, as
observed. A least-squares fit of that model against the turn run did not separate it from "aim at the live slot" (both ~10 degrees off,
best offsets at the edge of the search grid, ahead of the leader), so the aiming rule during turns is still open.

**Follower speed (read from the original's formation routine; one point confirmed by the run above).** Each think, a held follower
works out a wanted speed and passes it on as a share of **its own top speed at full throttle**, clamped to at most 1. Full throttle is
the Emergency order (the order buttons send 0.25, 0.5 and 1 of full throttle for Slow, Full and Emergency), and the top speed carries
the follower's own damage, crew and order factors. So a follower closes on its slot at its own Emergency speed (the Cutter above ran
~9, twice its Ahead Full of 4.53: this is the confirming value) and can keep up with a leader at Emergency as long as its own Emergency
speed is not lower. The wanted speed:
- the leader is docking: 0;
- *catching up* (the follower is behind its slot, more than 90 degrees off the leader's heading seen from the slot, and heads within 90
  degrees of the leader; or it is more than 300 units from the slot) and *not in the slot* (farther than two of its own bounding radii):
  its top speed; catching up and in the slot: the leader's speed;
- not catching up, in the slot: 0.9 x the leader's speed;
- not catching up, not in the slot: 0 (it stops) when its heading is within 5 degrees of the leader's; otherwise 0.1 x its top speed,
  aimed at a point ahead of itself along the leader's heading.
The follower aims at its slot in the leader's current pose plus 30 s of the leader's velocity. A share under 0.001 stops it (throttle and
rudder 0). Remake: the helm's formation routine (`helm/steer.rs`) divides by the follower's Emergency speed (order Emergency above its Ahead Full) and
`follow_speed` keeps its measured shape (full speed to 4.5 units, then the leader's speed; 0.2 of top speed while turned more than 5
degrees off). PROVISIONAL / open: the 0.9 and 0.1 speeds, the stop when ahead and aligned, the two-radii slot test and the 30 s look-ahead
are not built; the run above stopped 4 units from its slot, which a two-radii test (about 34 units for that member size) does not explain,
so the slot test's radius or the follower's own arrival stop needs reading first. Scripted mission followers ("Group to follow path")
use path following, not this routine; their speed is not covered here.

Not modelled: how the original aims during a turn (look-ahead on the leader's velocity is documented from the static side only).
Remake: `follow_speed` gates on a 5 degree error with a 0.2 throttle, turn-in-place and the start delay come from the shared ship model (the delay is not modelled, PROVISIONAL). One run, one follower; whether
the controller treats the leader's turns with a look-ahead is not yet separated from this data.

**Unknown:** collision/path-planner interplay, member reassignment after casualty or primary change, whether every position-locked ship is excluded by each fleet command, and native size-field equivalence. These are calibration tasks, not a reason to implement None/Custom/Column as LineAbreast.

### Mission evidence that needs real consumers

Mission 1 requests **Diamond and Convoy with hold=true**, later None/false. Column appears in 3–5,7,10; EchelonRight in 4,11; EchelonLeft in 11; LineAbreast in 9; Custom in 5–7,11,12. Separate hold actions occur in 3,5,9,11. Mission presence does not prove a new blocker or invalidate the completed manual Mission 1 playthrough. It proves universal LineAbreast/35-unit route offsets are not the requested behaviour.

## 4. Pre-implementation runtime comparison and change scope

This table is the historical source audit used before editing. The three items were Missing then; implemented paths and remaining limits are recorded in §6 below. Artwork or exported formation strings alone did not close them.

| Runtime path | Current state / mismatch |
|---|---|
| `bindings.rs` | Primary, ten Secondary, NextShip, PrevShip, ShipBar, FocusSelected and ChangePrimary exist as rebindable rows; no fleet input consumers. P and brackets conflict with hardcoded runtime actions. |
| `view.rs` | World input always mutates `Single<Ship, With<PlayerShip>>`; enemy clicks populate one global Target, own ships are tested for docking rather than selectable fleet membership. `Orbit.focus` is already independent, but there is no selected-ship identity. |
| `panels.rs`, `classic/panels.rs` | Bottom primary portrait clears camera focus only; weapon toggle/panic/gun handlers work. Fleet formations is decoration; no secondary list model/input/formation actions. Controls/gauges stay bound to PlayerShip. |
| `ship.rs`, `combat/mod.rs` | PlayerShip exempts direct-control ship from skirmish AI; other ships use generic AI. Global Target is shared by player-side firing (with mission-specific target overrides), not independent player-issued secondary targets. No per-follower formation/hold state. |
| `scenario.rs`, `campaign.rs` | One spawn-selected PlayerShip marker, skirmish always LineAbreast. Each player has its own Side (allies are allied in the alliance table); the Side is a ship's one owner and its fleet key, and `FleetMember` holds only its roster order. Missions without a primary get a stand-in. |
| `rules/eval.rs`, `rules/systems.rs` | Primary/hold actions accepted as no-ops; formation-type warns. Group paths use fixed 35-unit per-ship offsets, not continuously leader-relative slots. Rule `Unit.primary` and HUMAN CONTROLLED COMMAND SHIP matching read PlayerShip. |
| Lifecycle/ownership consumers | PlayerShip also drives outcome, camera fallback, HUD skin, primary audio, docking and boarding actor queries, collision handling, course, world navigation, radar/starmap, briefing and mission NIS helpers. Capture changes owner/side; selection/primary loss must not leave stale references. |

Source-review reach list for later changes: `bindings.rs`, `view.rs`, `panels.rs`, `ship.rs`, `combat/mod.rs`, `scenario.rs`, `campaign.rs`, `rules/eval.rs`, `rules/systems.rs`; audit existing PlayerShip callers in `audio.rs`, `boarding.rs`, `briefing.rs`, `collision.rs`, `combat/asteroid.rs`, `course.rs`, `docking.rs`, `options_menu.rs`, `sprites.rs`, `starmap.rs`, `classic/world_hud.rs` and the views. Keep state/input shared; views draw shared descriptions. Reuse existing targeting, docking, options-menu and status helpers, not a second fleet simulation.

## 5. Ordered implementation / acceptance checklist

Implementation followed this order; §6 records the completed paths and explicit fallbacks. Retail-key/modal/loss recovery, controller calibration and the final retail / full Mission 1 acceptance are **not** claimed completed by remake tests.

1. **Settle blocking seams before wiring keys.** Recover retail primary/slot-10 default-key mapping, modal gates and selection/primary-loss callbacks; decide which existing pause/speed shortcuts must stop colliding. Establish own-player/fleet membership at skirmish spawn (separate from Side). Test own vs allied vs hostile and stable roster identity/order. Do not expand scope into multiplayer.
2. **Separate selected, primary and camera state in the shared model.** Preserve PlayerShip's command-owner meaning until each caller is audited; selection must not move that marker. Handle startup, empty fleet, stale/despawn/capture selections, leave/restart and mission stand-in handoff explicitly. Test that focusing an enemy never redirects a ship order or changes mission primary.
3. **UI-01 selection and order routing.** Consume Primary/Secondary/Next/Prev/FocusSelected through Bindings; own-world hits, portrait and bar must converge on the same selection operation. Primary retains manual path/speed/bank controls; secondary gets captain destination/attack, independently of the primary Target. Verify out-of-range slots, wrapping with one ship, repeated selection, focus preference, hidden HUD and UI-click blocking. Draw selected disc/name and restricted controls in both presentations; preserve appropriate sounds.
4. **UI-02 complete ship bar.** Shared open/closed/auto-hidden state and roster; classic uses existing faction art/metrics. Primary excluded; selected/hover/press states distinct, health/status updates, casualty/capture removal, ten-slot keyboard agreement, left press-release and right options menu. Probe overflow and status priority before claiming them exact. Test roster rebuilding after promotion/capture; smoke at two window heights and after restart with each presentation.
5. **UI-01 command changes and mission action.** Promote only eligible fleet members for user input; campaign key is disabled but scripted action still executes. Reorder roster, change manual/AI role, preserve normalized current speed and update primary-bound HUD/mission consumers. Resolve cross-group SetShipAsPrimary semantics before translating owner state. Tests: promote moving/stopped secondary, already-primary candidate, ally rejection, P in campaign, and synthetic Mission 5/9 action dispatch without a new stand-in left commanding the fleet.
6. **UI-03 formation data and shared command semantics.** Implement all eight type names, None vs retained-type/hold=false, Custom capture, six generated layouts and separate hold switch for *any named fleet*. Test generated slots at rotated headings and mixed sizes; obtain exact native size/slot-assignment policy or label approximation provisional. Replace universal LineAbreast at spawn and remove fixed path-offset stand-in only as real followers take over.
7. **UI-03 continuous following and detach/rejoin.** Primary is leader; followers maintain leader-relative slots, with evidence-backed speed/path control. Implement per-member hold, secondary move-only detachment without releasing siblings, same-type partial rejoin, docking/tow/boarding releases and attack-in-formation. Keep position-lock and hold-fire distinct. Tests: turn/move/stop leader, slower/damaged member, single detached member, None, one-ship fleet, casualty/capture and leader change. Calibrate unresolved constants before marking retail movement parity.
8. **UI-03 functional Fleet Commands panel.** Six buttons in manual order; yellow iff matching type/all-held; repeat-click and partial-rejoin semantics; attack-primary-target and hold/resume-fire controls use shared handlers. Test targetless fleet attack, no effect on primary's firing, modal blocking and action/animation hit rects. Visual reference comparison is still required; do not infer timing from names alone.
9. **Acceptance and closeout.** Run `tools/check.sh` once for implementation changes and ECS/UI smoke. Scenario: own command ship + ≥3 secondaries + a separately owned allied fleet + enemy; select each route, focus elsewhere, issue independent orders, promote in skirmish, rejoin all six formations, cease/resume fire, remove/capture a member, restart/re-enter. Add synthetic Mission 1 Diamond/Convoy/None and Mission 5/9 primary actions; then normal Mission 1 replay. Update UI-01/02/03 only for checks actually completed; runtime smoke/unit expectations alone are not an original-game comparison.

## 6. Shared implementation and validation record

### What landed (UI-01/02/03)

- **State and ownership first:** `ship.rs::Fleets` keeps one selection and stable ordered named rosters; `PlayerShip` remains the command/direct-control marker and `Orbit.focus` remains camera-only. A ship's fleet is its owner's (`Ship::side`, one side per player); `FleetMember` keeps its roster order. Selection never moves the marker. Initial selection is the primary; hidden mission members retain membership (world picking still rejects hidden objects).
- **Callers audited:** targeting/fire and destruction, camera/debug HUD, primary skin/gauges/audio, course/collision, radar/starmap/world navigation, briefing/NIS, options-menu/docking/boarding actor resolution, scenario outcome/restart/exit, campaign spawning and `Unit.primary` matching. Primary-bound consumers retain that meaning. The selection disc/name and target chevrons follow selection; objective navigation stays command-bound. Options-menu focus can look at an enemy without redirecting orders. User docking/boarding/towing messages carry the selected actor explicitly; script `None` actors still resolve the command ship.
- **Selection input:** existing Bindings drive primary, ten indexed secondaries, wrapped next/previous (including primary), F and S. Portrait, world own-fleet hit and bar selection share `Fleets::select`; repeat selection refocuses. Successful primary/indexed/bar selections use existing sounds; cycles are silent. New-selection camera follow uses the manual's default, pending recovery of the original preference flag. Existing cinematic/rule lock, in-game overlay, star-map and options-menu gates are honoured. World orders ignore UI clicks.
- **Orders:** primary retains engine orders, manual course and bank/panic controls. A secondary gets one captain destination (no Shift-plotted path or user engine order) and its own attack target. Formation move releases only that secondary; attack can retain formation. Existing skirmish/mission captain AI and combat handle attacks; no second fleet simulation was introduced. Secondary selection hides the manual weapon panel and gates both views' engine controls. Engine dial/tab input is shared in `panels.rs`; the views only tag/draw those controls. Full retail per-widget overlay inventory remains unvalidated.
- **Ship bar:** one shared open flag and model, primary excluded, ten displayed secondary cells, two columns / centred final cell, independent selected/hover/press state, selected name, aggregate health and docking/boarding status. Casualty/capture/promotion rebuild membership. Left press must release over the same roster entity; dragging out or a hidden bar does not select. Right release requests the existing options menu, not promotion; its dock eligibility reuses the world picker check. The open preference survives automatic modal/no-primary hiding and reappears when available. Classic uses converted slot/icon/formation art; remaster draws the same shared state/actions.
- **Manual camera timing:** `view.rs::input` uses `Time<Real>` for keyboard rotation/zoom, keeping the existing 1x rates at every simulation speed and while paused. Mouse drag/wheel remain pixel-based; scripted NIS camera timing remains simulation-driven. Regression runs the actual input system at 1/2/4/8/16x and paused with identical yaw/zoom changes. Gate: 195 Rust / 74 Python tests, seven skips; Classic 16x startup smoke `local/camera-realtime-16x.png`. Interactive feel still needs owner confirmation.
- **Promotion:** eligible living own members only for P, never merely same-side allies; P is disabled in campaign but `Fx::Primary` dispatch is not. Promotion moves the candidate to index 0 while retaining other relative order, swaps manual/AI roles, resets candidate hold/hold-fire, keeps selection on it and does not move the camera. A continuous 0..1 command fraction preserves the candidate's speed; this is separate from `Ship.cap` (mission throttle limit), and later manual engine orders replace the fraction. Primary-bound HUD/rule consumers see the new marker. Script handoff removes an obsolete stand-in command ship.
- **Formations:** all eight names have real consumers; six buttons are in manual order. None disables following; disengaging retains the type. Custom captures current leader-relative positions; generated layouts implement the recovered chains, ±35°/±45° and R+30 / 2R+30 spacing. Map spawn uses its formation enum instead of universal LineAbreast. Named-fleet type and separate hold rule actions work for AI fleets too. Group paths no longer use the fixed 35-unit offset stand-in: held followers continuously reconstruct their slots from the current leader pose.
- **Per-member following and commands:** hold belongs only to followers. A matching button releases only if all secondaries hold; a partial fleet reassembles. Yellow feedback likewise requires matching type/all-held. Busy docking/towing/grappling/boarding actors detach without releasing siblings; those routines retain movement ownership. Fleet attack copies only a valid primary target and can attack while following; targetless attack is a no-op. A script's attack order (`GroupA to attack GroupB`) on a held follower names its target the same way: the formation keeps steering it and it fires from its slot (#288; Mission 1's small ships hold a Diamond while ordered to attack the pirate schooner). PROVISIONAL: a held follower picks no target of its own; whether the original's does is not read. Cease/resume fire affects secondaries, not primary, and is not formation or position lock. UI-05's position-lock placeholder is unchanged.
- **Lifecycle:** reconcile removes dead/despawned/transferred members, stale selections and invalid captain targets; stale destroyed/despawned camera focus clears. Restart and battle exit reset fleet/UI/target/focus state; the next scenario selects its new command ship. A capture changes the one owner (the side), so the ship joins the captor's fleet.

### Several human players (remake, #369 phase 2; PROVISIONAL)

The original's multiplayer fleet rules have not been observed. Until they are, the remake applies its single-player rules to each
human player separately:

- **One command ship per human.** Each human player commands one fleet (its lobby slot's) and has one command ship in it, the
  ship that player steers directly (`commands::Commander`). An order is direct only when it names its sender's command ship;
  to any other ship of the sender's fleet it is a captain's order. Selection, camera focus and the view's marker (`PlayerShip`)
  belong to the player at this machine only.
- **Fleet orders act on the sender's fleet.** Formations, Attack and Cease Fire command the fleet of the player who gave them.
  P promotes a ship of the sender's own fleet only, and only the local player's selection follows it.
- **Who counts as `Captain_Human`.** Each human's command ship is under human control (the rules' `HUMAN CONTROLLED COMMAND SHIP`,
  `Set Group/Unit AI Captain` with `Captain_Human`); every other ship, a human's secondaries included, has a computer captain.
- **Who counts as a human player.** A ship belongs to a human player when a person plays its fleet (the lobby slot's), on any
  team; an allied computer fleet on the same side does not. Keyed on it: a human's ships never dock for repair or explore on their
  own, the difficulty factor on fire and ramming (one match-wide difficulty, [movement.md](movement.md)), and victory's "no
  human-controlled ships remain". This is the original's split: a human *captain* per ship, the command ship only, and a human
  *player* per owner.
- **Orders follow ownership (remake rule).** A command naming a ship is dropped unless its sender's fleet owns that ship now, so a
  ship captured by boarding takes its new owner's orders at once, and every machine drops the old owner's alike. The original
  checks only that the named objects still exist; its interface alone limits what a player can order. Single player is unchanged.
- **Hand-over.** When a human's command ship sinks or is captured, the first living ship left in that player's fleet becomes the
  command ship (fallback 2 below, for every human). A fleet with no ship left has none.

### Explicit provisional fallbacks / remaining work

1. Backquote / 0 stay the existing rebindable defaults; the manual's apostrophe and the original tenth-slot default remain unresolved. Camera follow is always on for a new valid selection; no speculative preference/rebinding framework was added. Existing named modal gates are used, not a guessed mapping of all three retail gates.
2. On primary loss, choose the first living remaining own member as command ship; an empty fleet has no marker/selection and loses a skirmish. Captures/joins start detached and inherit the fleet cease-fire flag. Hidden members retain roster membership. These are safe remake lifecycle policies, **not recovered retail replacement/filtering rules**.
3. Cross-group scripted promotion explicitly transfers the candidate into the local owner fleet; other source-group members remain there. Synthetic Mission 5/9 dispatch and stand-in retirement work, but general retail resolver/transfer semantics remain unknown. Existing docking/boarding relations are retained during promotion (busy routines still own movement); retail cancellation semantics need recovery.
4. Retail size/accessor equivalence, optimal member-to-slot assignment, casualty/custom-slot reassignment and tie policy are not recovered. Use converted section-box radius and stable roster assignment; Custom/Column are not substituted with LineAbreast. Generated slots rotate correctly in Bevy coordinates. Speed fraction uses the remake's current effective maximum (damage, mission cap and sail-energy factors), separately from the script cap; retail accessor/engine-label equivalence still needs SIM-01 comparison.
5. Following uses a bounded proportional catch-up controller (`leader speed + 0.15 × slot distance`, follower maximum clamp, existing damaged movement / collision integrator). No guessed retail look-ahead or heading thresholds are claimed. Captain movement preserves its current altitude because the shared integrator has no vertical thrust; move arrival holds near the planar destination. Exact arrival, slow/damaged member convergence and collision/path-planner calibration remain provisional. World secondary attack retains hold, pending the complete task-1 versus task-2 distinction.
6. Bar/modal transitions are immediate and input is gated; retail slide curve/durations are not invented from data names. Display is capped at ten (not a global fleet limit); no unproven overflow scrolling. Health sums clamped remake core/section pools and uses continuous green→red; retail rounding/thresholds need comparison. Status fallback is docking before boarding (including being boarded), with text feedback rather than a recovered full secondary status animation/priority inventory. Tow/held-position status art, exact faction metrics/tooltips and restricted-widget disabled art remain to validate.
7. The original formation-click sound pool is unmapped; use available `HUD_ShipBar_Select` explicitly provisionally. No new retail assets were generated or original program/install files used.

### Checks actually run

- `tools/check.sh`: rustfmt, strict Clippy, **149 Rust tests**, **68 Python tests (6 install-dependent skips)** passed. New/extended regression cases cover secondary selection without promotion, own versus allied eligibility, moving/stopped/already-primary promotion and separate mission cap, campaign P rejection/script acceptance, selected captain orders while camera focuses an enemy, rebound/indexed/wrapped keys, bar release/drag/hidden/right-menu behavior and ten-slot/keyboard agreement without a fleet-size cap, all-held feedback, all layout names/rotated following/Custom, per-secondary move/attack/detach/rejoin, busy tow detachment, targetless fleet attack, cease/resume excluding primary, capture membership and destruction/despawn/empty/restart cleanup.
- `--script fleet` ECS/UI smoke **in the classic view**, with a command ship + three secondaries + separately owned ally + enemies. Uses real shared binding handlers, projected world-click attack/move orders (including camera focus on an enemy), and widget markers for promotion, all six formation buttons, partial rejoin, cease/resume and bar right-click object-menu opening / repeat toggle; asserts restart, F10 exit and same-map re-entry. Window resize exercises **1024×600 and 1280×720 logical sizes**; screenshots `local/fleet.png` and `_late.png` were inspected. This checks remake wiring/layout, not a retail reference. Logs still contain entity-despawn and empty-mesh warnings; passing assertions do not certify a warning-free runtime.
- `--mission 5 --script fleet-primary` (classic) and `--mission 9 --script fleet-primary`: synthetic World Initialize → `Set Fleet Primary Ship` goes through the **actual rule evaluator/ECS dispatcher**, with exactly one command marker, selected candidate and no commanding stand-in. These replace rules for the check; **not normal Mission 5/9 playthroughs**.
- Mission 1 `--script briefing-skip`, frame 180: opening handoff / ECS smoke passed. `--script pause-restart`, frame 90: Pause freezes virtual time and restart resumes it in an isolated run. Campaign smoke uses scratch `XDG_DATA_HOME`.
- Combined pre-commit validation after lifeboat integration: `tools/check.sh` passed **159 Rust tests and 72 Python tests (6 skips)**. Classic fleet smoke passed. An intermittent fleet smoke failure (`secondary world attack must reach its captain`) passed on retry and is unresolved. Mission 1 pickup and Mission 2 player/Lady J pickup scripts all passed using scratch saves. Normal-combat and retail parity remain unvalidated.

**Still not checked:** normal-combat full Mission 1 replay after this batch, long-running formation convergence/collision cases, physical pointer/reference comparison of every world/bar gesture, and original-game visual/interaction parity. The original installation was neither run nor modified. UI-01/02/03 are **Provisional**, not closed or retail-parity validated.
