# HUD layouts, stage 3: the classic HUD as a layout (design note)

Status: **reviewed by the owner (2026-12-03)**: the answers to the open questions are at the end of §5. Read-only design pass (no code changed). Stage 3 of `docs/hud-layout.md` ("Stages"): the classic
retail battle HUD written as a layout file in `content/`, then the Rust classic HUD removed so there is one HUD whose default file
is the retail one. Stage 2 (chat panel, selected ship's name plate, a picture `fit` key, the map's open animation) is being built on
`hud-layout-2`; `extends` (edits by `id`) moves from stage 2 into stage 3.

Read against `hud-layout` at `4aae972` (identical tree to `main` after #806). `file:line` references are to that commit. Asset facts
come from a vanilla import (`python -m tools.import_assets --print-assets`: the main checkout's `assets/`). Nothing here was checked
against the original game; everything the code marks PROVISIONAL stays PROVISIONAL.

## Contents

1. Inventory of the classic battle HUD, part by part
2. What differs per faction (Navy, Pirate, Procyon)
3. Reference screenshots (where they are)
4. Draft format for what the layout format lacks
5. Slice plan and open questions

---

## 1. Inventory of the classic battle HUD

### 1.0 How the classic HUD draws (applies to every part below)

- **Units.** Retail art is in 640x480 reference px (`sprites.rs:5`). Every size is multiplied by `hud_scale = window height / 960`
  (`panels.rs:14`, `panels.rs:19-21`): at 960 px high the art is 1:1. The layout format's unit is 1/1080 of the window height
  (`layout/mod.rs:24-25`), so **1 reference px = 1.125 layout units**: every retail number becomes a fraction in layout units.
- **Pixel snapping.** Every node edge is rounded to whole physical px (`classic/panels.rs:6`, `Ctx::abs` `classic/panels.rs:267-271`,
  `panels::snap` `panels.rs:583-585`); the main bar is centred on a whole pixel so it does not blur (`classic/panels.rs:316-325`).
- **Sprites are trim-aware.** Each sprite is a trimmed PNG plus its untrimmed reference size and trim (`hud/sprites/<name>/<skin>.json`,
  `sprites.rs:57-76`); `Ctx::put`/`put_box` place the trimmed image where the untrimmed one would be (`classic/panels.rs:231-241`).
  Layout always uses the untrimmed size (`size_of`, `classic/panels.rs:262-265`). A sprite's scale is its PNG size over its trimmed
  size, so a mod can replace one PNG with a 2x copy (`sprites.rs:84-93`).
- **Art set.** All lookups go through `HudData.skin`, the player's faction (`sprites.rs:16-41`); civilians use Navy.
  `MENU_SKIN` (Navy) is used for front-end art (`sprites.rs:24`, used by the speed plate `classic/panels.rs:818-819`).
- **Cursor states.** A sprite may have `CursorOver`/`CursorDown` states next to `NoCursor` (`IDLE`, `sprites.rs:43`); a missing state
  falls back to idle (`sprites.rs:78-83`). `Ctx::states` loads all three (`classic/panels.rs:242-247`); `button_states` swaps them on
  `Interaction` changes (`classic/panels.rs:890-895`, `state_index` `:896-903`).
- **Rebuild.** The whole tree is rebuilt when the player's class, skin, window height or gun list changes (`classic/panels.rs:289-298`).
- **Clicks.** Every clickable node carries `Solid` + `Interaction` + `FocusPolicy::Block`; art that must let the pointer through is
  `FocusPolicy::Pass` (`classic/panels.rs:457-460`, #703).
- **Visibility.** The shared `update_visibility` hides the whole `HudRoot` in cinematics, with the console's HUD-off, or when the fleet
  model is not shown (star map open, mission locked); the weapon panel also needs the toggle and direct control (`panels.rs:597-616`).
- **Clocks.** Animations read `Res<Time>` (virtual time in `Update`: they stop while paused) in the sweep (`classic/panels.rs:610-619`),
  voice box (`:592`), fleet status icons (`:1011`) and the primary status icon (`panels.rs:618-645`); the star map reads `Time<Real>`
  (`classic/starmap.rs:113-121`, `:160`); the gun volley pulse reads `Time<Real>` (`classic/panels.rs:671`, `:685`).
  *Not confirmed:* whether the original's HUD animations stop while paused.

### 1.1 Main bar (bottom centre)

- **Art.** One composed image per faction, `hud/bar/<skin>.png`, with the part boxes in `hud/bar/<skin>.json`
  (`classic/panels.rs:24-96`), made at import by `tools/compose_bar.py` from the hand-written part list `content/data/hud/bar.json`
  (11 parts; the pause/formations parts sit on `MainBar_LeftStretchedDetail`, chat/movement on `MainBar_RightStretchedDetail`).
  Bottom-docked and centred, as tall as its shortest part (`classic/panels.rs:307-334`; PROVISIONAL `:308`).
- **Parts** (`spawn_part`, `classic/panels.rs:511-570`): each part is a box at its `x`; the composed image shows its idle art, so the
  box draws only hover/pressed art (`BarButton`, `:98-109`; `bar_button_art`, `:717-739`). Parts whose three states share one image
  (the gauge troughs) are only boxes (`:519-520`).
  | part sprite | marker / action | states | extra |
  |---|---|---|---|
  | `MainBar_LeftDetail`, `MainBar_RightDetail` | none (solid) | idle only | |
  | `MAINBAR_IS_NOT_PAUSED_BUTTON` | `PauseButton` (`:529-531`) | O/D; while paused always `MAINBAR_IS_PAUSED_BUTTON` art (`:521`, `:725-726`) | PROVISIONAL: hourglass art swap (`:719`) |
  | `MainBar_FleetFormationsButton` | `FleetButton::Commands` (`:544-546`) | O/D | |
  | `MainBar_PanicButton` | `PanicButton` (`:532-534`) | O/D | |
  | `MainBar_ShipIcon` | `ShipIconButton` (`:535-537`) | O/D | class portrait `class.icon("ShipBar")` at `MainBar_ShipIcon_Offset_From_Background_TopLeft`; status icon at that + `PRIMARY_SHIP_STATUS_ICON_OFFSET_FROM_PRIMARYSHIPICON_TOPLEFT` (`:554-563`) |
  | `MAINBAR_PRIMARY_SHIP_HEALTH_BAR_BACKGROUND` | none | idle | fill `MainBar_ShipStatus_Health` at `MainBar_ShipStatus_Health_Offset_From_MainBar_TopLeft`, `Gauge::Health` (`:565`) |
  | `MAINBAR_PRIMARY_SHIP_COMBAT_BAR_BACKGROUND` | none | idle | fill `MainBar_ShipStatus_CombatStrength` at `..._Combat_Offset_From_MainBar_TopLeft`, `Gauge::Combat` (`:566`) |
  | `MAINBAR_PRIMARY_SHIP_SAILPOWER_BAR_BACKGROUND` | none | idle | fill `MainBar_ShipStatus_SailPower` at `..._SailPower_Offset_From_MainBar_TopLeft`, `Gauge::Sail` (`:567`) |
  | `MainBar_ChatButton` | `FleetButton::Chat` (`:547-549`) | O/D | |
  | `MainBar_BeginnerMovementTypeButton` | `MovementButton` (`:550-552`) | O/D; while advanced movement is chosen always `MainBar_AdvancedMovementTypeButton` art (`:522`, `:727`) | |
- **State priority** in `bar_button_art` (`:725-730`): paused art (any interaction) > advanced art (if advanced) > nothing when idle >
  the button's own hover/pressed art. Hover/pressed art is drawn clipped to the part box (`show_region`, `:736`; art past the box's
  right edge is not drawn, `:107-108`).
- **Gauges** (`update_gauges`, `:629-644`; `clip`, `:646-660`): the fill sprite keeps its bottom `round(h * v)` reference px and crops
  its top; the fill hangs on the part's untrimmed top-left (`:541`). Values from the shared `gauge_value` (`panels.rs:743-755`):
  hull = `health.core / class.core_hp`; combat = crew defending strength / full (PROVISIONAL `panels.rs:747-748`); sail =
  `speed_factor * sail_energy`.
- **Status icon**: `ShipStatus_Icon_Docking_Frame0..5` / `ShipStatus_Icon_Boarding_Frame0..5` at `STATUS_FPS` = 1/0.13 s
  (`panels.rs:37`), animated by the **shared** `update_docking_status` (`panels.rs:618-645`; PROVISIONAL: boarding shares the slot and
  cadence `:616-617`). Note: shared code writes art into a view node here.

### 1.2 Compass, radar, speed dial, weapon toggle (bottom left)

Built in `build`, `classic/panels.rs:336-399`. Container: `COMPASS_OVERLAY`'s size at the bottom-left corner (`:337-343`).
Draw order: background, sweep, contacts, overlay, click box, toggle (`:344-381`).

- **Radar face** `Compass_Background` at offset `COMPASS_WINDOW_BACKGROUND`, with O/D states (`:344-347`) driven by the `RadarButton`
  box's interaction (`radar_face`, `:621-627`). The button is a separate transparent box over the background (`:374`); a click opens
  the star map (shared, `RadarButton` `panels.rs:438-439`).
- **Sweep** `HUDRadar_Sweep_Frame0..9` at `RADAR_SWEEP_OFFSET_FROM_TOPLEFT` (`:359-362`), cycling at 0.1 s a frame, looping
  (`update_sweep`, `:610-619`). *Not confirmed:* the 0.1 s rate's retail source (no comment cites one).
- **Contacts** 16 enemy + 16 friendly nodes (`MAX_CONTACTS`, `panels.rs:32`) of `HUDRADAR_ICON_ENEMYSHIP_FRAME0` /
  `HUDRADAR_ICON_FRIENDLYSHIP_FRAME0` (`:363-370`), placed by the shared `update_contacts` (`panels.rs:720-741`) from the shared
  `Contacts` (`panels.rs:674-708`: living, seen, mission-visible ships within 153 units, ship frame, length <= 1; empty while the mission
  switched the radar off). The view inserts `Radar { centre: bg_pos + bg/2, radius: bg.x * 0.47, contact_size }` (`:382`).
  *Not confirmed:* where 0.47 comes from (no comment). Only frame 0 of the icons is used.
- **Overlay** `COMPASS_OVERLAY` at (0, 0), solid (`:371-373`).
- **Weapon toggle**: arm `WeaponBar_ToggleDetail` at `(0, Move_ToggleWeaponBar_Detail_Down.y - detail.h)` (standing on the compass's
  top-left), button `WeaponBar_ToggleButton` at `ToggleWeaponBar_Button_Offset_From_Detail_TopLeft` inside it, O/D states,
  `ToggleButton` marker (`:375-381`, `Ctx::toggle` `:248-258`). The arm has O/D art in the data but the code gives it none.
- **Speed dial** `SpeedControl_CurrActive{i}_NextActive{i}`, i = engine order index 0..3 (Stop, Slow, Full, Emergency;
  `update_dial`, `:572-579`). Box `left 76, bottom = overlay.h + 44 - sprite.h` reference px ("44 px above the compass", reference
  video, `:383-399`), `EngineDial` + `RelativeCursorPosition`. The click maps the cursor to the nearest of four segment centres in
  Navy 86x101 coordinates for **every** faction (`speed_order_at`, `panels.rs:852-862`, PROVISIONAL `:852`; `engine_input`
  `panels.rs:864-887` scales the normalised cursor by 86x101). The `NextActive` half of the name (a pending order) is never used.

### 1.3 Weapon panel (left edge, vertically centred)

`weapon_panel`, `classic/panels.rs:457-509`; shown with the toggle and direct control (`panels.rs:612-615`).

- Box `WeaponBar_ShipIcon_Background` wide, 255 reference px high, `top = (window_h - 255 s) / 2` (`:466-473`). *Not confirmed:* why
  255 when the sprite is 256 high.
- Ship outline `class.icon("WeaponBar")` at `WEAPONBAR_SHIPICON_OFFSET_FROM_TOPLEFT` (`:477-480`).
- Per selectable gun bank (`combat::banks`): slot origin `WeaponBar_SlotOffset_From_TopLeft_{bank:02}` (80 entries `_00`..`_79`, the
  same in every skin); frame and icon at origin + `Offset_WeaponBar_GunIcon`, recharge bar at origin + `Offset_WeaponBar_Recharge`
  (`:481-497`).
  - Frame: one of `WeaponBar_GunBankCanHitTarget`, `..NotFullyRecharged`, `..Destroyed`, `WeaponBar_SlotBackground` by
    `BankState::index` = Ready, Recharging, Destroyed, OutOfRange (`:350-353`, `:704-705`; `combat/status.rs:139-146`). Built with
    `filter_map`, so a missing sprite would shift the indices (`:352`).
  - Icon: `combat::gun_icon(gun)` (`WeaponBar_GunIcon_*`, `combat/status.rs:172-`), the only clickable node (`GunButton(bank)`, `:487-489`).
  - Recharge: `WeaponBar_SlotBackground` with `WeaponBar_RechargeStatus` growing from the bottom, `Gauge::Recharge(bank)`
    (`:490-496`; PROVISIONAL draw order and fill direction `:491`).
  - PROVISIONAL tints, no retail hover/pressed art for banks (`update_guns`, `:662-715`): icon at 25% alpha when destroyed, 0.55 grey
    while recharging, 0.7 grey hovered (0.4 if both); frame yellow (1, 0.9, 0.3) while a lob bank is armed, pulsing yellow at 2 Hz while
    a clicked bank's volley waits, pale yellow hovered.
- Not retail: "AUTO FIRE ON" text, 11 px, gold, at (4, 258), shown while `ManualFire.auto` (`:498-508`, `:679-681`).

### 1.4 Talking head and ship-bar toggle (bottom right)

`talking_head`, `classic/panels.rs:406-455`; art by `head_art`, `:581-608`; state by the shared `talking_head` (`panels.rs:647-672`).

- Housing `TalkingHead_Solid_Background` at the bottom-right corner, solid (`:412-426`, `:438-440`).
- Draw order: portrait, iris, housing, light, voice box (`:435`).
  - Portrait: the speaker's face sprite (`HeadState.speaker`, a `TalkingHead_Character_*` or crew face name) at
    `Right_TalkingHead_Character_From_TopLeft`, an 80x80 box (`:427-436`); shown while `open > 0` (`:597-602`).
  - Iris: `TalkingHead_Portal_Closed`, `..ClosedToOpen0..9`, `..Portal_Open` (12 frames, `:416-418`) at
    `Right_TalkingHead_PortalOverlay_From_TopLeft`; frame = `round(open * 11)` (`iris_frame`, `:132-135`, `:595`).
  - Light `TalkingHead_Portal_Light_On` at `(housing.w - 52, 2)`, shown while speaking and fully open (`:444`, `:603-605`).
  - Voice box `TalkingHead_Portal_VoiceBox_{Start,Frame0,Frame1,Stop}` cycling at 10 fps (`VOICE_FPS`, from `Talking Head Voice Box -
    Time To Next Frame` 0.1 s, `:121-122`) while speaking and fully open, else `..._Off` (`:592`, `:596`), at `(13 + iris_at.x, 103)`.
  - PROVISIONAL placement of light and voice box, measured on the housing art (`:441-445`).
- `HeadState.open` moves at 2/s (`HEAD_SPEED`, PROVISIONAL reading of `Animation Speed TalkingHeadWindow` 2.0, `panels.rs:38-39`),
  opens on a campaign voice line (outside cutscenes) or a crew voice line and plays `HUD_TalkingHead_Iris_Open/Close`
  (`panels.rs:647-672`).
- Ship-bar toggle: arm `ShipBar_ToggleDetail` on the housing's top-right corner at `(housing.w - detail.w,
  Move_ToggleShipBar_Detail_Down.y - detail.h)`, button `ShipBar_ToggleButton` at `ToggleShipBar_Button_Offset_From_Detail_TopLeft`,
  O/D, `FleetButton::Ships` (`:447-451`). `ShipBarAnchor` = housing.h - arm y - button y + `SHIPBAR_OFFSET_Y_FROM_TOGGLESHIPBAR_BUTTON`.y
  (`:452-454`).

### 1.5 Ship bar (right edge)

`fleet_art`, `classic/panels.rs:905-1016`; model `FleetHud` from the shared `fleet_model` (`panels.rs:297-351`: up to 10 rows after
the command ship, icon, name, hull share, status `Docking`/`Boarding`/none, selected).

- Frame: `ShipBar_TopDetail`, `rows - 1` x `ShipBar_StretchedCenter`, `ShipBar_BottomDetail`, rows = ceil(n/2) (`:943-959`).
  Placed vertically centred, never below `ShipBarAnchor` (`ship_bar_bottom`, `:745-749`; PROVISIONAL from play, `:946-947`).
- Slots: two columns inside `top.w - 8` ("the gold post"), equal gaps, a lone last slot centred; rows `StretchedCenter.h` apart from
  `SHIPBAR_SHIPICON_ORIGIN_OFFSET_FROM_SHIPBAR_TOPLEFT`.y (`:960-967`; PROVISIONAL `:908-909`).
  - Background `ShipBar_SlotBackground` (O/D) or `ShipBar_Selected_SlotBackground` for the selected row (`:984-987`), `FleetButton::Slot(i)`.
  - Icon: the row's `ShipBar_ShipIcon_*` at `Offset_ShipBar_ShipIcon`, box sized from `ShipBar_ShipIcon_Navy_Cutter` for every class
    (`:968-969`).
  - Health `ShipBar_Health` cropped from the top by the row's health (same `clip`, `:1001-1007`).
  - Status `ShipStatus_Icon_{Docking|Boarding}_Frame0..5` at `STATUS_FPS`, at `Offset_ShipBar_ShipIcon` +
    `PRIMARY_SHIP_STATUS_ICON_OFFSET_FROM_PRIMARYSHIPICON_TOPLEFT` (`:973-976`, `:1008-1015`).
- Not drawn: scroll arrows, open/close slide (`:909`).

### 1.6 Fleet commands window (above the main bar)

`commands_window`, `classic/panels.rs:764-804`; shown while `FleetHud.commands` (`:979-981`).

- Frame as wide as the main bar, standing on it at `MainBarExtension_TopLeft_Offset_From_MainBar_TopLeft`.y; `FormationBar_LeftDetail`
  | stretched `FormationBar_StretchedCenter` | `FormationBar_RightDetail` (`:771-785`). PROVISIONAL: no retail capture of the open
  window; width and help-button place inferred (`:766-767`). The offset's x is not used.
- Buttons from `Offset_FormationBar_Icons`, butted by sprite width: six formations `FormationBar_Icon_{LineAbreast, EchelonLeft,
  EchelonRight, Column, Diamond, Convoy}` (`ship.rs:754`) with `FORMATIONBAR_ICON_<NAME>_ACTIVE` while active (all ships held,
  `panels.rs:347-349`); then `FORMATIONBAR_ICON_ATTACK_MY_TARGET` after a gap of `Offset_FleetHelpBar_Icons`.x; then
  `FORMATIONBAR_ICON_HOLD_FIRE`, or `FORMATIONBAR_ICON_NOT_HOLD_FIRE` while the fleet holds fire (PROVISIONAL `:795`) (`:786-803`,
  art pick `:988-989`). Each has its own O/D states; the `_ACTIVE` sprites have only a `CursorDown` state.

### 1.7 Speed plate (not retail; with the `game-speed` mod's `data/hud/speed.json`)

`speed_plate`, `classic/panels.rs:806-832`; built only when `SpeedControl` exists (`:312-314`, `panels.rs:177-187`).
110 x `ToolTipBackdrop_Center`.h plate, 6 px right of the bar and 6 px up; backdrop the `tooltip` slice strip; `FrontEnd_Prev_Button` /
`FrontEnd_Next_Button` from the **Navy** set stretched to 30 px (`SpeedButton::Slower/Faster`); label `SpeedLabel` in `UniversBold14`,
dark brown (`speed_label`, `panels.rs:936-940`).

### 1.8 Chat History panel (stage 2 is moving it)

`chat_panel`, `classic/panels.rs:1018-1086`; scroll `chat_scroll`/`chat_capture_wheel` `:1088-1117`; model `ChatLog` (`panels.rs:239-283`).
391x151 (`CHAT_SIZE`, measured, `panels.rs:256-258`), centred, standing where the commands window stands (`:1058-1063`); nine-part
frame `ChatBar_{Top,Center,Bottom}{Left,Center,Right}` stretched (`:1064-1075`); a scrolling list of `Univers10` lines in each line's
colour (`:1076-1083`); a 7x20 dark-blue rounded thumb (`:1084-1085`, not retail art). Rebuilt on every new line. PROVISIONAL: no
open/close animation, engine text wrapping (`:1031`).

### 1.9 Selected ship's name plate (stage 2 is moving it)

`name_plate`, `classic/panels.rs:834-888`: shown while a secondary ship is selected (`model.shown && !model.direct`). A centred row
4 px from the top: `ShipName_HUDComponent_Backdrop_{Left,Center,Right}_<Navy|Pirate|Procyon>`, the centre stretching with the name
(at least its own width); name in `UniversBold14` dark brown, `ShipName_HUDComponent_Text_Offset_From_Backdrop_TopLeft`.y below the
top. PROVISIONAL: placement, art set (the player's), font (`:852-853`). The suffix picks a faction inside each skin's art, so 9
variants exist.

### 1.10 Mission overlay

`overlay`, `classic/panels.rs:185-218`: the mission rules' full-screen texture `hud/overlay/<name>.png` centred at native size,
z 40. PROVISIONAL placement (`:188`). Not a layout part today.

### 1.11 World HUD (`classic/world_hud.rs`)

- **Ship-name banners** (`spawn_labels` `:265-302`, `place_labels` `:304-355`): the `ribbon` slice strip (`ShipNameBackdrop_{Left,
  Center,Right}_WhiteBanner` sizes) tinted by `banner_tint` (`panels.rs:513-524`: the rules' banner type, else the owner's colour, else
  red ours / blue theirs), width `l + r + max(c, text + 8)`; text `Immi14` x1.05 white, PROVISIONAL size and +3 px (`:283-287`);
  50 reference px above the projected point (`Offset_ShipName_Background`, `:346-348`); fades over 1 s within 150 units
  (`banner_alpha`, `panels.rs:502-511`). Replaced by `world.labels` (stage 1).
- **Target chevrons** (`spawn_reticle` `:231-243`, placement `:356-381`): four `ShipTargeted_Icon_Enemy` turned 0/90/180/270 degrees on the
  diagonals; size `clamp(edge * 0.3, 16 s, 40 s)`, distance `max(edge, 20 s) * 0.8 + size * 0.2` from the target's projected centre,
  `edge` = projected hull radius. *Not confirmed:* the source of 0.3/0.8/0.2. Replaced by `world.target`.
- **Objective indicator** (`navigation`, `:143-205`): two **3D meshes** `SELECTION_INDICATOR_COMPASS_SMALL.glb` (on the selected
  ship) and `SELECTION_INDICATOR_ARROW_SMALL.glb` (on the command ship, turned to `objective_goal`, hidden without one), scaled
  `radius * ring / 5.9`; plus a PROVISIONAL backing disc (radius 5.2, blue 80%, eyeballed, `:165-177`). Replaced by `world.ring`
  (a flat picture, not the meshes).
- **Lob marker** (`lob_marker`, `:32-58`): a 3D mesh `LOBTARGET_<WEAPON>[_HAS_NO_FIRING_SOLUTION].glb` on the sea under the mouse
  (PROVISIONAL size and plane, `:32-34`). Not a layout part; stays world rendering.
- **End line** (`end_line`, `:60-87`) and **loading cover** (`:89-119`, not retail): full-screen texts. Not layout parts.

### 1.12 Options menu and context cursors (`classic/options_menu.rs`)

- **Menu** (`draw`, `:15-46`): the variant's four corners (`OPTIONS_MENU_{ENEMY,FRIENDLY,SELECTED}_SHIP_BACKGROUND_{TOPLEFT,TOPRIGHT,
  BOTTOMRIGHT,BOTTOMLEFT}`, `options_menu.rs:207-227`) at fixed (-66,-68), (0,-68), (0,0), (-66,0) from the centre (`:32`; *not
  confirmed* where these numbers come from); icons `OPTIONS_MENU_BUTTON_*` at `OPTIONS_MENU_SLOT_OFFSET_{i}_OF_{n}` (n = 3 or 4,
  `options_menu.rs:583`), 35% alpha when disabled (`:40-42`). The icons have O/D art in the data, unused. The centre keeps 70 px from
  the window edge (PROVISIONAL, `options_menu.rs:604-608`). Replaced by `pointer.menu` (stage 1).
- **Context cursors** (`draw_cursor`, `:51-90`): the `Cursor_*` sprite the shared `context_cursor` picks (`options_menu.rs:686-767`)
  at the mouse plus its hot spot `Offset_<sprite>` (`:71-72`); `FocusPolicy::Pass`, z 180. Replaced per key by `pointer.cursors`.

### 1.13 Star map (`classic/starmap.rs`)

Opened by the shared `starmap.rs` (`Starmap`, `StarmapContents`). `build` `:51-110`, `animate` `:112-137`, `redraw` `:142-229`.
- Root: full screen, blue `(0, 0.1, 0.3)` fading to 95% over `OPEN_SECS` 1 s (PROVISIONAL, `:14`, `:62-69`, `:127`).
- World lines: `MapBackdrop_TopLeftCorner` fitted to each window quarter and mirrored (flip x / y) into the four quadrants, fading in
  over 1 s (`:70-80`; PROVISIONAL layout, `:5-6`).
- Square: side 0.92 x window height, centred; the mission backdrop `maps/<id>/backdrop.png` stretched in it (`:81-99`).
- Alien text: 10 (PROVISIONAL `:16`) `MapBackdrop_RandomText0` strips at pseudo-random places scrolling right at 10..100 px/s,
  wrapping, fading in over 0.8..1 s of the open animation (`:100-109`, `:130-136`).
- Icons, rebuilt every frame (`:155-194`): `MAPBACKDROP_ICON_PRIMARYSHIP_FRAME0..3` and `MapBackdrop_Icon_ObjectivePoint_Frame0..3` at
  0.1 s a frame (`FRAME_SECS`, `:15`, `:160`), `MapBackdrop_Icon_{AlliedShip,EnemyShip,Whale}`, each turned by `-yaw` about the
  untrimmed box centre (PROVISIONAL sign, `:6`); off-square icons skipped.
- Objectives panel: blue box with a 3 px gold border at (8, 8), "Objectives:" white over the task text in gold `LABEL_GOLD`, `Univers12`
  (`:196-218`). Labels: gold text centred under their point (`:219-228`). Not retail art (drawn boxes).
- Replaced by `screens.map` (stage 1; stage 2 adds the open animation).

### 1.14 Other classic battle-screen parts (not inventoried here)

`classic/boarding_bar.rs` (BOARDINGSTATUS_* bar over a live fight, PROVISIONAL position, `:1-3`), `classic/mission_ui.rs` (speech banner,
subtitles, letterbox), `classic/player_names.rs` (skirmish player list, `PLAYER_NAMES_WINDOW_*`), `classic/battle_notice.rs` (network
line). Stage 3 as scoped here does not cover them; removing "the Rust classic HUD" must say whether they go too (open question Q6).

---

## 2. What differs per faction

From `hud/sprites/<name>/<skin>.json` (untrimmed size; trim l,t,r,b) and `hud/hud.json` (`TopLeft X, Y`). Sprites not listed here
are the same size in all three sets (options menu icons and most corners, cursors' hot spots except two, gun icons, radar icons,
fleet slots, status icons, map icons, banner ribbon). Script used: a throwaway reader of the sidecars, not committed.

### 2.1 Composed main bar (`hud/bar/<skin>.json`)

| | Navy | Pirate | Procyon |
|---|---|---|---|
| bar size | 549 x 76 | 503 x 92 | 538 x 90 |
| LeftDetail | x 0, w 57 | 0, 52 | 0, 81 |
| PAUSE | 56, 74 | 52, 51 | 81, 56 |
| FleetFormations | 129, 62 | 103, 53 | 137, 63 |
| Panic | 190, 43 | 156, 48 | 200, 34 |
| ShipIcon | 232, 102 | 204, 88 | 234, 66 |
| Health trough | 333, 9 | 292, 21 | 300, 7 |
| Combat trough | 341, 9 | 313, 8 | 307, 7 |
| Sail trough | 349, 21 | 321, 23 | 314, 22 |
| Chat | 369, 62 | 344, 52 | 336, 71 |
| Movement | 430, 62 | 396, 56 | 407, 51 |
| RightDetail | 491, 58 | 452, 51 | 458, 80 |

Every part's `height` in the file equals the bar height. Navy parts share one edge pixel (PAUSE starts at 56 inside a 57-wide
LeftDetail); Pirate/Procyon widths drop transparent right columns (`tools/compose_bar.py` docstring). The Pirate **health** trough is
21 wide where Navy's is 9: the troughs are not in the same order of widths across sets.

### 2.2 Sprite sizes that differ (Navy | Pirate | Procyon)

| sprite | Navy | Pirate | Procyon |
|---|---|---|---|
| `COMPASS_OVERLAY` | 128x123 | 132x123 | 132x123 |
| `Compass_Background` | 98x99 | 100x100 | 100x101 |
| `HUDRadar_Sweep_Frame*` | 99x99 | 97x97 | 97x97 (identical trim on all 10 frames: *not confirmed* the Procyon sweep animates) |
| `SpeedControl_CurrActive{0..3}_NextActive*` | 86x101 | 96x108 | 95x108 |
| `TalkingHead_Solid_Background` | 127x123 | **160x121** (trim left 29) | 132x123 |
| `TalkingHead_Portal_Open`, `..ClosedToOpen9` | 81x81 | 81x81 | **1x1** (no art: Procyon's open iris is empty) |
| `TalkingHead_Portal_VoiceBox_Frame0` | 56x10 | 56x10 | 56x16 |
| `WeaponBar_ShipIcon_Background` | 148x256 | 153x256 | 148x256 |
| `ShipBar_TopDetail` / `StretchedCenter` / `BottomDetail` | 149x52 / 149x51 / 149x56 | 162x53 / **161x33** / 162x55 (left trim 8-12) | 149x52 / 149x51 / 149x56 |
| `FormationBar_{Left,Center,Right}` heights | 76 | 76 | 79 |
| `ChatBar_*` row heights (top / centre / bottom) | 9 / 2 / 65 | 14 / 4 / 60 | 16 / 7 / 58 |
| `MainBar_*` buttons, details, troughs | 76-77 high | 92-94 high | 90-91 high |
| `MainBar_ShipStatus_{Health,CombatStrength,SailPower}` (fills) | 6x32 | 5x27 | 4x31 |
| `ShipName_HUDComponent_Backdrop_*` | 47 high, sides 53 | 49 high, sides 64/60 | 49 high, sides 63/61 |
| `PLAYER_NAMES_WINDOW_*` | 197 wide | 196 | 194 |
| Formation icons Column, Diamond, LineAbreast and the attack icon | 50-54 wide | 1-2 px different | as Navy |
| `Cursor_*` (focus, select, attack, can't) | e.g. focus 76x65 | 89x70 | 105x76 |
| `OPTIONS_MENU_SELECTED_SHIP_BACKGROUND_BOTTOMRIGHT` | 67x67 | 67x67 | 67x71 |

### 2.3 Offsets that differ (Navy | Pirate | Procyon)

| offset | Navy | Pirate | Procyon |
|---|---|---|---|
| `COMPASS_WINDOW_BACKGROUND` | 18,12 | 18,10 | 18,10 |
| `RADAR_SWEEP_OFFSET_FROM_TOPLEFT` | 17,13 | 19,12 | 21,13 |
| `Move_ToggleWeaponBar_Detail_Down` / `Move_ToggleShipBar_Detail_Down` | 0,30 / 0,31 | 0,28 / 0,28 | 0,28 / 0,28 |
| `Right_TalkingHead_Character_From_TopLeft` | 7,11 | **37,11** | 10,11 |
| `Right_TalkingHead_PortalOverlay_From_TopLeft` | 7,11 | **35,11** (2 px left of the face) | 10,11 |
| `MainBarExtension_TopLeft_Offset_From_MainBar_TopLeft` | 48,-70 | 30,-58 | 50,-60 |
| `MainBar_ShipIcon_Offset_From_Background_TopLeft` | 24,16 | 21,27 | 10,26 |
| `MainBar_ShipStatus_Health_Offset_From_MainBar_TopLeft` | 1,21 | 14,35 | 3,30 |
| `MainBar_ShipStatus_Combat_Offset_From_MainBar_TopLeft` | 1,21 | 2,35 | 2,30 |
| `MainBar_ShipStatus_SailPower_Offset_From_MainBar_TopLeft` | 0,21 | 3,35 | 2,30 |
| `PRIMARY_SHIP_STATUS_ICON_OFFSET_FROM_PRIMARYSHIPICON_TOPLEFT` | 7,4 | 7,4 | 8,4 |
| `Offset_FormationBar_Icons` | 60,18 | 60,12 | 60,15 |
| `SHIPBAR_OFFSET_Y_FROM_TOGGLESHIPBAR_BUTTON` | 0,7 | 0,6 | 0,8 |
| `SHIPBAR_SHIPICON_ORIGIN_OFFSET_FROM_SHIPBAR_TOPLEFT` | 0,26 | 0,18 | 0,16 |
| `PLAYER_NAMES_WINDOW_*` (3 offsets) | 0 / 8 / 8 | -2 / 14 / 6 | -2 / 13 / 12 |
| `Offset_Cursor_Cant_Do_Anything...`, `Offset_Cursor_DoNothing` | -36,-23 / -8,-2 | -44,-26 / -10,-3 | -41,-25 / -8,-2 |

The same in all three: weapon-panel slot offsets (`WeaponBar_SlotOffset_From_TopLeft_00..79`), `Offset_WeaponBar_GunIcon` (6,0),
`Offset_WeaponBar_Recharge` (0,0), `WEAPONBAR_SHIPICON_OFFSET_FROM_TOPLEFT` (13,12), toggle button offsets, `Offset_ShipBar_ShipIcon`,
`Offset_FleetHelpBar_Icons`, options-menu slot offsets, `ShipName_HUDComponent_Text_Offset_From_Backdrop_TopLeft`.

### 2.4 What this means for one layout file

- Most differences are absorbed if a widget's size and position come from the **skin's** sprite size and offset (§4.1, §4.5): one
  widget, three looks. The Pirate housing (160 wide, portal at 35-37) and the Pirate ship bar (161 wide, 33 px rows) need nothing
  else as long as positions are expressed relative to the right edge and the art's own size, as the classic code does
  (`classic/panels.rs:444-449`, `:943-967`).
- Hard-coded numbers in the classic code that are **not** per skin and may be wrong outside Navy: the dial's click geometry (Navy
  86x101 for all, `panels.rs:852-862`), the dial's place (76, +44), the weapon panel height 255, the voice box (13, 103) and light
  (w - 52, 2) placements, the ship bar's 8 px post, the chat panel 391x151, the menu corners' (-66,-68). A layout written from the
  classic code inherits them; side-by-side screenshots per faction (§3) are the check.

---

## 3. Reference screenshots

Taken from this worktree's build (`cargo build --profile fast`, no `--mod`), the main checkout's vanilla import, 1280x720:

    XDG_DATA_HOME=<empty dir> PROCYON_OVERLAY=<scratch dir> PROCYON_ASSETS=<main checkout>/assets \
    game/target/fast/openprocyon --map the_maw --ship <class> --shot <png> --shot-frame 300 [--script menu-enemy | --starmap]

The empty `XDG_DATA_HOME` matters: without it the game loads the mods installed in the user folder (`modding.rs:396-401`), and an
installed HUD mod with its own `data/hud/layout.json` replaces the classic HUD in the picture. With it only the bundled default mods
load (`game-speed`, `free-camera`), as on a fresh install; the speed plate (§1.7) is therefore in the pictures. `PROCYON_OVERLAY`
keeps the run from rebuilding the main checkout's overlay (`paths.rs:59-62`).

**Folder:** `local/hud-stage3/` in the worktree this note was written in (the one checked out on `hud-layout-stage3-plan`),
git-ignored (`local/`). Classes: `Ship_Navy_Frigate`, `Ship_Pirate_Galleon`, `Ship_Procyon_Frigate`. Files: `<faction>.png` (battle),
`<faction>_menu.png` (`--script menu-enemy`), `<faction>_map.png` (`--starmap`). `local/hud-stage3/README.txt` there repeats the
commands; all nine runs exited 0 and each has its log beside it. The folder is not in git and is lost with the
worktree; copy it before removing the worktree.

---

## 4. Draft format: what the layout format lacks (written in the style of `docs/hud-layout.md`)

Everything below is a proposal for review; keys and names are PROVISIONAL. Each item says how the classic code does it today and what
shared state it would need that is not shared yet.

### 4.0 Reference units

A layout made from retail art wants retail numbers. A widget may set `"units": "ref"`: its own and its descendants' lengths are then
**reference px** (1/960 of the window height, the classic `hud_scale`), so `COMPASS_WINDOW_BACKGROUND`'s 18,12 is written as 18,12
and not 20.25,13.5. Default `"layout"` (1/1080). Every edge is rounded to whole physical px in both units, as the classic HUD does
(`panels::snap`), so a retail-unit layout can match the classic HUD pixel for pixel.

- Classic today: `hud_scale` + `px`/`snap` everywhere (§1.0).
- `--check-mod`: `units` is `ref` or `layout`.
- New shared state: none.

### 4.1 Sprite pictures

```json
{"type": "image", "sprite": "Compass_Background", "at": "@COMPASS_WINDOW_BACKGROUND"}
{"type": "button", "action": "pause", "sprite": "MAINBAR_IS_NOT_PAUSED_BUTTON",
 "on_sprite": "MAINBAR_IS_PAUSED_BUTTON", "active": "paused"}
```

| key | |
|---|---|
| `sprite` | a retail HUD sprite by name, in the player's art set (`hud/sprites/<name>/<skin>/...`). Text bindings in braces are filled (`"{ship.icon}"`, `"ShipStatus_Icon_{item.status}_Frame0"`); a name the set lacks hides the widget, as the classic `filter_map`s do |
| `size` | default: the sprite's untrimmed reference size (in the widget's units). Given, the untrimmed box is stretched over it (`put_box`) |
| `skin` | `"player"` (default), `"menu"` (the front-end Navy set, as the speed plate's arrows), or a set name |
| `states` | default `true` on a `button`: the sprite's `CursorOver`/`CursorDown` art shows while hovered/pressed (a state the set lacks shows the idle art). `false` for none |
| `on_sprite` | the sprite shown (with its own states) while `active` holds: PAUSE's paused art, the movement button's advanced art, a formation's `_ACTIVE` art, hold fire |
| `idle` | `false`: draw nothing while idle (only hover/pressed/on art), for buttons whose idle art is already in a composed backdrop such as the main bar (`BarButton`) |
| `clip` | `true`: art past the widget's box is not drawn (`show_region`) |
| `crop` | `[x, y, w, h]` in reference px of the untrimmed box: draw only that part |
| `flip` | `"x"`, `"y"` or `"xy"` (the star map's world-line quadrants) |
| `turn` | degrees clockwise, or a binding (`item.yaw` on the map); the untrimmed box turns about its centre |

Placement is **trim-aware**: the trimmed PNG lands where the untrimmed sprite would, at the PNG's own resolution (a mod's 2x PNG
stays sharp). The widget's box is the untrimmed box, and a button takes the pointer on the whole box, as the classic HUD does
(open question Q4).

- Classic today: `Ctx::put`, `put_box`, `states`, `toggle`, `BarButton`, `CommandArt` (`classic/panels.rs:98-109`, `:226-258`,
  `:760-762`), `sprites::Sprite::view/show_region` (`sprites.rs:169-210`).
- Today's `image` widget stretches the trimmed PNG over its box (`layout/mod.rs:878-897`) and picture bindings are sprite names
  loaded the same way (`layout/mod.rs:1149-1166`), so retail art drawn through `src` today is misplaced by its trim. `sprite` is a
  second source, not a change of `src` (`src` stays a path for mods' own pictures).
- `--check-mod`: with imported assets, a fixed `sprite` name exists in at least one art set and warns per set that lacks it; a
  templated name is checked for each value its binding can take where that is a finite list (engine orders, formations, states).
  `on_sprite` needs `active`; `idle: false` needs a `button`.
- New shared state: none (the art set is `HudData`, already a resource).

### 4.2 Frame animations and frames by value

```json
{"type": "image", "sprite": "HUDRadar_Sweep_Frame{frame}", "frames": 10, "fps": 10}
{"type": "image", "sprite": "SpeedControl_CurrActive{engine.index}_NextActive{engine.index}"}
{"type": "image", "frames": ["TalkingHead_Portal_Closed", "TalkingHead_Portal_ClosedToOpen{frame}", 10, "TalkingHead_Portal_Open"],
 "by": "head.open"}
```

| key | |
|---|---|
| `frames` | a count `n` (the name's `{frame}` runs 0..n-1), or a list of names where a number after a templated name repeats it that many times |
| `fps` | frames a second, looping; `clock`: `game` (default, stops while paused) or `real` |
| `by` | a value binding 0..1 picks frame `round(v * (n - 1))` instead of a clock (the iris) |

A frame by a discrete state is a text binding in the sprite name: new integer texts `engine.index` (0..3, Stop..Emergency) and, per gun
bank, `item.state` (`ready`, `recharging`, `destroyed`, `out_of_range`) mapped to sprites with a small table:
`"sprite": {"by": "item.state", "ready": "WeaponBar_GunBankCanHitTarget", "recharging": "...", ...}`.

- Classic today: sweep 10 frames at 0.1 s (`classic/panels.rs:610-619`); iris `round(open*11)` (`:132-135`); voice box 4 frames at
  10 fps while speaking and open, else Off (`:592-596`); dial by engine order index (`:572-579`); bank frame by `BankState::index`
  (`:704`); status icons 6 frames at `STATUS_FPS` (`:1011`, `panels.rs:618-645`); map icons 4 frames at 0.1 s real time
  (`classic/starmap.rs:160-168`).
- The voice box needs a condition for "fully open": new flag `head.opened` (`open >= 1`). Docking/boarding icons need `docking` /
  `boarding` (exist) and per fleet row `item.docking`/`item.boarding` (exist).
- `--check-mod`: `frames` count >= 1, `by` is a value binding, `fps` > 0, `{frame}` only with `frames`.
- New shared state: `engine.index` (from `Ship.order`, already read by the layout snapshot as `engine`), `item.state` (from
  `combat::bank_state`, already computed per bank in the snapshot for the existing gun flags), `head.opened` (from `HeadState.open`).

### 4.3 Sprite gauges

```json
{"type": "gauge", "value": "ship.hull", "shape": "crop", "sprite": "MainBar_ShipStatus_Health", "from": "bottom",
 "at": "@MainBar_ShipStatus_Health_Offset_From_MainBar_TopLeft"}
```

`shape: "crop"`: the sprite drawn in its untrimmed box, of which only the part `round(v * length)` reference px long from `from`
(`bottom`, `top`, `left`, `right`) shows; the rest is cut, not squeezed. Rounded to whole reference px as the classic bars are.

- Classic today: `clip` keeps the bottom `round(h * v)` (`classic/panels.rs:640-660`) for the three status bars, the recharge bars
  and the fleet health strips (`:1001-1007`).
- `--check-mod`: `sprite` required with `crop`; `fill`/`track` paints not allowed with it (the trough is a separate image).
- New shared state: none (`ship.hull`, `ship.crew`, `ship.sail`, `item.recharge`, `item.health` exist).

### 4.4 Radar

```json
{"type": "radar", "at": "@COMPASS_WINDOW_BACKGROUND", "size": {"sprite": "Compass_Background"}, "radius": 0.47,
 "icons": {"enemy": {"sprite": "HUDRADAR_ICON_ENEMYSHIP_FRAME0"}, "friend": {"sprite": "HUDRADAR_ICON_FRIENDLYSHIP_FRAME0"}}}
```

Draws one icon per ship of the shared `Contacts` (at most 16 per side) at its bearing and range inside the box: centre of the box,
`radius` times the box width for the full range; ahead is up. The radar is a picture only; the click that opens the map is a `button`
with `action: "map"` over it (it exists), whose `sprite` states give the face its hover/pressed art.

- Classic today: `Contact` nodes placed by the shared `update_contacts` from the view's `Radar` resource (`panels.rs:720-741`,
  `classic/panels.rs:363-370`, `:382`). `world.ring.contacts` already draws the same list on the ring (docs/hud-layout.md "The ring under the ship").
- `--check-mod`: `radar` only in `screens.battle`; `icons` keys `enemy`, `friend`.
- New shared state: none (`Contacts` is shared). The view-inserted `Radar` resource and `Contact` component become unused once the
  classic HUD goes.

### 4.5 Positions and sizes from per-skin retail offsets

```json
"at": "@COMPASS_WINDOW_BACKGROUND"
"at": ["@WeaponBar_SlotOffset_From_TopLeft_{item.bank:02}", "@Offset_WeaponBar_GunIcon"]
"at": [0, "@Move_ToggleWeaponBar_Detail_Down.y", "-WeaponBar_ToggleDetail.h"]
"size": {"sprite": "TalkingHead_Solid_Background"}
```

`at` may be a hud.hdt offset name prefixed `@` (its `TopLeft X, Y` in the player's art set, reference px), a list of such terms summed
(each an offset, a number pair, or a single axis `.x`/`.y` of an offset, or a sprite size `.w`/`.h`, with `-` to subtract), or the
plain `[x, y]` it is today. `size` may name a sprite whose untrimmed size it takes. An offset the set lacks reads 0, as
`sprites::offset` does (`sprites.rs:314-316`), and is reported by `--check-mod`.

- Classic today: `offset(&hud, name)` and `size_of` arithmetic at build time everywhere (§1).
- Alternative considered: per-skin override blocks (`"skins": {"Pirate": {"at": [37, 11]}}`). Rejected as the default because the
  data already holds the per-skin numbers; kept as an escape hatch for the hard-coded classic numbers (§2.4) if footage shows they
  differ per faction (Q3).
- `--check-mod`: every `@name` exists in `hud/hud.json` for at least one set; `.x/.y/.w/.h` only where they apply; `{item.bank}` only
  in a repeat over guns.
- New shared state: none at runtime (offsets are read when the tree is built; the tree is rebuilt on a skin change, as now).

### 4.6 Gun banks at their slot offsets

```json
{"type": "repeat", "over": "guns", "place": "slots", "children": [ ... ]}
```

`place: "slots"`: each bank's cell stands at `WeaponBar_SlotOffset_From_TopLeft_{bank:02}` of the art set (bank = the class's bank
number, not the list index). New text binding `item.bank` (the bank number) for templated offsets inside the cell.

- Classic today: `classic/panels.rs:481-497`. Stage 1's `place: "sides"` lays banks out by where their guns stand
  (`layout/mod.rs:766-`), which is the layout's own invention, not retail.
- `--check-mod`: `slots` only over `guns`; `grid` not allowed with it.
- New shared state: the bank number per gun item (the layout snapshot has `banks()`; the number is there, only not bound).

### 4.7 Composed backdrops

The main bar is one composed image per faction (`hud/bar/<skin>.png`) with part boxes in `hud/bar/<skin>.json`. A layout keeps using
it: an `image` with `src: "hud/bar/{skin}.png"`, size from the JSON, and the parts as widgets at `"at": "@bar.<sprite>"` (a new
offset namespace reading `hud/bar/<skin>.json`'s `x` and `width`), with `idle: false` buttons. New text binding `skin` (lower case).
Alternative: draw the 11 parts as separate sprites (seams at fractional scales: the reason the bar was composed, `tools/compose_bar.py`).

### 4.8 `extends` with edits by `id` (moved from stage 2)

```json
{"extends": "content", "edits": [
  {"id": "speed-dial", "set": {"at": [80, 0]}},
  {"id": "weapon-panel", "remove": true},
  {"id": "main-bar", "add": [{"type": "button", "id": "my-button", "...": "..."}], "before": "chat-button"}
]}
```

| key | |
|---|---|
| `extends` | `"content"` (the shipped retail layout) or `"base"` (the file this one overlays: the next mod down, else content) |
| `edits[].id` | a widget's `id` anywhere in the base (unique, already required by docs/hud-layout.md "Widgets") |
| `set` | keys merged into that widget (a key set to `null` removes it) |
| `remove` | `true` removes the widget and its children |
| `add` | widgets added as its children, at the end or `before`/`after` a child id |
| `replace` | a widget put in its place |

Edits apply in order; `styles`, `world`, `pointer` entries merge by key. Without `extends` a file replaces the base, as now.

- Classic today: no equivalent (a mod overlays whole files; `content/` is overlaid like a mod, `assets_dir()` `paths.rs:64`).
- `--check-mod`: every `id` exists in the base after the earlier edits; a removed id is not edited again; ids stay unique after adds.
- New shared state: none. Every widget of the retail file gets a stable `id` (they become part of the modding contract; Q5).

### 4.9 Smaller gaps

| gap | classic today | proposal | new shared state |
|---|---|---|---|
| a 9-slice picture (chat frame, commands window, ship bar, name plate, banner ribbon) | stretched pieces (`classic/panels.rs:776-785`, `:1064-1075`, `:952-959`, `:862-880`), `sprites::slice` strips | `"slice": ["ChatBar_TopLeft", ... 9 names]` or `"slice": "tooltip"` (a `data/hud/slices.json` group); widths from the corner sprites | none |
| a row of N stretched centre pieces (ship bar rows) | `rows - 1` copies (`:952-958`) | `repeat` over a new count list `fleet.rows` (`ceil(n/2)`) | `fleet.rows` |
| a picture's own colour per state (bank frame yellow when armed, pulse) | `update_guns` tints (`:686-714`), PROVISIONAL | `on` styles with `tint` (exists); pulse: `"tint": {"pulse": ["#ffe64d", "#ffffff"], "hz": 2}` | none |
| the mission overlay texture | `overlay` (`classic/panels.rs:185-218`) | binding `mission.overlay` (a path) on an `image` with no `size` (native size) | `mission.overlay` |
| ship-bar toggle anchor (`ShipBarAnchor`) and centred-but-above-toggle ship bar | `ship_bar_bottom` (`:745-749`) | a widget rule `"keep_above": "<id>"`: centred as placed, never lower than just above that widget | none |
| dial click segments per art set | Navy 86x101 centres for all (`panels.rs:852-862`) | a `button` per order with `action: "engine.<order>"` (exists) over per-skin boxes, or keep the dial's nearest-centre rule with centres given in the layout | per-skin centres (*not known*: Q3) |
| star map alien text, quadrant lines, fades | `classic/starmap.rs:70-136` | `flip` (§4.1), a `scroll` key on `image` (`[min, max]` px/s, `count`, random rows), stage 2's open animation for fades | none |
| the objective indicator meshes | 3D meshes (`world_hud.rs:155-178`) | out of the layout: keep the meshes as world rendering when `world.ring` is absent (Q2) | none |

---

## 5. Slice plan and open questions

Each PR adds one slice of `content/data/hud/layout.json` (the retail layout) and removes the classic Rust code it replaces, smallest
first. Check per PR: the same `--map the_maw --ship <class> --shot-frame 300` screenshots for the three factions (§3), classic (before)
against layout (after), with `tools/visdiff.py` where the slice does not animate; plus the slice's own unit tests and `--check-mod` on
the shipped file. Until the last PR, a part the shipped file leaves out is drawn by the classic view (the stage 1 rule).

0. **Format groundwork, no retail file yet**: `units: "ref"` with snapping (§4.0), `sprite` pictures trim-aware with `states`,
   `on_sprite`, `idle`, `clip`, `size` from a sprite (§4.1), `@offset` positions (§4.5), `skin` binding. Tests on a test layout; no
   behaviour change. (Could split: units + offsets, then sprites.)
1. **`extends` by `id`** (§4.8): needed before `content/` ships a layout, or every mod that touches the HUD must copy the whole retail
   file. Check: a test mod that moves one widget of a test base.
2. **Weapon panel**: outline, `place: "slots"`, bank frame by `item.state`, icon button, recharge `crop` gauge, PROVISIONAL tints,
   the auto-fire line (§4.2, §4.3, §4.6). Removes `weapon_panel`/`update_guns`/`GunSlot`. Smallest self-contained part with gauges.
3. **Talking head**: housing, portrait, iris by `head.open`, light, voice box (`frames`, `fps`, `head.opened`), ship-bar toggle.
   Removes `talking_head`/`head_art`/`HeadFrames`. Check also with `--script talk` (the shared code's talk smoke, `panels.rs:657`).
4. **Compass corner**: radar face button with states, sweep animation, `radar` widget, overlay, weapon toggle, speed dial by
   `engine.index` and its click (§4.4). Removes the compass block of `build`, `update_dial`, `update_sweep`, `radar_face`, `Radar`.
5. **Main bar**: the composed backdrop and part widgets (§4.7), status gauges, ship portrait and status icon (`frames` at
   `STATUS_FPS`). Removes `BarLayouts` drawing, `spawn_part`, `bar_button_art`, `update_gauges`, and moves the status icon animation
   out of the shared `update_docking_status`.
6. **Ship bar and commands window**: slices, `fleet.rows`, slot backgrounds by `item.selected`, health crop, status frames, formation
   and help buttons with `on_sprite`. Removes `fleet_art`, `commands_window`. (Chat and name plate are stage 2's.)
7. **Speed plate** (not retail, `speed_control` condition): could instead move into the `game-speed` mod as an `extends` edit (Q7).
8. **Star map, banners, chevrons, menu, cursors as retail data** (they already have layout keys): only the art they need
   (`flip`, `scroll`, `turn`, frames) and the retail entries in the file. Removes `classic/starmap.rs`, the banner/reticle half of
   `classic/world_hud.rs`, `classic/options_menu.rs`.
9. **Chat History panel and name plate as retail data** (added 2026-12-04: stage 2 moved their format, not their retail look, so
   the classic view still drew them): the ChatBar frame, the lines and the thumb; the faction's ShipName plate. Removes
   `chat_panel`, `name_plate`, `BarLayouts`.
10. **Remove the classic view's HUD paths**: `classic_draws` and `LayoutHud` go (every part is always drawn by the layout), the
   classic HUD markers that only the classic view tagged. One flag stays: whether the layout draws `world.ring`, so the retail
   objective indicator's meshes (world rendering, A2) hide under a layout's ring, as today. Check: the full gate plus a playtest
   per faction.

### Open questions for the owner

- **Q1. Order and size.** Is `extends` (slice 1) wanted before the first retail slice ships, as proposed, or after the whole retail
  file is in? And may slice 0 land without any shipped layout (format only)?
- **Q2. World meshes.** The classic objective indicator is two retail 3D meshes plus a PROVISIONAL disc, and the lob marker is a mesh.
  Keep them as world rendering outside the layout (so "one HUD" means the screen-space HUD), or add a mesh source to `world.ring`?
- **Q3. Per-faction numbers the code hard-codes** (§2.4: dial click centres, dial place, voice box, light, 255 panel height, chat
  size, menu corners). Faithful stage 3 means copying them as they are; can you check them against Pirate and Procyon footage or
  play, or should they stay single numbers marked PROVISIONAL?
- **Q4. Click boxes.** The classic HUD takes clicks on a sprite's whole untrimmed box. Keep that, or only on opaque art?
- **Q5. Ids as a modding contract.** Every widget of the retail file gets an `id` mods can `extends` against; renaming one breaks
  mods. Is a naming scheme wanted (e.g. `bar.pause`, `compass.dial`), and is the retail layout's id list frozen at stage 3?
- **Q6. Scope of "remove the Rust classic HUD".** `boarding_bar.rs`, `mission_ui.rs`, `player_names.rs`, `battle_notice.rs`, the end
  line and the loading cover are classic battle-screen drawing not covered by stage 3 as written in docs/hud-layout.md. In stage 3, or
  a later stage?
- **Q7. Not-retail parts in the retail file.** The speed plate (game-speed mod), the "AUTO FIRE ON" line and the PROVISIONAL bank
  tints: ship them in `content/`'s retail layout, or move them out to mods/edits?
- **Q8. Animation clock.** The classic HUD animates on game time (stops while paused), the map on real time. Is pausing the sweep,
  the voice box and the status icons right for the original? (Not confirmed; affects the `clock` default.)
- **Q9. Units.** `units: "ref"` (1/960) beside the layout unit (1/1080), or convert the retail numbers to layout units in the file?

### Owner's answers (2026-12-03)

- **A1.** Slice 0 (format only, no shipped layout) may land on its own. `extends` (slice 1) lands before any retail slice ships.
- **A2.** The objective indicator's meshes and the lob marker stay world rendering outside the layout: "one HUD" means the
  screen-space HUD.
- **A3.** Copy the hard-coded numbers as they are, marked PROVISIONAL; the owner checks each faction by play when its slice lands.
- **A4.** Clicks keep the sprite's whole untrimmed box, as the classic HUD (and retail) does.
- **A5.** Widget ids follow a `part.thing` scheme (`bar.pause`, `compass.dial`). They may change during stage 3 and are frozen when
  stage 3 ends.
- **A6.** The boarding bar, mission texts, player names, battle notices, the end line and the loading cover are a later stage, not
  stage 3.
- **A7.** The speed plate moves into the `game-speed` mod as an `extends` edit. The "AUTO FIRE ON" line and the PROVISIONAL bank
  tints stay in the retail file, marked not retail (without them the feedback is lost).
- **A8.** Keep today's clocks as the defaults: HUD animations on game time (they stop while paused), the map on real time. Not
  confirmed against the original; marked so.
- **A9.** The format gets `units: "ref"` (the retail reference pixels), so the retail file's numbers stay the retail data's and can
  be checked against it.

### Owner's answers (2026-12-04)

- **A10.** The removal of the classic paths waits for the chat panel and the name plate: slice 9 moves them into `retail.json`,
  slice 10 removes the paths.
- **A11.** When `LayoutHud` goes, one flag stays: whether the layout draws `world.ring`. The retail meshes hide under a layout's
  ring (the sequel HUD's), as today.

### Slice 0 as built: changes from the §4 drafts

Slice 0 (`units`, `sprite`, `@` terms, `skin`) is documented in docs/hud-layout.md "Retail art". Where the code showed a better way
than §4.0, §4.1 and §4.5:

- **Rounding (§4.0).** The draft said every edge is rounded to whole pixels as `panels::snap` does. The classic HUD places its
  sprites with `Ctx::put`: position rounded, size rounded on its own, and the art inside by `snap_span`. Only its click boxes
  (`Ctx::abs`) put both edges on rounded positions. A layout box is placed like `put` in both units (the code layout units already
  used), so a sprite lands on the classic pixels; snapping both edges moved bottom-anchored parts (the dial) by a pixel.
- **`@` syntax (§4.5).** All retail names take `@`: `"@NAME"` is an offset pair, `"@NAME.size"` a sprite's untrimmed size (in place
  of `"size": {"sprite": ...}`), and in `[x, y]` each length is a number or one expression such as
  `"@Move_ToggleWeaponBar_Detail_Down.y - @WeaponBar_ToggleDetail.h"` (in place of a flat list mixing pairs, axes and bare sprite
  names). Offsets and sprites share hud.hdt's name space, so the suffix, not the prefix, says which number is read. A pair
  expression sums pairs. In layout units a retail number is times 1.125.
- **Names with bindings in `@` terms** (`@WeaponBar_SlotOffset_From_TopLeft_{item.bank:02}`) are refused with "not supported yet":
  they come with `item.bank` in slice 2 (§4.6).
- **Clicks (A4).** A button with a sprite takes the pointer on the sprite's whole untrimmed box. A sprite `image` lets the pointer
  through, as every picture does: making sprite images solid blocked the radar face's hover under the solid compass overlay (the
  classic HUD puts a transparent `RadarButton` box on top for this). Art that must take clicks stands in a painted panel; a
  transparent fill counts. Seen while building: the classic toggle button takes clicks on its trimmed art only (its node's margins
  carry the trim), so A4's untrimmed box is a few px larger there.
- **`sprite` with bindings needs a `size`**, because the tree is built before the frame's values are read; `{ship.icon}` and
  `{ship.outline}` are exempt (read from the ship's class when the battle screen is built).
- **`states`** is for buttons only (an image has no pointer state); `idle: false` likewise. **`clip`** is any widget's `overflow`
  clip, not a crop of the art (`show_region`): with the widget's box on the part box the result is the same.
- **`skin`** on a widget also reads that widget's own `@` terms in its set, not only its sprite. The text binding `{skin}` is the
  player's set in lower case (`hud/bar/{skin}.png`), filled when the tree is built.
- **Nesting rounds.** Every level rounds its own place, as the classic tree does. The classic toggle button stands in the compass
  at the arm's place plus its offset (`Ctx::toggle` sums them before rounding); nested in the arm it lands a pixel lower in the
  Navy set at 720 px. A retail layout nests as the classic code does.
- **Same-pixel check** (`local/hud-s0/` in the slice 0 worktree, not in git): a test layout drew the compass background (a `map`
  button with states), the sweep's frame 0, the overlay, the weapon toggle, the speed dial by engine order and the weapon panel's
  background and outline from sprites at `@` places in ref units. Against the classic HUD (`--map the_maw --ship
  Ship_{Navy_Frigate,Pirate_Galleon,Procyon_Frigate} --only-mod --shot-frame 300`, 1280x720) every one sits on the same pixels in
  all three sets; the only differences are the sweep frame (the classic one animates) and the parts the test leaves out.
- Not in slice 0: `crop`, `flip`, `turn` (§4.1), frames (§4.2), the `crop` gauge (§4.3); they come with the slices that need them.

### Slice 1 as built: changes from the §4.8 draft

`extends` with edits by `id` is documented in docs/hud-layout.md "Changing another layout". Where it differs from §4.8:

- **One `extends` for every mod file.** The overlay builder already merges any mod JSON with `"extends": "<name>"` over the sibling
  `<name>.json`, and a file naming itself over the same file of the layers below (`modding::extends_parent`, docs/modding.md). A
  layout uses that: `"extends": "layout"` is §4.8's `"base"`, and mods stack without a second mechanism. §4.8's `"content"`
  keyword is dropped: `content/` is the lowest layer, so `"layout"` reaches it when no mod below has a layout. If the retail layout
  should be reachable past other mods, it can ship under a name of its own (`data/hud/retail.json`, with `layout.json` extending
  it) and be named directly; that choice is for the slice that ships it.
- **Top level as any mod file**: objects merge key by key (styles, fonts, world, pointer, screens), lists and values replace, then
  a top-level `set` (JSON pointers), then `edits`.
- **Insert beside a widget, add into one.** §4.8's `add` with `before`/`after` naming a child becomes two edits: `{"before"|"after":
  X, "insert": [...]}` puts widgets beside X in its list (no need to name the parent), and `{"id": X, "add": [...]}` appends to X's
  children. `set` (null removes a key), `remove` and `replace` are as drafted; `set` replaces whole keys (no deep merge inside one).
- **A bad edit is left out, not the file.** At launch the overlay applies the edits it can and logs the others; `check` and
  `--check-mod` report each as an error at `edits[i]`.
- **Circles** cannot happen in the overlay (it applies each file once, in order), so they are an error of `--check-mod`, whose
  resolver follows `extends` through the layers (`hud_layout::resolve`).
- **Places.** The merged layout is checked as one; problems in widgets an edit put in, or in keys an edit set, are reported in the
  edit (check marks them while merging); the rest at their place in the merged layout.
- `--check-mod` looks for the base in the required mods, `content/` and the import (its overlay has no `content/` layer; the
  layout check adds it).
- **Checked in game** (`local/hud-s1/` in the slice 1 worktree, not in git): a base layout mod and a mod requiring it that moves
  the speed dial (`set` `at`), removes the weapon panel, recolours the name plate (`set` `fill`, `edge`) and inserts a text after
  the name. With both mods (`--mod base --mod ext --only-mod`) the frame shows the four edits; `--check-mod` gives 0 errors with
  the base installed and the missing base at `extends` without it.

### Slice 2 as built: the weapon panel

The weapon panel is the first retail part in `content/` (`data/hud/retail.json`, ids `weapons`, `weapons.back`, `weapons.outline`,
`weapons.bank`, `weapons.bank.ready` / `.recharging` / `.destroyed` / `.out_of_range` / `.icon` / `.trough` / `.recharge`,
`weapons.auto_fire`); `weapon_panel`, `update_guns`, `GunSlot`, `AutoFireLabel`, the gun frames of `Frames` and the shared
`WeaponPanel` marker are gone (the panel's `show` is `weapons_shown & direct`). The format additions are in docs/hud-layout.md.

**Decision 1: the file's name.** The retail layout ships as `data/hud/retail.json`, and `content/`'s `data/hud/layout.json` is one
line, `"extends": "retail"`. A mod extends `"layout"` as before and mods still stack; `"retail"` reaches the retail layout past
the mods' `layout.json`; and the game can read the retail file whatever layout a mod ships, which decision 2 needs.

**Decision 2: a whole-file layout that leaves the weapon panel out.** Parts, as in stage 1: each part a layout has (`screens.battle`,
`screens.map`, ..., the `PARTS` list in `hud_layout.rs`) replaces the retail one, and each part it leaves out is taken from
`retail.json` when the game loads it (`hud_layout::fill_parts`, with the retail styles and fonts those parts may name; a part the
layout has, even emptied by an edit, stays its own). So:
- a layout with a battle screen of its own (the sequel HUD) gets no weapon panel but its own, and the classic view draws nothing of
  the battle screen, exactly as before (checked: the sequel HUD draws the same pixels as on main for all three factions, all but
  the mouse pointer it draws where the system pointer was);
- a layout without one gets the retail battle screen: the weapon panel from the file and, through the file's `classic: true`, the
  classic main bar, compass, talking head, ship bar and commands window, as before (checked in game with a labels-only layout);
- a layout whose battle screen is empty (`"battle": []`) keeps it as its own, so it gets no retail weapon panel, while the classic
  view, which draws when there is no battle screen to draw, still draws its parts;
- a layout that does not load (it is not an object, or a value has the wrong type) is replaced by `retail.json` alone, with an
  error in the log: the classic view no longer has a weapon panel to fall back on.
`classic` is a top-level key only the retail file has; the classic view draws its battle parts while the layout's battle screen
has it (`LayoutHud::classic`). It goes when the last part moves (slice 9). The classic tree has a root of its own
(`ClassicRoot`) beside the layout's, so rebuilding one does not remove the other.

Where it differs from the §4 drafts:
- **No `place: "slots"`.** `@` names take text bindings (`"@WeaponBar_SlotOffset_From_TopLeft_{item.bank:02} +
  @Offset_WeaponBar_GunIcon"`, new text `item.bank`, new format `{name:0N}`), filled when the widget is built. Each part of a bank
  is placed from the panel's corner by the sum, as the classic code did; a cell placed at the slot would round twice (slice 0,
  "nesting rounds"), and then nothing is left for `slots` to do. The repeat's cells stand at the panel's corner.
- **Frames by state are four images with `show`** (`item.ready`, `item.recharging`, `item.destroyed`, `item.out_of_range`), not
  §4.2's sprite table by `item.state`; no `item.state` text was needed. The classic frame list could shift its indices when a
  sprite was missing; a missing frame now hides only itself.
- **The icon is the button** (`sprite: "{item.icon}"`, `states: false`, 32x32: its whole box takes the click, A4). Seen while
  building: the import has `CursorOver` and `CursorDown` art for every `WeaponBar_GunIcon_*` (§1.3 said hud.hdt has none for the
  banks). The classic tints are kept (no behaviour change); using the retail hover art instead is `states: true` without the hover
  tints, for the owner to decide by play.
- **`crop` gauge** as §4.3, placed from the parent's corner like the frames (its part's top is rounded with the widget's place, as
  the classic bars were). `fill` and `track` are refused with it; the trough is the `WeaponBar_SlotBackground` image before it.
- **Tints (not retail, A7).** New: `when` (styles merged in order while their conditions hold, after `hover`, `pressed` and `on`),
  `item.hover` for a gun bank (its button is hovered or pressed: the frame lights with it), a `tint` by a value
  (`{"by": "pulse", "stops": [...]}`) and the value `pulse` (`panels::volley_pulse`, the classic 2 Hz real-time beat, shared code).
  A picture's tint now follows its widget's state (before, a sprite kept the tint it was built with).
- **`_comment`**: a key starting with `_` is a note for people anywhere in a layout (the retail file marks its PROVISIONAL numbers
  and not-retail parts with it, JSON having no comments).
- **Sprites fill the widget's box as resolved**, not the node's rounded box: a 126x230 outline at 0.75 px per reference px was
  stretched by up to a pixel (the outline's lines moved); slice 0's parts had sizes that round exactly.
- PROVISIONAL, copied from the classic code (A3): the panel's 255 px height, the auto-fire line's place (4, 258) and its 11 px
  size, the tints. The auto-fire line's box is 120x13, the text on its left, which lands on the classic pixels.

**Checked in game** (`local/hud-s2/` in this worktree, not in git): the §3 shots, `--map the_maw --ship
Ship_{Navy_Frigate,Pirate_Galleon,Procyon_Frigate} --only-mod --shot-frame 300`, main's build against this one at 1280x720: the
panel is on the same pixels in all three sets (outside it, only the black hole's beams and the ship's sparkle differ between runs).
`--script damage` destroys a Navy bank: frame, faded icon and empty bar the same (the icon at most 1 of 255 off, 0.25 against
64/255 alpha). With a temporary dev patch (not committed: auto fire on at frame 20, the enemies moved alongside and every bank
fired at frame 40, built into both binaries) the frames 45 to 160 match pixel for pixel: recharging frames, dimmed icons, bars
growing from the bottom and the "AUTO FIRE ON" line. A mod extending `layout` that moves `weapons` and removes `weapons.outline`
draws both edits. **Not seen:** the hover tints, the armed (lob bank) tint and the volley pulse; nothing scripted hovers or arms a
bank, and the patch's volleys did not wait long enough to catch. They are covered by unit tests of the style order only.

### Slice 3 as built: the talking head

The talking head is the second retail part in `retail.json` (ids `head`, `head.portrait`, `head.iris`, `head.housing`, `head.light`,
`head.voice`, `head.voice_off`, `head.toggle_arm`, `head.toggle_arm.art`, `head.toggle`); `talking_head`, `head_art`, `Head`,
`HeadFrames`, `VOICE_FPS` and `iris_frame` are gone from `classic/panels.rs`, and `"classic": true` no longer draws the head or the
ship-bar toggle. Who talks, when the iris opens and the toggle's click stay in the shared `panels::talking_head` and
`FleetButton::Ships`. The classic ship bar still opens above the toggle: its `ShipBarAnchor` is now computed from the same hud.hdt
numbers by the classic build (`ship_bar_anchor`) until the ship bar moves (slice 6). A whole-file layout without a battle screen
gets the retail head with the rest of the retail battle screen (slice 2's part rule); the sequel HUD, which has its own, is
unchanged. A layout with an empty battle screen (`"battle": []`) gets no head and no ship-bar toggle either, so it has no button
that opens the ship bar; a layout that does not load falls back to `retail.json`, head included.

Where it differs from §4.2:
- **`{frame}` in the sprite's name, `frames` a count or a list of texts.** The iris is `"sprite": "TalkingHead_Portal_{frame}"` with
  the twelve texts `Closed`, `ClosedToOpen0` ... `ClosedToOpen9`, `Open`, so the draft's mixed list with a repeat count is not
  needed; a count (`"frames": 10`, `{frame}` = 0..9) serves the sweep and the status icons to come. The widget's box is the first
  frame's. Only an image animates.
- **`fps` or `by`, exactly one.** `fps` loops on game time (A8: it stops while paused; `clock: real` is left for slice 8, the map,
  which needs it). `by` is `round(v * (n - 1))`, as the classic `iris_frame`.
- **Voice box: two images**, the animation shown with `head.speaking & head.opened` and `VoiceBox_Off` with the opposite, rather
  than a frame list that ends on `Off`.
- **New conditions `head.closed` and `head.opened`** (`head.open` is 0, or 1): the face shows while the iris is not shut, as the
  classic face did, and the light and voice box only while it is fully open.
- **The face** is `{head.portrait}` in an 80x80 box at `Right_TalkingHead_Character_From_TopLeft` (the faces are 81x81 untrimmed,
  stretched over 80 as the classic code did).
- **Clicks (A4):** the head is a transparent painted panel (the housing's whole box takes the clicks, as its art did), the toggle's
  arm likewise, and the button `head.toggle` (`action: ships`, with its hover and pressed art) stands in the head at the arm's place
  plus its offset, summed before rounding as the classic `toggle`.
- PROVISIONAL, copied from the classic code (A3): the light at (housing width - 52, 2), the voice box at (portal x + 13, 103), the
  10 fps voice box (`Talking Head Voice Box - Time To Next Frame` 0.1 s).
- **An animation's frames are loaded when the widget is built** and held, as the classic `HeadFrames` were: loaded on demand, each
  new frame drew nothing until it had loaded, and the opening iris was not seen at all. `fps` reads the frame's `Time` (game time,
  stopped while paused), the clock the classic animations read.

**Checked in game** (`local/hud-s3/` in this worktree, not in git), main's build against this one at 1280x720:
- The §3 shots (`--map the_maw --ship Ship_{Navy_Frigate,Pirate_Galleon,Procyon_Frigate} --only-mod --shot-frame 300`): the
  closed head and the toggle are on the same pixels in all three sets (outside the head only the black hole's beams differ, as
  between any two runs). `tools/visdiff.py` does not run on Windows (it starts every shot under `systemd-run`); these are the
  same fixed-step shots taken by hand.
- `--script talk` on both builds, with a temporary dev patch built into both (not committed): the talk smoke's speaker goes before
  crew lines, because the helmsman's acknowledgement at the start is a crew line that ends with its audio, in real time, so the
  head opened at different frames between runs. Frames 2 to 26 (the iris opening, then open and talking), 40, 150 and 301: the
  same pixels in the Navy and Pirate sets, the face, iris, light and voice box included. In the Procyon set the same but for one
  voice-box frame in four: its `VoiceBox_Frame0` is 56x16 where every other frame is 56x10, and both draw it squeezed into the
  56x10 box, the classic code over the box rounded to whole pixels (8 px at 720 px high), the layout over the 10 reference px
  as resolved, so the squeezed frame's rows land differently. Whether the original draws that frame at its own 16 px height is
  for the owner's play (A3).
- The sequel HUD draws as on main in all three sets (all but the mouse pointer it draws where the system pointer was).
- `--check-mod`: 0 errors, 0 warnings for every mod in `mods/`, the sequel HUD and `retail.json` packed as a mod; a broken copy
  reports its mistakes at their places (an unknown condition, `fps` and `by` together, a sprite without `{frame}`, a frame the
  import lacks).
- **Not seen:** the toggle's hover and pressed art and its click (nothing scripted moves the mouse; the click is the shared
  `FleetButton::Ships` and an asset test checks the button carries it), a campaign speaker's face (`--mission`), and the head while
  paused (the voice box should stop, as before).

### Slice 4 as built: the compass corner

The compass corner is the third retail part in `retail.json`: `compass` (`compass.face`, `compass.sweep`, `compass.radar`,
`compass.overlay`, `compass.toggle_arm` and its `.art`, `compass.toggle`) and the speed dial `compass.dial` (its art
`compass.dial.art`), a part of its own beside it, as the classic HUD placed the dial from the screen's corner, not in the compass.
Gone from `classic/panels.rs`: the compass block of `build`, `update_dial`, `update_sweep`, `radar_face`, `Dial`, `Sweep`,
`Frames`, `RadarFace`, `Ctx::toggle` and `Ctx::frame`; from the shared `panels.rs`: the view-inserted `Radar`, the `Contact`
marker and `update_contacts` (the layout places its own icons from the shared `Contacts`). `"classic": true` draws no compass. What
the radar shows, the engine orders and the map and weapon-panel toggles stay shared (`Contacts`, `engine_input` and
`speed_order_at`, `RadarButton`, `ToggleButton`). The `--script sight` smoke now asserts the shared contacts (the classic `Contact`
widgets it read are gone). The two dial tests moved to `panels.rs` with the code they test.

Where it differs from the drafts:
- **The radar face's hover (slice 0).** No click box on top: the compass is a transparent painted panel (its whole box takes the
  clicks, A4), the face is a `button` (`action: map`, with its hover and pressed art) drawn first in it, and the overlay over it is
  an `image`, which lets the pointer through. The face's whole untrimmed box opens the map, as the classic click box did.
- **`radar` (§4.4)** as drafted, but the full range's share of the box is `range`, not `radius` (a style key: the corner radius),
  default 0.5; `icons` takes `{"sprite": ...}` per kind (`enemy`, `friend`), where a chart's takes `image`. `--check-mod`: only in
  `screens.battle`, a `size` needed, `range` above 0, the two kinds, and both sprites looked up in the import. Each icon is placed
  from the radar's parent and less the radar's own rounded place, so it lands on the classic contact's pixel.
- **The dial by `engine.level`, not a text `engine.index`.** The dial is an animation (`frames: 4`) picked `by` a new value
  `engine.level` (0, 1/3, 2/3, 1): its frames are loaded with the widget, as slice 3's frames are, where a sprite name with a text
  binding would load each picture on its first show. Its click is a new action, `engine_dial` (`EngineDial` with the cursor's
  place in the box; the shared `engine_input` picks the order). The dial is a panel with the action and the picture in it.
- **Animations, two changes from slice 3** found on the sweep (whose Navy frames are trimmed differently from one another):
  - each frame fills the widget's box **as drawn** (whole px), as the classic HUD swapped frames, not the box as resolved;
  - `fps` counts **in frame lengths** (`t / (1 / fps)`), as the classic sweep did; `t * fps`, which slice 3 copied from the
    classic voice box, steps a frame early now and then. The voice box now steps one 1/30 s frame later on such frames than on
    main (seen at frame 301 of the §3 shots and frame 65 of the staged run, Procyon).
- PROVISIONAL, copied (A3): the dial's place (76 px from the left, its top 44 px above the compass), its click centres (the Navy
  art's, in every set, `panels::speed_order_at`), the radar's 0.47 and the sweep's 0.1 s a frame (on game time, A8).

**Checked in game** (`local/hud-s4/` in this worktree, not in git), main's build against this one at 1280x720, fixed-step shots
compared pixel by pixel (`tools/visdiff.py` does not run on Windows):
- The §3 shots, frames 290 to 303 (the sweep through more than a turn): the compass corner on the same pixels in all three sets
  at every frame. The rest of the frame is the same too, but for the voice box step above and a few scene pixels.
- With a temporary dev patch built into both binaries (not committed: the other ships stand around the player at frame 30, with
  two allied cutters, and the player's order is Stop, Slow, Full, Emergency at frames 40, 60, 80, 100): enemy and friendly icons on
  the radar and the dial in each of its four places (frames 41, 61, 81, 101), the same pixels in all three sets. (Full lasts only
  a few frames there: the ships the patch puts alongside start a docking approach, which orders Emergency.)
- The sequel HUD draws as on main in all three sets (but a flag on a ship, which waves differently between runs).
- `--check-mod`: 0 errors, 0 warnings for every mod in `mods/`, the sequel HUD and `retail.json` packed as a mod.
- **Not seen:** the face's hover and pressed art, the toggle's, and every click on the corner (map, weapon toggle, dial); nothing
  scripted moves the mouse. The dial's click is the shared `engine_input` (its unit test moved with it) and an asset test checks
  that the dial, face and toggle carry their markers and take the pointer while the rest lets it through. Also not seen: the
  radar switched off by a mission (the shared `Contacts` is empty then, and no icon shows).

### Slice 5 as built: the main bar

The main bar is the fourth retail part in `retail.json`: `bar` (the composed picture `bar.backdrop`; the buttons `bar.pause`,
`bar.commands`, `bar.panic`, `bar.ship` with `bar.ship.portrait`, `bar.ship.docking` and `bar.ship.boarding`, `bar.chat`,
`bar.movement`; the troughs `bar.hull`, `bar.crew`, `bar.sail`, each with its `.fill`). Gone from `classic/panels.rs`: the bar's
drawing in `build`, `spawn_part`, `BarButton`, `Fill`, `update_gauges`, `bar_button_art` and their two tests; from the shared
`panels.rs`: `update_docking_status` and the `DockingStatus` marker, so shared code no longer writes art into a view node (the
layout draws the status icon by the existing conditions `docking` and `boarding`, which read the same state the shared system
did). `BarLayouts` stays in the classic view for the commands window, the speed plate and the chat panel, which stand on the
bar's box (slice 6, stage 2's chat). `clip` stays for the ship bar's health. Pause, panic, chat, the commands window, the movement
type, the portrait's click and what the gauges measure stay shared (`PauseButton`, `PanicButton`, `FleetButton`, `MovementButton`,
`ShipIconButton`, `gauge_value`).

Where it differs from the drafts:
- **`@bar.` terms (§4.7).** `@bar.NAME` is a part's top-left `(x, 0)` and `@bar.NAME.size` its `(width, height)`, with `.x`, `.y`,
  `.w`, `.h`; `@bar.size`, `@bar.w`, `@bar.h` are the whole bar's. They read the art set's `hud/bar/<set>.json`
  (`sprites::bar_box_in`), and `--check-mod` looks each part up there in every set. The backdrop is an `image` with
  `src: "hud/bar/{skin}.png"` and `size: "@bar.size"`, in a transparent painted panel that takes the clicks.
- **`crop: true` and `snap: "edges"`** (new keys). A part button draws its hover and pressed art cut to its part's box
  (`crop`, as the classic `show_region`; the draft's `crop` region is not needed), and its box has both edges on whole pixels
  (`snap: "edges"`, as the classic part boxes, `Ctx::abs`): rounding a part's place and size on their own makes it a pixel wider
  or narrower than the classic box at 720 px in seven parts across the sets (the Navy formations, chat and movement buttons, and
  four Procyon parts), so its art was stretched differently.
- **Centring in reference units.** A box centred by its anchor centres its whole-pixel length and rounds the half pixel down, as the
  classic bar's `floor((W - w) / 2)`; rounding the offset `-w / 2` put the Navy bar a pixel right at 1600x900. Layout units keep the
  old rule, so no mod's layout moves. The weapon panel (centred vertically) lands where it did.
- **State priority** is the existing sprite order: `on_sprite` while `active` holds, whatever the pointer (pause by `paused`,
  movement by `advanced_movement`), else nothing at rest (`idle: false`), else the hover and pressed art.
- **Nesting as the classic tree.** The portrait and the status icon are the ship button's children and each fill is its trough's
  child, so each lands at the part's rounded place plus its own (slice 0, "nesting rounds").
- **Status icon** as two animations (`frames: 6`, `fps: 7.6923077`, i.e. `HUDRadar Ship Status Icon - Time To Next Frame` 0.13 s,
  game time), docking by `docking` and boarding by `boarding & !docking`. The classic system counted `t * fps`; the layout counts
  in frame lengths (slice 4), which can step a frame later on rare frames. The classic fallback to the docking art in a set without
  boarding art is dropped (every set has both).
- PROVISIONAL, copied (A3): the bar as tall as its shortest part (the import's composing rule), the combat gauge's value, the
  boarding icon sharing the docking icon's slot and cadence, and the hourglass art swap while paused.

**Checked in game** (`local/hud-s5/` in this worktree, not in git), main's build against this one, fixed-step shots compared pixel
by pixel (`tools/visdiff.py` does not run on Windows):
- The §3 shots, frames 298 to 301: the bar on the same pixels in all three sets (outside it, only a ship's flag differs).
- With a temporary dev patch built into both binaries (not committed: hull 37 % and crew 55 % at frame 40, advanced movement at
  frame 60, the game paused at frame 80): the low gauges, the advanced-movement art and the paused art, the same pixels in all
  three sets; `--script damage` at frames 60, 120, 200 likewise.
- The same at 1600x900 and 1366x768 (the patch also sets the shot window's size): the whole HUD on the same pixels in all three sets.
- `--mission 1 --script dock-menu`: the docking icon animating over the portrait, the same pixels at frames 150 to 900. The mission's
  speech follows its audio, so one run of each build in three was in a different state (a later docking); those runs were compared
  again, not counted.
- The sequel HUD draws as on main in all three sets; `--check-mod`: 0 errors, 0 warnings for every mod in `mods/`, the sequel HUD
  and `retail.json` packed as a mod.
- **Not seen:** the boarding icon (`--script board`, with the patch bringing an enemy alongside, never boarded in these runs; it is
  the docking icon's animation with the existing `boarding` condition); every button's hover and pressed art and every click on
  the bar (nothing scripted moves the mouse; an asset test checks that each button carries its marker and takes the pointer while
  the rest lets it through).

### Slice 6 as built: the ship bar and the commands window

The ship bar and the commands window are the fifth and sixth retail parts in `retail.json`: `ships` (`ships.top`, the frame rows
`ships.rows` with `.centre` and `.bottom`, the slots `ships.slot` with `.back`, `.icon`, `.health`, `.docking`, `.boarding`) and
`commands` (`commands.centre`, `.left`, `.right`, the formation buttons `commands.<key>` by formation key, `commands.attack`,
`commands.hold_fire`). Gone from `classic/panels.rs`: `fleet_art`, `commands_window`, `FleetIcon`, `FleetHealth`, `FleetStatus`,
`CommandArt`, `clip` (the health strip's), `ShipBarAnchor`, `ship_bar_anchor` (the talking head's slice 3 workaround) and
`ship_bar_bottom`; from the shared `panels.rs` the `FleetWindow` marker only they used. `"classic": true` now draws only the
`game-speed` mod's speed plate (slice 7 moves it); `BarLayouts` stays for it and the chat panel.
What the bar lists, selecting a ship, the formations and the help buttons stay shared (`panels::FleetHud`, `fleet_input`,
`FleetButton`); the `--script` fleet smoke clicks the layout's buttons through the same markers.

Where it differs from §4.9 and §5:
- **`fleet.rows` and products, not a `fleet.rows` list alone.** The frame's centre pieces are a repeat over a new list
  `fleet_rows` (one item per row; `item.last` shows the bottom piece in the last row's place, so the bottom stands where the classic
  code put it), placed by a new `place: "stack"` (`grid` the step). The bar's own height needs the row count in a length:
  expressions take products, `N * term`, and a number binding `{fleet.rows}` filled when the widget is built.
- **The slots: `place: "pairs"`.** Two columns spread evenly over `grid[0]` (the frame less its 8 px post), rows `grid[1]` apart,
  a lone last ship centred: the classic rule, as a placement of the repeat's cells (each cell is a slot's untrimmed box).
- **`keep_above` became `floor`** (§4.9): a length, not a widget id, on a vertically centred widget of the screen: the classic
  `ShipBarAnchor` written as hud.hdt numbers (the housing's height less the toggle's arm and button places, plus
  `SHIPBAR_OFFSET_Y_FROM_TOGGLESHIPBAR_BUTTON`). A widget id would need the toggle's place after layout, a frame late.
- **The tree is rebuilt when the fleet's size changes** (the build key holds it), as the classic bar was; the rows and the lone
  slot are read when the tree is built.
- **Formations: an action and a condition `formation.<key>`** in place of a repeat over `formations`: the classic buttons are
  butted by their own sprites' widths, which a repeat cannot sum. Each button's `at` sums the widths before it, so a button the
  art set lacks is hidden and the next one closes up, as the classic loop skipped it.
- **`@bar.w` and `@bar.h`** (slice 5): the commands window is as wide as the main bar and stands on its top.
- Differences from main seen in the code, kept on purpose: the classic attack button never showed its hover and pressed art (its
  match arm was missing); the layout's button shows the retail `CursorOver` / `CursorDown` art. The formation button whose active
  art is missing still shows its idle art (the classic loop left the whole button out).
- PROVISIONAL, copied (A3): the bar centred but never below the toggle, the 8 px post, one row a `StretchedCenter` high, the icons
  in a Navy cutter's box, the status icons' 1/0.13 s frames (game time, A8), the commands window's width, height (the left piece's;
  the classic code took the taller of the left and right pieces, which are as high in every set, §2.2) and its help buttons'
  place.

Found when checked in game (main's build against this one, fixed-step shots compared pixel by pixel, 1280x720 and the fleet
smoke's 1024x600):
- **The screen's height for `floor`** was the window's px per unit, not the screen's height in units (1080), so the bar always
  stood on its floor. Now centred, on the classic rows in every set.
- **Sprites keep their shape unless told to stretch.** Bevy draws a picture at its own shape inside its box (`Auto`), and the
  classic HUD drew its sprites so, except the pieces it stretched (`NodeImageMode::Stretch`): the commands window's centre was
  drawn 9 px wide in the middle of its box. `fit: "stretch"` on a retail sprite (an `image`, or a `button` with a `sprite`) now
  stretches it over its box to the pixel; the window's three pieces say so. Stretching every sprite would move the pixels of all
  the others (their rounded boxes are a fraction of a pixel off their art's shape) and the star map's world lines (a square
  corner picture in a 16:9 quarter) out of the shape the classic map drew them in.
- **A button's art fills its box as drawn**, as the classic HUD redrew a button's art (`Sprite::show`) on its rounded box: the
  four 50 px formation buttons, 37.5 px at 720, were a pixel off.
- **The commands window draws before the main bar** (the part order in `retail.json`), so the bar's rim covers the window's
  bottom edge where their rounded boxes overlap (1024x600), as the classic HUD drew them.
- Kept on purpose: a slot's icon, health strip and status icon stand at their hud.hdt offsets from the slot's untrimmed box. The
  classic slot node was the slot art's trimmed box (`put_box`), so they stood one reference px right and down of the data's
  place, the health strip off the slot art it is cut to fit. Here they are 1 px up and left of main's at 720.
- At 1024x600 the attack button is drawn a pixel wider than main's, where the classic code never redrew its art (above).

The commands window, the frame and the slot backgrounds are on main's pixels in all three sets. Not seen: every hover, pressed
and active art, and the clicks (nothing scripted moves the mouse); the docking and boarding icons in a slot.

### Slice 7 as built: the speed plate in the game-speed mod

The plate is `mods/game-speed/data/hud/layout.json`, an `extends: "layout"` file with one edit: it `add`s the panel `speed`
(`speed.backdrop`, `speed.slower`, `speed.faster`, `speed.label`) to the retail layout's main bar `bar`, so the plate stands on the
bar's box (`@bar.w + 6` from its left, anchored `bottom-left` 6 px above its bottom) and moves with it. `show: "speed_control"` and the existing
actions `speed.slower` / `speed.faster` and text `speed.label` (stage 2) keep it as before: drawn only while the mod's
`data/hud/speed.json` is loaded. Gone from `classic/panels.rs`: `speed_plate` and, with nothing left to draw on the battle screen,
`build` and `ClassicRoot`. `"classic": true` stays in the retail file and `LayoutHud::classic` in the code until slice 9; it no
longer draws anything on the battle screen.

Where it differs from §1.7 and §4.9:
- **`slice` on an `image`** (§4.9, the group form only): `"slice": "tooltip"` draws `sprites::slice` (the group's strip in the
  widget's art set, as the classic `sprites::slice(.., c.hud.skin, "nocursor")`) over the widget's box. The nine-sprite form of
  the draft is not built: nothing needs it yet. The strip takes the clicks through a transparent `fill`, as the classic strip
  was `Solid`.
- **The label's font**: the layout names fonts by file, so the plate uses `fonts/SansBold.otf` at 13.3 reference px, the stand-in
  `sprites::Fonts` gives `UniversBold14` (14 x 0.95). The classic label was left out when the import had no `hud/fonts/
  UniversBold14.json`; the layout's always draws (the face is `content/`'s). Letters the retail font lacks were drawn as capitals
  by the classic label (`Font::shown`); the layout draws them as given. Main's plate reads "Paused" too (seen in game).
  The dark brown is `#401f08` (the classic 0.25, 0.12, 0.03 rounded to bytes).
- **The buttons** are vertically centred by their anchor (`left`, `right`) instead of placed at `(h - 30) / 2`: the same place up
  to the half pixel the centring rounds down.
- A mod above `game-speed` that replaces the whole layout (no `extends`) has no `bar`: the edit is left out and logged, and the
  plate is not drawn, as the classic plate was not drawn under such a layout.
- PROVISIONAL, copied (A3): 110 px wide, as tall as `ToolTipBackdrop_Center`, 6 px right of the bar and 6 px up, the 30 px
  front-end Navy arrows, the strip from button centre to button centre, the label's font and colour.

Found when checked in game (main's build against this one, at 1x and paused, in all three sets): the plate stood a pixel lower
than main's, measured from the bar's top; it is now anchored to the bar's bottom, as the classic plate stood 6 px above the
screen's. The arrows say `fit: "stretch"` (slice 6), as the classic plate stretched them. The plate is now on main's pixels but
for the label's antialiasing (1/255). Not seen: the arrows' hover and pressed art, the clicks and the speeds past 1x.

### Slice 8 as built: cursors, the options menu, banners, chevrons and the star map

The last classic battle art that already had layout keys is now retail data in `retail.json`: `pointer.cursors` (13 keys, each a
`Cursor_*` sprite), `pointer.menu` (`menu.{enemy,friendly,own}.{top_left,top_right,bottom_right,bottom_left}` and the slot
`menu.icon`), `world.labels` (`label`, `label.name`), `world.target` (the `corners`) and `screens.map` (`map.background`,
`map.lines.*`, `map.backdrop`, `map.chart`, `map.alien`, `map.objectives` with `.title` and `.text`). Gone: `classic/options_menu.rs`,
`classic/starmap.rs`, and the banner and chevron half of `classic/world_hud.rs` (the objective indicator, the lob marker, the end
line and the loading cover stay there). `DrawnCursors` is gone: the classic cursor was its only user.

New format pieces (documented in `docs/hud-layout.md`):
- **Cursors as sprites**: a cursor is `{image, size, hot}` or `{sprite, units, size, hot}`; `hot` may be retail terms. A layout's
  `pointer.cursors` is filled from the retail file key by key, not as one part.
- **`place: "offsets"` on `pointer.menu`** and the slot text `item.sprite`: the slots stand on `OPTIONS_MENU_SLOT_OFFSET_<i>_OF_<n>`
  and each slot's box is its icon's untrimmed box, which is also its click box (the shared hit test reads `MenuGeometry`).
- **`padding` as four lengths, `min`, and `slice` as the backdrop of a panel, row or column** (the banner ribbon), `{item.colour}`
  as its tint.
- **`world.target` `units` and `corners`**: `[k, lo, hi]` and `[a, m, b]` say the classic chevron rule as numbers.
- **Labels fade** over a second of real time (`banner_alpha`, through the map's `fade_tree`), as the classic banners did.
- **`@screen.size`, `.w`, `.h`**: the window in reference px (no art reads it, so `--check-mod` looks nothing up for it).
- **`flip`** (`x`, `y`, `xy`) on an image's sprite, **`clock: real`** for `fps`, **`scroll`** (`count`, `speed`) on an image.
- **Map icons as retail sprites** with `frames`, `fps` and `clock`, trim-aware in their untrimmed box, turned about its centre;
  **`clip: false`** on a chart draws an icon near the edge whole, as the classic square did (it did not cut its icons).

Where it differs from §1.12, §1.13 and the classic code:
- **The cursor's hot point** is `-@Offset_<sprite>`: the classic cursor's top-left stood `Offset_<sprite>` from the mouse, so the mouse
  is minus that offset in the sprite's box.
- **The banner's name** is centred in the ribbon with 5 reference px of bottom padding, standing in for the classic `+3` under a
  22 px strip; the same place to within a pixel, not checked against the import. Letters the retail `Immi14` lacks were drawn as
  capitals by the classic banner (`Font::shown`); the layout draws the name as given (as slice 7's label).
- **The menu icons' hover and pressed (O / D) art** in the data is not drawn, as the classic menu did not draw it.
- **The star map is two charts on one square**: the backdrop chart fades in with the open animation, the icon chart shows at once,
  as the classic map faded its backdrop but rebuilt its icons each frame at full alpha. The alien text is drawn over the icons and
  under the objectives box, the classic order.
- **The alien text's speed** is in reference px a second (10..100); the classic map's was window px a second. They are the same at
  960 px high; at 720 px the layout's strips move at 3/4 of the classic speed. The places use the classic hash (`scroll_rnd`), so
  the strips start where the classic ones did. Not confirmed against the original either way (A3).
- **The playable square** is centred by the layout's whole-pixel centring (`(W - side) / 2` rounded down), the classic square stood at
  the fractional px; under a pixel. The quarters of the world lines are `"0.5 * @screen.size"` boxes, as the classic `fit` to a
  quarter of the window.
- **The objectives box** shows with `map.has_objectives` (some text); the classic box also showed an empty one. Its edge is rounded
  to whole px (the classic 3 px edge was scaled, not rounded). Colours are the classic floats rounded to bytes: background
  `#001a4d` at `f2` (0.95 is 242.25), box `#1a5999`, edge `#d9b340`, gold `#f2d94d`.
- **The map's texts** use `fonts/Sans.otf` at 11.4 reference px, the `Univers12` stand-in; letters `Univers12` lacks were capitals
  in the classic map.
- PROVISIONAL, copied (A3): the menu corners at (-66, -68), (0, -68), (0, 0), (-66, 0) and the 35 % alpha of a greyed slot; the
  banner's 1.05 font scale and its 150-unit range; the chevrons' 0.3, 16, 40, 0.8, 20 and 0.2; the map's blue, the square's 0.92 of
  the window's height, the mirrored quarters, the ten alien strips and their 10..100 speeds, the icons' turn sign and the
  objectives box. The map's clocks follow A8: its icons run on real time.

Checked in game (main's build against this one, fixed-step shots compared pixel by pixel at 1280x720, in all three sets):
- **The star map**, open (`--starmap`, frames 5 to 300): the world lines, the backdrop, the icons, the place names and the fade are
  on main's pixels, but for the background's blue (one level: `f2` against 0.95), the alien text's places and speed (above) and the
  player icon's animation phase. The world lines keep their corner picture's shape in a 16:9 quarter, centred, as the classic map
  drew them (Bevy draws a picture at its own shape in its box): a sprite stretches only with `fit: "stretch"` (slice 6).
- **The options menu** (`--script menu-enemy`, `menu-friendly`, `menu-selected`): the right half and the icons on main's pixels; the
  left quarters stand a pixel off main's at 720 px. Their -66 reference px is -49.5 px there: the layout rounds it away from zero
  as it rounds every place, the classic menu left it fractional and Bevy rounded it up.
- **The chevrons** (`--script target`) and **the banners** (`--script damage`) are on main's pixels; so is the docking icon in
  mission 1 (`--script dock-menu`).
- **The sequel HUD** draws as on main (its map and menu included), but for its mouse pointer, which follows the real mouse.

Not seen: the cursors (nothing scripted moves the mouse, and the shots draw no cursor), a second window height for the map and
the menu, the objectives box in a mission, and every click.

### Slice 9 as built: the Chat History panel and the name plate

`retail.json` gains `screens.chat` (`chat`, the nine frame pieces `chat.<top|centre|bottom>_<left|centre|right>`, the lines
`chat.lines` with the thumb `chat.thumb`) and `screens.plate` (`plate`, `plate.left`, `plate.centre` with the name `plate.name`,
`plate.right`). Gone from `classic/panels.rs`: `chat_panel`, `name_plate`, `PlateText`, `BarLayouts` and `BarLayout` (only the chat
panel read the composed bar there; the layout reads it through `@bar.` terms) with their tests; from the shared `panels.rs` the
`SelectedName` marker only the classic plate used. What the log holds, opening it, the wheel, following the newest line and the
thumb's place stay shared (`panels::ChatLog`, `chat_capture_wheel`, `chat_scroll`, `chat_follow`); who is selected stays
`panels::FleetHud`. `LayoutHud` and `classic_draws` are left for slice 10.

New format pieces (documented in `docs/hud-layout.md`):
- **`{faction}`**, the player's art set as retail names write it (`Navy`): the plate's pieces are
  `ShipName_HUDComponent_Backdrop_<side>_<faction>` in each set. A name whose only binding is `{faction}` is fixed for a tree: an
  image is sized by it, `@` terms read it, and `--check-mod` looks it up in each set with the set's name filled in.
- **A `sprite` on a panel, row or column** is its backdrop, stretched over the whole box under its children: the plate's centre
  piece, as wide as the name and at least its own width (`min`). Across it is placed in shares of the box; down, with a `size` or
  `min` height, in whole px as an image's trimmed art is, so it lines up with the pieces beside it.
- **The chat `thumb`'s `at`** moves it from the box's top-right corner: the classic thumb stands past the lines' right edge.

Where it differs from the classic code, found when checked in game (main's build against this one, `--script hud-parts` with a
fleet ship selected and the log open, frames 60 and 120, in all three sets):
- **The chat panel** is on main's pixels but for the thumb's colour, one level off (`#0d1f4d` for the classic 0.05, 0.12, 0.3).
  To get there the lines' box has its edges on whole pixels (`snap`) and ends 14 px inside the panel, so the lines stop 24 px and
  the thumb 8 px inside it, as the classic list and thumb did, and the thumb stands `[5.5, 0]` past the box.
- **The plate's art** is on main's pixels. Its row is as wide as the window with the pieces centred in it, as the classic row was:
  a row centred by its own width can stand on a half pixel, which blurred the seams between the pieces.
- **The name stands one px higher** than main's at 720 px: `ShipName_HUDComponent_Text_Offset_From_Backdrop_TopLeft` is read from
  the plate's untrimmed top, where the classic text stood below the centre piece's trimmed top (1 reference px lower), as slice 6
  kept the slots' contents at the data's offsets. Letters the retail fonts lack are drawn as given (lower case), as in slices 7
  and 8.
- **The sequel HUD** draws its own chat panel and plate as on main.
- PROVISIONAL, copied (A3): the panel's 391x151 and place, the lines' margins and 4 px gap, the thumb, the plate's place 4 px from
  the top, its art set (the player's faction, not the selected ship's), the fonts (`Univers10`, `UniversBold14` stand-ins) and the
  name's colour.

Not seen: the wheel and the thumb moving, another window height, and the plate hiding when the command ship is selected again.

### Slice 10 as built: the classic HUD paths removed

`panels::LayoutHud`, `panels::classic_draws`, `Layout::parts` and the `classic` key (in `retail.json`, the format and `fill_parts`)
are gone: the layout's systems run whatever the file has, each part doing nothing when the file leaves it out (an emptied battle
screen still builds the `HudRoot` the chat panel and the plate hang under). One flag stays (A11): `panels::LayoutRing`, inserted
when the layout has `world.ring`; the classic objective indicator's meshes (`classic/world_hud.rs`, world rendering, A2) run only
without it. The snapshot reads every ship only for a layout with `world.labels` or `world.target`, as before, now from the layout
itself. No marker was left that only the classic view tagged: every HUD marker in `panels.rs` is tagged by `layout/`.

A mod's file that still has `"classic"` gets "unknown key" from `--check-mod`; nothing reads it.

Checked in game (main's build against this one, `--map red_rover` at frame 300, `--script hud-parts` at 60 and 120, `--script
damage` at 120, fixed step): the HUD is on main's pixels everywhere. The scene is not quite: the wake behind the player's ship
differs by a few pixels, because one fewer resource shifts the ids of the entities spawned after it and some cosmetic draws are
seeded from the entity. With a stand-in resource where `LayoutHud` was, the battle shot is main's to the pixel. `ring::update` runs
only with `LayoutRing`, so a layout without a ring does not touch the mesh assets every frame.

Not seen: a layout with `world.ring` (the sequel HUD) hiding the classic indicator; it is the same condition as before.

### Stage 3 done: the ids frozen

With slice 10 every retail part is in `retail.json` and stage 3 ends. As A5 says, the retail layout's ids are now frozen: the test
`the_retail_layout_ids_are_frozen` in `hud_layout.rs` lists all 116 of them. Removing or renaming one fails it (mods' `extends`
edits name them), and a new id must be added to the list, which freezes it too. Moving a widget keeps its id. docs/hud-layout.md
"Changing another layout" states the rule for modders.
