# Skirmish setup: lobby, fleet types, fleet assembly (original + data findings)

Sources: `World/*.twt` WorldInfo and player lists, `Screens/*.tst`, WOT ship properties and observed behaviour of the original game,
described in our own words.

## Map data (TWT)
- `MustAssembleFleet`: false = **historical** map, true = **open** map (the original also stores it with the lobby state).
- `Team List`: per team a name id, a **Race** and a **Race Lock** flag. Race values: 0 Navy, 2 Pirate, 3 Procyon, 4 none/other.
  Open team maps (Red Rover, Border Dispute, Convoy Raid, Mousetrap) have locked races; open free-for-all maps (Diablo Strait,
  Dragon's Nest, Shadow Dance, Zemyatin) have no team list and every player is race 4: the player must choose a fleet type.
  Some historical maps are unlocked (Ambush, Bayle's Stand, Iron War) and some locked (Locusts, Storm Front, The Maw).
- Player list: name, race, team index (-1 = alone), `IsPlayable`; non-playable entries are bases/asteroid owners.
- Historical maps pre-place ships (`Ship_*` world objects with a `PlayerIndex` = index in the player list). Open maps place none.
- Ship property `Ship Race` (Navy/Pirate/Procyon/Civilian) and `Victory Point Cost` (the economy; not used yet).

## Screens
- Ships / Crew / Arms: the engine draws the four gold panels over the scenery `menu/gamelobby.png` instead of showing `menu/shipscreen.png` (whose
  pixels carry them, so they grew away from the widgets on wide windows). Rects measured on that picture's 800x600 part (PROVISIONAL): fleet list
  panel x 23..459, y 38..471; information panel x 482..776, y 38..506; slot bar panel x 25..459, y 477..560; list box x 44..440, y 89..425 with a
  lighter band over y 375..425; information box x 492..768, y 117..283. The engine-drawn rims are thicker than the picture's, so the drawn panels
  stretch 3 to 4 units beyond those rects (top 35, bottom 473 / 508 / 562), the list box is x 40..444 and the information box x 496..766, and the list scrollbars
  stop at y 497, to keep the retail-placed buttons and text clear of the rim. Colours and radii: `data/hud/theme.json`.
- Skirmish Game Lobby (`Skirmish Game Lobby.tst`): Assemble Fleet, I'm Ready, Launch Game, Abort, Map Information, chat, a player
  list area (233,155)-(795,445) drawn by `LobbyPlayersList_Button` (draw), backdrop texture `GameLobby`.
- The player list draws one row per player with four cells: name, state (open/closed/computer/human), fleet type (string
  ids FLEET_NAVY/PIRATE/PROCYON, "Please Select A Fleet Type" when none) and team; the editable cells depend on the lobby mode and on
  host/ready flags. Column titles use the Players / Race / Team strings.
- Ship Selection Screen (`Ship Selection Screen.tst`, backdrop `ShipScreen`): tabs Ships/Crew/Arms, a ship viewport, Ship
  Information, Ship Victory Points, Ship Types Available (scrollable list), Add, Drop, Auto Assign, Fleet Select (the fleet being built),
  Load/Save Fleet. Launching without a fleet gives "You must select a fleet to continue."; changing fleet type resets the fleet (a team change does not, see the Lobby notes).
- Ship Types Available (`ShipSelectionScrollableTextList`, populate): walks every registered entity type and lists the ship
  types whose `Ship Race` equals the player's fleet type. No other filter was found there.

## Measured on the original (2026-10, headless retail runs)

**Create Skirmish screen.** Victory Points slider: 50 to 1000 in steps of 10, default 300. Fleet Size Limit slider: 1 to 10, default
5. Each is a round arrow button either side of a short track with a knob; the label above reads "Victory Points : N" / "Fleet Size
Limit : N". The lobby repeats both numbers (left panel) and the Fleet screen's "Current Victory Points" starts at the limit. The budget
is the same for every side (the computer builds its fleet inside it, so a lower limit picks cheaper classes: issue #80).

**Team column on open team maps.** With two fleets per side (Border Dispute: Navy, Procyon, Navy, Procyon) the original shows the plain team
name on every row ("Navy", "Procyon"), no A / B letters, and gives each fleet its own flag. Slot order alternates the sides. Historical maps
keep the letters.

**Lobby on an open map.** You alone; the other seven slots start *Open*. Each slot's player cell is a pull-down: a Computer slot lists
Computer / Open / Close, an Open slot Open / Close / Computer (the current value first). A slot turned back to Open or Closed shows no
fleet or team. *I'm Ready* is always greyed in single player. *Launch Game* (read in the original's code, 2026-12-07) is enabled
when all three hold: some row is a Computer; on an open map your fleet has at least one ship; and some row has a team different from
the first row's (yours), rows with no team (Open, Closed) not counting. On a historical map the last two always hold. Checked on
Border Dispute with a fleet: a Navy computer beside you leaves it greyed, adding a Procyon computer enables it.
- Free-for-all maps (Diablo Strait ...): your fleet type starts as Navy, team 1. The fleet cell is a pull-down (Navy / Pirate /
  Procyon) and the team cell a pull-down of Team 1 to Team 8, for you and for computers alike. Read in the original's code and
  checked on the lobby (2026-12-07, a computer put in row 4 first came up Navy, Team 4, Navy flag 4 of 10):
  - A row turned into a Computer takes its map player's team, or when the map gives none (every free-for-all map), the team with
    its own row number (row 1 = Team 1), whoever else is on it. Its fleet type is its map team's race when that team locks the
    race, else Navy, Pirate, Procyon by row (row 1 Navy, row 2 Pirate, row 3 Procyon, row 4 Navy again). Its flag is the flag with
    its own row number among its fleet type's ten. Its fleet is built then.
  - Changing a row's fleet type puts it on the flag with its row number among the new type's ten; a computer's fleet is rebuilt,
    your own fleet, crew and arms are emptied.
  - Changing a team on a free-for-all map changes only the team: fleet, fleet type and flag stay (checked: a two-ship fleet stayed
    after Team 1 to Team 3). Only on a map whose team list locks races does a team change bring the team's race, and with it
    the fleet type reset above.
  - Nothing keeps two fleets of one type off the same flag: computers differ only because their row numbers differ, and your own
    picker offers all ten (checked: you can fly the flag of a Navy computer in row 7).
- The map flag *Is Alliance Change Allowed* is what unlocks those pull-downs: true on exactly the free-for-all maps (Diablo Strait, Dragons' Nest, Shadow Dance, Zemyatin), false on every team map (checked against the lobby on both kinds).
- Team maps (Border Dispute ...): fleet and team cells have no pull-down for anyone; the team column shows the map's team name
  (Navy, Procyon ...) and the fleet type is the team's race.

**Fleet screen (Ship Selection Screen).** It opens blank: no ship info, no preview, *Add*, *Drop*, *Crew* and *Arms* greyed;
*Auto Assign*, *Load Fleet*, *Save Fleet* and the next arrow are live. Clicking a hull type in Available Ships shows its info and
the 3D preview and enables *Add*. Adding puts it in the next free fleet slot, selects that slot (info and preview now show the fleet
ship, the list highlight stays) and enables Drop, Crew and Arms. The slot bar shows five slots at a time with scroll arrows even when the
limit is higher. "Current Victory Points" falls by the ship's cost on Add. Leaving with points unspent asks "You have N victory points
remaining. Would you like to continue?" with Auto Assign / Cancel / Continue.
- On a campaign map (the map's campaign flag) the original turns Auto Assign off on the Crew and Arms screens (#939). The remake
  draws it greyed out there (`FitView::auto_assign`); PROVISIONAL: whether the original greys it or hides it is not known.
- *Auto Assign* (the same button on the Ships, Crew and Arms tabs) on an empty Navy fleet: 300 points / 5 ships gave a Heavy Scout (90),
  a Heavy Escort (62) and three Warsloops (40), the counter ending at 0 although the hulls cost 272; 50 points / 5 ships gave two Torpedo
  Boats (19 each), counter 0; 100 points / 1 ship a Cutter (58), counter 0; 1000 points / 10 ships began Fast Frigate 100, three
  Assault Cutters 70, Frigate 131 and left 1 point. So it fills the fleet limit with hulls that fit what is left, mixing classes
  (later picks get cheaper as the budget drains), then spends the remainder on named crew (the posts showed distinct portraits). The
  Weapons: from an empty fleet the added hulls came out with non-stock guns on several banks (Man-O-War, Minelayer, StarHammer
  samples), while Auto Assign on a hand-added StarHammer (any tab) only filled the crew and left every gun stock, with 507 of 1000 points
  unspent, so the leftover is not always spent (it was 0 only on small budgets). The pick among affordable hulls looked random: PROVISIONAL. The remake uses a fixed pseudo-random pick, a coin flip per weapon bank on the hulls it adds, and gives the leftover to the best
  affordable crew per post.

**Load / Save Fleet, Crew, Arms.** Each opens a modal gold frame ("Fleet / Crew / Arms Profiles") with a list of files, a *Victory Points*
column header (the picked file's cost), a *File Name* entry and Save (or Load) and Cancel buttons; the same layout for all three. Save with a name
closes the dialog; Load stays greyed until a file is picked. Saving a fleet wrote three files in the install's `UserFleetProfiles`: the fleet
list, a crew file and an arms file for the ship slots (one record per ship). The game also ships one such profile (a mission 1 torpedo boat fleet with
named crew). Not measured: which files the lists offer for another hull or race, and what Load does when the file costs more than the budget.
Remake (owner's choice, 2026-10-31): a fleet profile is the hulls only, loading with stock guns and no crew; crew and arms are saved and
loaded per ship from the Crew / Arms screen and offered for any ship of the same hull class. A Load that would take the fleet over the victory points is refused with the reason shown in the dialog, unless it adds no
cost (PROVISIONAL: retail's over-budget Load is not measured). Auto Assign spends every point, so upgrades loaded after it are refused.

**Arms tab.** A top-down ship outline with one icon per weapon bank (a mount of several guns is one bank), fixed banks such as torpedo tubes and mines included so crew can be assigned to them; a fixed bank offers no replacement weapons (owner playtest 2026-11: the screen listed only swappable banks and hid guns). Clicking a bank
shows a tooltip "Heavy Mount / 4 Guns" and the list *Available Weapons* for that mount type, the fitted gun highlighted, with its name,
max range, best range, damage range and Point Cost. Dragging a weapon from the list onto the bank swaps it; the left panel then says
"Total Cost: N / Weapon Upgrade Successful". The change is the price difference times the number of guns in the bank: four heavy guns
from a 10-point to an 8-point weapon read -8 and the budget rose by 8. Load Arms / Save Arms and Auto Assign sit beside it.
A bank holds one gun: every mount of a retail ship's bank names the same gun (all 865 mounts of the imported ships), the swap above
replaces the gun on every mount of the bank, and the retail battle saves record one gun per bank. What the original does with a bank
whose mounts name different guns is unchecked against play; `--check-mod` warns about such a bank (#930).

**Crew tab.** A roster list (Sort By: name, victory points, leadership, gunnery, navigation, rigging, engineering, combat, spotting)
of named crew, each with a Point Cost and seven skills (Gunnery, Leadership, Navigation, Engineering, Rigging, Spotting, Combat; a
skill can read N/A). Dragging one onto a post spends its cost (a 9-point captain took the budget from 748 to 739). Empty posts are filled by *Generic Crew Member*: cost 0, every skill 1. The bottom bars
(Maneuverability, Speed, Repair Rate, Strength) summarise the posts. Load Crew / Save Crew exist.

## Remake (`menu.rs`: `Slot`, `new_slots`, `Skirmish::choices/choose/plan`; `main.rs`: `Group`)
- Create Skirmish: the retail sliders (`SliderRange`: `VICTORY_LIMIT`, `FLEET_SIZE`).
- Lobby: open maps start as above (`Kind::Open`), pull-downs through `Skirmish::dropdown` / `choices` / `choose`.
- Fleet screen: blank start, greyed Crew / Arms / Drop / Add (`shown_class`, `slot_filled`, `ship_chosen`). Crew and Arms still open
  the shared editor.
- Ships screen quality of life (#301, all PROVISIONAL: retail shows none of it): Available Ships rows carry the point cost right-aligned;
  hulls dearer than the points left are dimmed; Add on such a hull is refused with "Not enough victory points." in red under the info
  panel (retail only greys the button until a hull is picked), cleared by picking another hull; double-clicking a row (two clicks on
  the same row within 0.4 s, `menu::ClickClock`, shared with the Crew and Arms lists) adds the hull like Add. A summed fleet cost line
  is not drawn.
- Arms and Crew in skirmish charge or refund against the budget: `fitting_delta` for weapons, `crew_points` for named crew
  (`Slot::crew`, one post list per fleet entry; dropping a ship or changing fleet type returns its crew).
- Crew / Arms screens (`crew_arms.rs` `skirmish_screen`, drawn by `classic/crew_arms.rs` over the fleet screen): the Crew button opens
  the Crew tab, Arms the Arms tab; the roster is the race's named crew (`roster`) sorted by the Sort By pull-down (nine entries, `SORTS`; the list
  hangs under the box 25 units apart, the look is PROVISIONAL), minus anyone already posted; clicking a row (or pressing it) picks it and shows its info
  panel (portrait, cost, seven skills, N/A where none); a release over, or a later click on, a face / mount places it. A full post
  replaces its last named crew member (PROVISIONAL). Drop returns the selected post's last named crew member. Weapon placement
  follows the measured rules and uses the original's messages (wrong mount, not enough points, Total Cost).
- Crew screen quality of life (#299; every rule here is PROVISIONAL, retail has none of it, the drag and drop above is unchanged):
  clicking a post or a face selects it (`Choice::post_picked`; the post shown by default does not count) and sorts the roster by that post's
  skill (`sort_for_post`: Captain and First Mate Leadership, Helmsman Navigation, Lookout Spotting, Engineers Engineering, Riggers Rigging,
  Fighters Combat, Gunners Gunnery). While a post is selected, a click on a roster row (press and release on it, no drag) seats that member on
  it under the drop rules (`place_crew`: a full post gives up its last member, the price must fit the points left). Rows show the rating in the
  selected post's skill (else the sort's skill) and the price, right-aligned; a row dearer than the points left is dimmed and refused with the
  usual message. With no post selected, a double-click on a row (0.4 s, `menu::ClickClock`) seats the member on the first free post, in post
  order, that rates their best skill (`auto_post`); if none is free it says so. A right-click on a posted face returns that member to the roster.
- Arms screen quality of life (#300; PROVISIONAL, retail has none of it): each row of Available Weapons shows the signed price change of fitting
  it on the selected bank (`+8`, `-8`, `0`: the price difference times the guns in the bank, as `fitting_delta`); a row the points left cannot pay
  for is dimmed. A double-click on a row (0.4 s, `menu::ClickClock`) fits it to the selected bank, a plain click still picks it for dragging.
  Shift-click fits it to every bank of the same mount type on the ship (`banks_for`, the banks `bank_compatible` accepts) in one transaction
  (`fit_guns`): the summed change is charged at once, or the points message appears and nothing changes. There is no drawn button for it yet.
- In battle the human fleet's named crew become `CrewPosts` (speed and rudder factors, boarding crews) through the ship's crew and arms record (`crew_arms::CrewArms`, crew.md).
  Named gunners (posts) already drive the human ships' accuracy and gun reload (`combat/gunnery.rs`, docs/re/gunnery.md).
- Load / Save Fleet, Crew and Arms (`profiles.rs`, `Skirmish::open_profile` / `do_profile`, `Slot::apply_profile`, dialog drawn by `classic/menu.rs` `profile_dialog`
  on the Ships and Crew/Arms screens): same dialog as above (retail Load Fleet on the Ships screen: the frame art's translucent middle shows the screen behind it, with no extra dimming; ours matches), our own JSON files (`docs/data-format.md`). A fleet file lists the human fleet type's hulls
  with crew and swapped guns; a crew or arms file is for the selected ship's hull class. Load is refused with a message when the fleet exceeds the
  size limit or the victory points, a hull is not on offer, a crew member is posted on another ship or a gun does not fit its bank; the fleet is left as it was.
  Enter saves / loads, Escape cancels, the wheel scrolls the list. PROVISIONAL: the lists' filtering, the over-budget refusal and the title / number
  positions inside the frame.
- Slot bar: five slots at a time with scroll arrows (`Skirmish::slot_scroll`), following the picked slot.
- Posted crew move by dragging their face onto another post (the points come back and are re-spent; a failed drop puts them back).
- Flag column: only your own flag is clickable; it opens a modal gold frame with your fleet type's ten flags (two rows of five, filled column by column: flag k sits in
  column k / 2, row k % 2, counting from 0), all drawn alike; a pick sets
  the flag and closes it, a click outside does nothing (measured). Computers' flags cannot be changed. The remake draws the same
  (`Skirmish::flag_picker`, `Slot::flag`); the frame art is the generic dialog frame stretched (PROVISIONAL).
  Historical maps (`new_slots`): the map JSON has no flag field. On Ambush the pirate fleets each fly a flag different from the
  pirates' base flag, observed in the original, so the groups read as different pirate fleets. The remake opens each historical
  row on the flag with that row's own number among its type's ten (Ambush: Navy 0, Pirate 1, 2, 3), the same rule already
  documented for a computer row. The exact number per row is inferred from that rule and not yet checked on the original. A
  player who takes a row keeps that flag until picking another. `--map` on a historical map uses the same opening rows
  (`placed_fleets`). Open maps still open every row on flag 0.
- Lobby pull-downs stay open only while the button is held on the original: press the cell, drag to an entry, release. The remake
  also takes that (release over an entry other than the first picks it) next to the click, click path.
- Computers build their fleets with the same routine as Auto Assign (`auto_build`, armed hulls only, same victory limit, weapon swaps and named crew:
  speed, turning and sight follow the posts). Read out of 14 retail battle saves ([crew.md](crew.md#computer-fleets-carry-named-crew-the-missing-post-rule-14-retail-battle-saves-2026-10)): the crew
  and factors match. Hulls (2026-10-31: the 14 saves at 300/340 points re-read with the lobby slider's remembered value, plus 5 saves at
  1000 points / limit 10 (three of them, one with all 7 other Border Dispute slots computers, 7 fleets), 1000 / limit 5 and 600 / limit 10;
  27 fleets): hulls take about half the budget (27-68 %, 21 of 27 between 43 and 62 %, at every budget), each costing at most half the
  points still left (26/27), never the dearest that fits. The ship count follows from the hulls drawn: 1-3 at 300/340 points, 4 at 600,
  3-8 at 1000; the fleet limit of 10 was never reached (limit 5 at 1000: 4 ships). Fleets end with cheap boats (Gunboats, Torpedo boats).
  No Tender or Tug in 104 computer ships. All hulls and their weapon swaps come first, then named crew ship by ship in fleet order
  (hull-then-its-crew fits 10/15), cheap crewmen filling the last posts, so 25 of 27 fleets spent the budget to the point. Crew: 257 of
  319 picks (first batch) are rated exactly 7 in the post's skill, the 8-9s are all gunners, and 24 crewmen rated 8+ (story characters)
  were never used. Remake: a hull share drawn from 40-60 % of the budget, hulls at random each at most half the points left and within
  that share, no Tenders or Tugs, then weapons, then crew (best gunner, otherwise the crewman nearest 7). PROVISIONAL: the share and the
  hull choice look random; the crew pick is not recovered (the same hull got the same crew across launches).
- Computer weapons (36 ships in 14 retail battle saves, one entry per bank): the guns a computer swapped *in* were only Carronade Light/Medium/Heavy
  (33), Gattling Light (13), Plasma Light/Medium/Heavy (10), Cannon Light/Medium (11) and one Star Mortar; never a harpoon, lancer, energy net,
  gravity charge or fire launcher. At 600-1000 points (68 more ships) the same guns plus Fire Launcher Heavy (7 banks, Procyon Frigates'
  heavy decks) and Cannon Heavy (4); still no harpoon, lancer, energy net or gravity charge. Stock banks holding such guns were swapped away wherever the fleet could afford it (harpoons 15 of 15, light
  lancers 4 of 4, energy nets 4 of 4, gravity charge 1 of 1) and kept where the budget was spent (a two-ship fleet kept its lancers). Banks of stock cannons,
  carronades and Gattlings were swapped about half the time; two-deck banks, point-defence lancers, mines and torpedoes were never touched. The remake's
  default list is exactly that set (`RETAIL_COMPUTER_GUNS`; a mod's `data/ai/weapons.json` adds guns marked `true` and removes those marked `false`); PROVISIONAL: a gun that never showed up may still be allowed.
  Remake swap rule (unchecked against play, not yet checked against a single measured value): every light, medium or heavy
  bank gets exactly one random pick, no coin flip, from its mount size's pool: light {Cannon, Gattling, Carronade, Plasma}, medium {Cannon,
  Carronade, Plasma}, heavy {Cannon x2, Carronade x2, Plasma x2, Fire Launcher, Star Mortar} (a listed-twice gun weighs double). The pick may
  equal the stock gun (no change); a gun barred for the hull's race (carronade for Procyon, plasma for Pirate) is redrawn; the swap is kept only
  if points remain afterwards. Two-deck, point-defence, mine, torpedo and special banks are never touched. The original runs this only for
  fleets of its first three build styles (the remake: computer fleets of styles 0-2, and the player's Auto Assign).
- Computer fleet build (unchecked against play, not yet checked against a measured value; built in `auto_build`): one draw
  rolls a style from a list: style 0 six entries, styles 2, 1 and 5 one each, style 4 added when points / free slots is under 30 with more
  than 6 slots, style 3 added at 600+ points with 4+ slots (300 points, 5 slots: 6/9 style 0, 1/9 each for 1, 2, 5). Styles 0-2 buy hulls in up
  to five batches while points remain. A batch takes shares of the points left: style 0 A = 0.5 + 0.2u and B = 0.1 + 0.2v, style 1 A = 0.45 + 0.1u
  and B = 0.2 + 0.2v, style 2 A = 0.6 + 0.2u and B = 0 (u, v fractions). With Ai = ceil(P*A), Bi = ceil(P*B), R = P - Ai - Bi, m = ceil(0.2 % of P):
  hull count T = round(1.5 |Gaussian|) + m, capped by the free slots, never below m. Each hull's price window: average = Ai / T (whole
  number), low = round(0.5 avg), high = round(1.5 avg), room = points now left - R - Bi (the batch's first share minus what it has spent); low is capped by the room, high by the room but never
  below 22 and never above the points left. Hulls are bought while less than Ai is spent and fewer than T are in; a failed pick or purchase ends
  the batch. After the batch, its new ships get their weapon swaps while more than R is left, then crew (which empties the points on the first
  new ship's posts, so later batches usually find nothing to buy). Style 3: a few big hulls (price x race multiplier 1.57 Navy, 1.72 Pirate,
  1.42 Procyon within 225-460), then up to 35 % of the limit in mid hulls (95-225), each crewed on purchase, no swaps. Style 4: hulls of plain
  price up to 45 until the fleet is full, no crew until the last pass. Style 5: hulls of scaled price up to 460 until full, each crewed on
  purchase. Weapon swaps run only in styles 0-2; the last pass crews every ship with what is left. The player's Auto Assign is unchanged
  (random hulls that fit, then swaps, then crew). PROVISIONAL: the style list's weight for style 0, rounding of halves, the hull list order, and
  the exclusion of tenders, tugs and barges, which stays by class name rather than the original's exact list. The rolls draw from the remake's
  own per-fleet random stream, one draw per original draw (the original's single shared generator is not copied); the fleet is still built
  at launch, not when its slot is added. Every computer's named crew come from the roster of the human player's fleet type (a Pirate human
  gets Pirate crews on a Navy computer's hulls), not from the computer's own fleet type. Crew pick below stays the remake's provisional one. Computer crews never use
  crewmen rated above 7 in the post's skill except gunners, because the original picks the first crewman rated 7 or less (10 for the two best
  gun banks); there is no list of excluded story characters, so none is built.
- Launch Game is greyed until a computer opponent is in and (open maps) a fleet is assembled; I'm Ready is always greyed in single player
  (measured: fresh lobby, lobby with a computer and no fleet, and with a fleet).
- Every scrollbar (maps, ships, crew / weapons) shares one drag rule (`menu::scroll_drag`): press the track or thumb and drag. What a drag
  carries (crew portrait or gun icon) is drawn under the cursor.
- Not done: Load/Save Fleet/Crew/Arms, generic ("N/A") crews.

## Remake notes before the 2026-10 measurements (partly superseded above)
- Historical map: rows = playable players with their fixed fleet type/team and pre-placed fleets (exported to `ships` in the map
  JSON); you only choose which player you command (click the name). Players on your team are allies, all others hostile;
  different computer teams also fight each other (The Maw has three teams: Navy, Procyon and Pirates, a three-way battle).
  Assemble Fleet is unavailable.
- Open map: see the measured section; computer fleets are auto-built (issue #80).
- Arms: the fleet screen's Arms button opens the same shared weapon editor as campaign . Each fleet entry has its own bank fittings, including duplicate hulls; launch/restart carries these into turret models, firing and HUD state. Dropping/truncating a fleet or changing race removes the corresponding fittings. Campaign funds are untouched. Historical fleets remain fixed.
- Mount compatibility: exported gun `Mount Type` (whitespace-normalised) and `Exclusion Race` drive both editors; selectable same-size mounts permit cross-family weapons. `Non-Selectable` mounts and point defence are protected. Inferring a bank's type from its original guns is still provisional; mods missing metadata retain the older family fallback.
- Not done / PROVISIONAL: Auto Assign's rule; crew/load/save; the 3D ship preview; ready/chat/network (network lobbies: `multiplayer-lobby.md`);
  Race Lock on historical maps (we never change a historical fleet type); name filter that hides story/NIS/tutorial hulls (the original lists
  all ship types of the race); computer fleet choice; the lobby cell layout and states; hostile players do not fight each other (battle sides are only ours/enemy).

## Ship names
- Historical maps: the world rules' `*State Init* Setup Ship` action gives each pre-placed ship (by world object id) a script name and a
  localized name id; the exporter stores the English text as `ships[].name` in the map JSON. The banner shows it.
- Open maps: each ship type's WOT lists 12 `Available Unique Ship Name ID NN` strings (`data/ship_names.json`, `tools/export_ship_names.py`).
  Remake: a random unused name of the type's pool per ship (repeats only once the pool is used up). Measured in 14 retail battle saves (2026-10): computer and human ships alike carry a pool name, never repeated within a battle (about 40 ships), and the same hull drew different names in different launches, so the pick is random per ship and unique per battle.
- Fleet screen (measured on the original): while a fleet ship is shown (after Add or clicking its slot, not when only a hull type is
  clicked) a name box sits at the top left of the preview: the ship's name plus a pull-down arrow, widening with the name. Holding the
  button on it opens a list under the box of the hull's *other* names, in the pool's fixed order (11 of the 12), 19 px apart; releasing
  over an entry renames the ship, and the old name returns to the list at its pool position. A fresh ship starts with some pool name
  (two adds of the same hull showed different ones). Remake: `Slot::names`, the box is `ship_name_field`; the default is the first pool
  name no other ship of the fleet bears (retail's pick is random, see above); the picked names are the ships' battle names, and the
  computers' random picks skip them. PROVISIONAL: the box's exact look (a fleet sharing a name with another fleet was not seen; none repeated within a battle).
- Campaign ships keep their rule-set names (`MissionShip`).

## Arms acceptance (owner-run)
Compile-only checking includes regressions for mount compatibility, live campaign/skirmish equipment, independent duplicate-hull fittings,
and fleet drop/race-change cleanup; no tests or runtime checks were executed. Assemble an open-map fleet, select a ship, open Arms,
change a selectable bank to a different compatible weapon family, close, launch, verify model/icon/firing (including a lob weapon and
harpoon removal/addition), and restart. Check a second identical hull retains its own loadout.
Skirmish fittings currently have no budget charge or disk fleet-profile persistence; these are explicit limitations, not retail parity.

## Weapon bank recharge bar
hud.hdt has `WeaponBar_SlotBackground` (an empty vertical bar), `WeaponBar_RechargeStatus` (the same bar filled yellow), offsets
`Offset_WeaponBar_Recharge` (0,0) and `Offset_WeaponBar_GunIcon` (6,0). The remake draws the bar beside each bank icon with the fill growing
with the slowest live gun's reload progress, and dims the icon while the bank reloads. PROVISIONAL: the original's drawing code was not found
(the sprite names are only referenced from static initialisers); fill direction and bank aggregation are read from the artwork.

## Bases

Maps with bases list them as scenery owned by non-playable players ("navybase", "procbase", "Piratebase", "navy port"...); the map
data carries no side for them. Remake (PROVISIONAL): a base is placed as on every map, mission or skirmish ([campaign.md](campaign.md) "Placement setups"): a
`Base_...` object (or an armed asteroid) belongs to the owner the map script's `Setup Island` names for its world-object id, else to the map
player its object names; with neither it belongs to NO PLAYER and never fires. It fights for its owner's side in the battle's alliance table: a played slot's
side, and for a player nobody plays a side of its own when the map lists its allied pairs, else its team's, else the side of the
first fleet of the fleet type its name reads as ("navy", "grant", "montgomery", "shipyard", "port", "regina": Navy; "pirate",
"privateer": Pirate; "proc": Procyon). A capture or a rule's owner change moves it to the new owner's side. Armed islands (the
volcanoes) belong to nobody and fire on every ship. A base with an armed class fires on every ship of another side it can see and can be
shot by them (its sections have hit points; a gunless one, Convoy Raid's pirate stockade, only the latter), can be boarded (strength: the
`Setup Island` 'Combat Strength'; without one it takes no part), shoots with its `Setup Island` gunnery and stance ([campaign.md](campaign.md)
"Placement setups"), and computer ships with
nothing in sight go for the nearest hostile base (`ship::ai`). Not done: what destroying a base means for victory, base repair/docking by side, and bases
as part of the lobby (fleet type per base).

## Victory conditions (measured from the maps' own rules)

Every skirmish map ships its own rules that end the game; the engine has no built-in "destroy all enemies" outcome. Read from the
retail map files (2026-10-27), not from a played battle:

- **Maps with bases (Border Dispute, Red Rover, Bayles Stand, Mousetrap):** a team wins when the opposing base's mission-critical
  sections are all destroyed (the "vital to mission" damage of the base reaches 100%), or when it captures a ship from that base. The
  objective text is "Destroy enemy base" and the map's objective marker sits on the enemy base. Killing every enemy ship does not end
  Border Dispute by itself. Border Dispute and Mousetrap also end the game as lost for everyone when no human-controlled ship is left;
  Border Dispute also when no team has any ship (a draw). Mousetrap and Convoy Raid additionally give the other side the win when a
  team has no ships left.
- **Maps without bases (Diablo Strait, Dragon's Nest, Shadow Dance, The Maw, Zemyatin Anomaly, Iron War, Storm Front):** one rule ends
  the game on the engine conditions "Skirmish Game Complete" (Diablo Strait, Dragon's Nest, Shadow Dance, The Maw, Zemyatin) or
  "Team Game Complete" (Iron War, Storm Front; Red Rover uses it too). Unchecked against play (2026-10-31): Skirmish Game
  Complete holds when every player with ships left is allied with every other, **or when no human-controlled player has a ship**, so
  on those maps losing the human fleet ends the battle at once even while allies fight on. Team Game Complete holds when exactly one
  team still has ships.

**How the original ends a battle** (unchecked against play, 2026-10-31). There is no built-in "last team standing": a battle ends only when
a map rule's End Game action runs, and a map without such a rule never ends by itself. The rules are checked once a second; every
skirmish end rule runs once. What counts as "having ships": ships, not bases or islands, and never lifeboats; a captured ship counts
for its new owner; hidden, Persistent and Dummy ships count. The winners are the named team's players, sunk ones included (Team X
Wins, Remaining Team Wins); with no team named, the surviving players if they are all allied, plus everyone allied to them, and
nobody when the survivors are enemies (a draw is a loss for all). The battlefield line is the rule's own message for the human's
side when it sets one, else "Game Won!  Exiting..." for a winner and "Game Lost!  Exiting..." for everyone else. Ten seconds after
the end the Game Summary opens; nothing pauses the battle in between. No victory points are scored at the end of a skirmish.
- **With several humans** (#720, static reading 2026-11-28): "no human-controlled player has a ship" needs every human player
  without ships; a human with no ships stays in the match until a rule ends it. Ties: Skirmish Game Complete with no survivor gives an
  empty winners list (everybody loses); Team Game Complete is false with zero teams left. Each machine decides the line for its own
  local player from the one winners list; a victory or defeat crew line is spoken only in a networked match. Remake: the rule
  interpreter decides the winners (`rules/eval/end.rs`, `Ended`), the same on every machine, and `scenario/outcome.rs` shows the result
  for `Players.local`'s side.
  PROVISIONAL in the remake: "allied" for the winners also counts two sides on one map team (lobby teams start allied, so this
  differs only for a team whose members broke their alliance). Not built: the networked-only crew line, what a player with no ships
  sees, the end music.
- **Historical maps** use their own goals: Ambush (reach the volume with the Mercy / capture it / destroy the three pirate groups),
  Convoy Raid (a team reaches 350 / 400 points, or the pirates have no ships), Locusts (the command fleet reaches the safety volume,
  or the privateers capture it, or lose all ships), Bayles Stand (destroy the Procyon group, or the Procyons wreck/capture the base).
- **Convoy Raid scoring (its map script).** Three civilian convoys of the non-playable `convoys` player (on the Navy team) sail set
  routes: convoy 1 (4 ships) at the start, convoy 2 (5) after 8 minutes, convoy 3 (5) after 12. Points per event:
  | Event | Convoy 1 | Convoy 2 | Convoy 3 | Team scoring |
  |---|---|---|---|---|
  | a convoy ship reaches the safety area (each ship) | 100 | 50 | 70 (once) | Navy |
  | the pirates destroy a convoy ship | 50 | 20 | 50 | Pirates |
  | the pirates capture a convoy ship | 40 | 30 | 40 | Pirates |
  | a convoy ship reaches the theft area (each ship; it then joins the pirate base) | 80 | 40 | 50 | Pirates |
  | the Navy destroys a convoy ship (once per convoy) | 70 | 50 | 70 | Pirates |

  Repeating rules score each event once. PROVISIONAL: how a repeating rule consumes its events is not decoded (the remake reports
  one event per firing), and a rule's 'Team Name' on the volume events is read as the team credited.

Remake status (#939 step 8): each skirmish map's whole script is exported (`maps/<id>/script.json`) and its end rules are ordinary
rules of it, run by the campaign interpreter as on every map: the end conditions (`rules/eval/end.rs`) and every other condition the
historical maps use (group destroyed, unit present, group inside a volume, captures, base damage) are the interpreter's, and the winners
and messages come from the rule that fires. The battle is decided on the once-a-second pass. The importer still writes the end rules as
`victory` in `map.json`, which nothing reads any more. Capturing a base never fires yet (boarding bases is unfinished). The script runs
during the battle (`rules::BattleScript`, loaded the same way as a mission's):
the ships of non-playable map players (Convoy Raid's convoys) join on their team's side, every ship answers to its map player and
'Setup Ship' name, and the script's routes, owner changes, visibility, hold, throttle caps, stances and damage apply. Its team points
end Convoy Raid ('Team has X points'). PROVISIONAL: ships with a Persistent or Dummy stance, and hidden ones, are left to the script by
the computer captains; other scripted routes (Ambush's Mercy) are still overridden by the captain AI; a Navy player who loses every
ship on Convoy Raid has no rule ending the game (the original's behaviour there is unknown). A battle with no script (the test arena)
keeps the plain "no enemy ships left" outcome. The firing rule's winner/loser message (`IDGS_TPINGAMEMESSAGE_*` or a media message,
the human's side) is shown under the VICTORY!/DEFEAT! label of the Game Summary (PROVISIONAL: retail position and timing unmeasured;
"GAME STRING" means no custom message); `End Game`'s `Show Stats Screen` FALSE skips the Game Summary.

## Result when the human's ships are all lost (retail, Border Dispute, 2026-10-27)
The original's rules explain these observations (above): Border Dispute's "no human ships" and "draw" rules name "Game Lost" as their
message for winners and losers alike, so the field reads Game Lost even when the human's allies won. Which header the Game Summary
shows is unchecked against play; the remake uses the human's place among the winners (PROVISIONAL, fits both observations).

When every human ship sinks, the battlefield shows "Game Lost! Exiting..." and the game ends, but the Game Summary header depends on the
teams: with Navy computer allies alive and the whole Procyon fleet sunk (both bases standing) it read VICTORY!, twice; with the lone Procyon
Frigate still alive and no allies it read DEFEAT! The remake reads this as: victory when the human's team still has ships and no other team
has any (PROVISIONAL: two observations, rule inferred).

The line is white, centred on the window at about mid-height, and stayed up for 13 s (1 frame/s footage) before the Game Summary opened;
the code waits 10 s from the end rule, which runs within a second of the sinking. The battle keeps running under it. The remake follows
the code: the rule's message, else Game Won / Game Lost by the winners, and the summary 10 s later. The end rules are tested once the game clock
is more than 1 s past the last pass (counted from the battle's start; the original's starting value is not read, PROVISIONAL), so a battle ends up to a second after
its cause. A "Team X has no ships" test naming a team the map does not have reads true.
