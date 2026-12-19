# HUD layouts, stage 4: the rest of the battle screen as a layout (design note)

Stage 3 (docs/hud-layout-stage3.md) moved the classic battle HUD into `content/data/hud/retail.json` and removed its Rust drawing.
Its answer A6 left six classic battle-screen parts for a later stage: the boarding bar, the mission texts, the player names
window, the battle notice, the end line and the loading cover. Stage 4 moves them into the layout in the same way: one slice at a
time, each checked against main's pixels in all three factions and played by the owner, the classic code removed in the slice that
replaces it. When it ends, `classic/` draws no part of the battle screen but world rendering (the objective indicator's meshes and
the lob marker, A2), the console and the front end.

Status: done (2026-12-05). The owner answered the open questions (§4); slices 1 to 5 are built (below), and slice 6 closed the
stage in the docs. The checks against main were made in the Navy art set only (the parts read the player's set as stage 3's do).

## Contents

1. Inventory
2. What the format lacks
3. Slice plan
4. Open questions

---

## 1. Inventory

### 1.1 Battle notice (`classic/battle_notice.rs`, 57 lines)

The network match's line ("Connection lost with Bob."), set by the shared `commands::net::BattleNotice`. Drawn for 6 s of real time
after the text changes, in the battle screen only, z 90, over a 55 % black box at front-end canvas (200, 92) 400x28, `UniversBold14`
gold (1, 0.85, 0.4), centred. PROVISIONAL: place, font, how long it stays. The 6 s timer is a `Local` in the view: state the view
keeps, which stage 4 moves into `BattleNotice` (shared).

### 1.2 End line (`classic/world_hud.rs` `end_line`)

The retail game-over line ("Game Lost!  Exiting..."), `scenario::EndLine` (a string id, resolved through the string table once),
white `Immi14` at `message_text_size` (window-relative), centred at 49 % of the window height, z 170. PROVISIONAL size and centre.

### 1.3 Loading cover (`classic/world_hud.rs` `loading_cover`, not retail)

Black over the whole window with "Loading..." (`Immi14`, `message_text_size`) while `loading::Loading` exists, z 1000. It stands
in for retail's loading screen. It shows before the player's ship exists, where the layout's battle screen cannot build today.

### 1.4 Mission overlay (`classic/panels.rs` `overlay`)

Not in A6's list, but it is the last part `classic/panels.rs` draws: the rules' full-screen picture `hud/overlay/<name>.png`
(end credits, tutorial pages), centred at native size, z 40. PROVISIONAL placement.

### 1.5 Mission texts (`classic/mission_ui.rs`, 198 lines)

Spawned by the view, filled in by shared code:
- **Cutscene speech banner**: a black strip over the top 14 % (PROVISIONAL), the `TalkingHead_FloatingPortal_Open` frame (104 px)
  and the speaker's portrait (64 px) at fixed px, and the line in the speech colour (20 px).
- **Gameplay subtitle**: 20 px, the speech event's colour (gold without one), 9.5 % above the bottom, 20 % side margins.
- **Hint**: 18 px light blue at 30 % from the top. **End text**: 34 px white at 35 %.
- **Cutscene bars**: black, 12 % at the top and the bottom, z 140. **Fade cover** (`OP Fade`, not retail): black at
  `Script::fade_alpha`, z 145: above the bars, below every text.
- **Opening briefing letterbox**: the top strip with Amelia's portrait and the line, a bottom strip with "Space: next line".
- **Skirmish map speech** (not retail): the same screen as a mission's, from the map's `BattleScript`: its gameplay subtitle (with the talking head), cutscenes and bars, and `OP Fade`, as every rule action runs on every map (#939 step 7).

Sizes are fixed px, not scaled with the window (PROVISIONAL, measured from the reference video). The state lives in
`rules::Script` (subtitle, hint, end text, NIS, fade) and `briefing` (the opening's line and portrait), but the shared systems
`rules::ui` (`rules/systems/presentation.rs`) and `briefing::update` write text, pictures and visibility straight into the view's
nodes (`Ui`, `BriefingUi`, `Subtitle`, `Portrait`): shared code that only works with the classic view's entities.

### 1.6 Player names window (`classic/player_names.rs`, 111 lines)

The skirmish player list, top right (docs/re/player-names.md), from `alliance::Roster`. Retail art throughout: the
`PLAYER_NAMES_WINDOW_{TOP_DETAIL,STRETCHED_CENTER,BOTTOM_DETAIL}` pieces, the window as tall as its rows (23 px each, less
`..._VERTICALCOMPRESSION_OFFSET_Y`), placed by `PLAYER_NAMES_WINDOW_OFFSET_FROM_TOPLEFT` from the right edge. Per row: the
player's small flag from the front-end art set (`FrontEnd_Flag_Small_Icon_NN`, stretched to 29x21), the name (`Univers10`, the
player's colour, "Computer" from the string table when unnamed) with a red strike-through when the player is out (the line height
is a hud.hdt value), and on other players' rows the alliance icon (`PLAYER_ALLIANCE_STATUS_[NOT_]ALLIED[_CHANGE]`, with hover and
pressed art when it can change). Clicks: the name (`RosterName`) and the icon (`AllianceIcon`), read by the shared `alliance::click`.
Three margins are plain numbers in hud.hdt ("PlayerNamesWindow: Pixels Between ..."), not offsets or sprites. PROVISIONAL: height
+-1 px, the strike-through red.

### 1.7 Boarding bar (`classic/boarding_bar.rs`, 118 lines)

One bar per live boarding fight, over the target ship's projected point (PROVISIONAL place: half its width left, 1.6 times its
height up), hidden in cinematics and beyond 250 units of the camera (PROVISIONAL, eyeballed). Retail art: `BOARDINGSTATUS_HEALTHBAR`,
two `..._PLAYERCOLORICON` discs at hud.hdt offsets tinted friendly blue and foe red (PROVISIONAL colours), the sword
(`..._ATTACKERICON`) on the boarder's disc and the shield (`..._DEFENDERICON`) on the target's, the friendly side on the left.
Between the discs two plain fills split a 90x16 inner box (fixed numbers) by `boarding::friendly_share`.

---

## 2. What the format lacks

### 2.1 A message layer that outlives the HUD

Every part above except the player names and the boarding bar shows while the battle HUD is hidden (cinematics, `N`, the console's
`hud`), and the loading cover shows before there is a player ship. Proposed: **`screens.messages`**, a list of widgets drawn over
the whole window on a root of its own, not hidden with the `HudRoot`, built without a player ship (bindings that need one read as
empty), in list order (so the fade cover can stand between the bars and the texts, as now). Its widgets show by their own `show`.
`screens.loading` could instead be a part of its own (Q2).

### 2.2 Bindings

Shared state first: `rules::ui` and `briefing::update` stop writing into nodes and keep a resource instead (say
`rules::MissionScreen`: subtitle, top line, speaker portrait, hint, end text, bars, fade alpha, speech colour; the briefing's line
and portrait). The classic view goes in the same slice, so nothing needs both.

- Text: `notice.text`, `end.line`, `mission.subtitle`, `mission.hint`, `mission.end`, `briefing.line`; per player `item.name`;
  `loading.text` if the word should be data (Q2).
- Conditions: `notice`, `ended`, `loading`, `mission.speaking`, `mission.cutscene` (bars and the banner), `mission.fade`,
  `mission.hint`, `mission.end`, `briefing`, `briefing.portrait`; per player `item.alive`, `item.local`, `item.allied`,
  `players.changeable`; per fight `item.friendly_left`.
- Values: `mission.fade` (0..1, the cover's alpha: needs an `opacity` key bound to a value, §2.4); per fight `item.share`.
- Colours: `{mission.speech_colour}`; per player `{item.colour}` (as labels' `{item.colour}`).
- Pictures: `mission.portrait`, `briefing.portrait`, `mission.overlay` (an overlay path, drawn at native size: `fit` none, §2.4).
- Lists: `players` (the roster's rows). Actions: `item` on a player's name (`RosterName`) and `alliance` on a player's icon
  (`AllianceIcon`).

### 2.3 World list for boarding fights

**`world.boarding`**, like `world.labels`: widgets hung from each live fight's target ship, `item` the fight. The visible range
(250, PROVISIONAL) is a key of the part, not code. The split of the inner box is two `gauge`s (`item.share` and its complement,
`from` left and right), as the classic two fills.

### 2.4 Smaller keys

- `opacity` bound to a value (the fade cover). Today a style's alpha is fixed.
- A picture at its native size (the mission overlay): `fit: "none"`, or the overlay picture's size as a `size` term.
- Plain hud.hdt numbers in `@` terms (the player window's three margins and the strike-through height): `@value(Player Names
  Window, PlayerNamesWindow: Pixels Between Flag And Player Name)` or similar (Q4).
- Sprites from another art set for one widget: the flags are the front-end set's. `skin: "menu"` exists on buttons (the speed plate
  uses it); check it works on images in a repeat.

---

## 3. Slice plan

Each slice: the retail file gains the part, the classic code that drew it goes, tests for the new bindings and keys, the stage 3
check (main's build against the branch, fixed-step shots, all three factions), the gate, and the owner plays it. New ids follow
`part.thing` and join the frozen list (`the_retail_layout_ids_are_frozen`).

1. **`screens.messages`, the battle notice and the end line**: the root outside the `HudRoot`, building without a player ship,
   list order as z order (format and first content in one slice, so the layer is seen working when it lands);
   `notice.text`/`notice` (the 6 s timer moves into `BattleNotice`), `end.line`/`ended`. Removes
   `classic/battle_notice.rs` and `end_line`. Check: `--script defeat` for the end line. No script shows the notice yet: a small one that sets
   `BattleNotice` (or `net-dialog-battle`, if it reaches it) is part of the slice.
2. **Loading cover and mission overlay**: `loading` (the cover is a widget of `screens.messages`, its word in the file: A2),
   `mission.overlay`, the native-size picture. Removes `loading_cover` and
   `classic/panels.rs` `overlay`. Check: a battle's first frames; a mission with an overlay (end credits).
3. **Mission texts**: `rules::MissionScreen` (shared state in place of node writes), the mission and briefing bindings, `opacity`.
   Removes `classic/mission_ui.rs`, the `Ui`/`BriefingUi`/`Subtitle`/`Portrait` node markers and the node writes in `rules::ui`
   and `briefing::update`. The sizes scale with the window (A3), and the briefing's "Space: next line" goes (A5). The fade order test moves to the layout (cover above the bars, below the texts). Check: mission 1's
   opening (`--script briefing-skip`), speech (`--script talk`), a cutscene, the end text (the hint was retired by #834); a skirmish map with speech.
4. **Player names window**: `players`, the row bindings and the two actions, hud.hdt numbers in `@` terms (A4). Removes
   `classic/player_names.rs` and, with it, `classic/panels.rs`'s `Ctx` and `States` (the last users). Check: a four-player skirmish,
   a player out, an alliance change.
5. **Boarding bar**: `world.boarding`. Removes `classic/boarding_bar.rs`. Check: `--script board`, in range and out.
6. **Close**: `docs/hud-layout.md` without "classic view" for the battle screen, the module table in `docs/development.md`, the
   ids frozen (stage 3's test already covers new ids).

Order (A6): as numbered. Slices 1 and 2 are small and prove the message layer; slice 3 next, because it turns the backwards
wiring (shared code writing into view nodes) into shared state before anything else builds on it; 4 and 5 are retail art like
stage 3's and independent of the rest.

## 4. Open questions for the owner

- **Q1. The mission overlay** is not in A6's list. Move it in stage 4 (slice 2), or leave it?
- **Q2. The loading cover** is not retail and shows before the battle exists. A widget in `screens.messages` shown by `loading`,
  or a part of its own (`screens.loading`) so a mod can replace it alone? And should its word be data?
- **Q3. Sizes that do not scale.** The mission texts are fixed px at every window height (measured from the reference video at one
  size). Copy them as they are (fixed, PROVISIONAL, as A3 did for stage 3), or scale them with the window like the rest of the
  layout, which changes how they look at other sizes?
- **Q4. Plain hud.hdt numbers.** The player window reads three margins and a line height that are numbers in hud.hdt, not offsets.
  Add an `@` form for them (reads the data, checkable), or copy the numbers into the file marked PROVISIONAL?
- **Q5. Not-retail texts in the retail file**: the fade cover, the loading cover, the skirmish map speech and the briefing's
  "Space: next line". In `retail.json` marked not retail (as A7 did for the AUTO FIRE line), or in mods?
- **Q6. Order.** Slices 1 and 2 first (small, prove `screens.messages`), then 3, 4, 5, as above? Or the retail-art parts (4, 5)
  before the mission texts?

### Owner's answers (2026-12-05)

- **A1.** The mission overlay moves in stage 4 (slice 2).
- **A2.** The loading cover is not worth a part of its own: it is a widget of `screens.messages` shown by `loading`, its word
  written in the file like any text.
- **A3.** The mission texts scale with the window like the rest of the layout (their sizes measured at the reference video's
  height, then scaled), not fixed px.
- **A4.** Plain hud.hdt numbers are read from the data, not copied: an `@` form names a value by its hud.hdt group and key,
  checked by `--check-mod` in each art set like the other `@` terms.
- **A5.** The briefing's "Space: next line" goes. The other not-retail texts (the fade cover, the loading cover, the skirmish map
  speech) stay in `retail.json`, marked not retail as A7 did.
- **A6.** The order is the implementer's call: as numbered in §3.

### Slice 1 as built: the message layer, the battle notice and the end line

`screens.messages` is a list of the format (docs/hud-layout.md "Messages"): its root (`layout/messages.rs`, `MessagesRoot`) stands
at z 160, above the battle HUD (10), the chat panel (20) and the star map (30), below the options menu (170) and the cursor (180),
outside the `HudRoot`, so the shared HUD systems do not hide it. It is built once a battle (again when the window's height changes)
with no ship, and nothing in it takes a click. The snapshot fills the message bindings before it looks for the player's ship.
`retail.json` gains `notice` (with `notice.text`) and `end`. Gone: `classic/battle_notice.rs` and `end_line` in
`classic/world_hud.rs`.

`BattleNotice` keeps its own time now (`commands::net::notice_clock`, `NOTICE_SECS`): a line shows from the first frame after it is
set for 6 s of real time (PROVISIONAL, as the classic view's `Local` had it), a newer line starts the time again, and a line set
outside the battle screen is dropped. `--script hud-parts` also raises a notice, so the shots show it.

Checked in game (main's build, with the same `hud-parts` line, against this one; fixed step at 1280x720):
- **The notice** (`--script hud-parts --ship <class> --allies <class>`, frame 60, all three factions) is on main's pixels but for the
  box's shade, one level off (`#0000008c` for the classic 0.55 black): the box's edges and the text's are main's. The
  front-end canvas's (200, 92) 400x28 box is (0, 165.6) 720x50.4 layout units from the top centre at 16:9 and 4:3. In a window
  narrower than 4:3 the classic box shrank with the canvas's width; the layout's scales with the height only.
- **The end line** (`--script defeat`, frames 360 and 420) stands on main's rows; across, the text is up to half a pixel off
  (centred on a point, where the classic text was centred in the window's width), which moves its edge pixels' shading.
- PROVISIONAL, copied: the notice's place, font, gold and 6 s; the end line's size and height.

Not seen: a real lost connection in a network match, and another window height.

### Slice 2 as built: the loading cover and the mission overlay

Both are widgets of `screens.messages` in `retail.json`: `overlay` first (under the other messages), `loading` (with
`loading.text`, its word written in the file, A2) last, so it covers the rest. New in the format: the conditions `loading` and
`overlay`, the text `overlay.name`, `fit: "none"` (a picture at its own size in px, centred in its box), and image paths with
bindings outside a repeat follow the game (`"hud/overlay/{overlay.name}.png"`; nothing drawn while a binding in it is empty), where
before they were filled once. The pointer is hidden while a battle loads, as the classic cover (z 1000) hid it; the message layer is
below the pointer. Gone: `loading_cover` in `classic/world_hud.rs`, `overlay` in `classic/panels.rs` and `panels::message_text_size`.

Checked in game (main's build against this one, 1280x720):
- **The loading cover** (a `red_rover` battle while it loads, with the shot's frame count let run during the load for the check
  only): pixel-identical to main.
- **The mission overlay** (`--map basic_tutorial`, frame 750: the first tutorial page, `tutshort1`, over the opening): the whole
  frame is pixel-identical to main.
- PROVISIONAL, copied: the overlay's place and size; the cover's word, size and place.

Not seen: the end credits (mission 13), and another window height (the overlay keeps its pixel size there, as the classic view's).

### Slice 3 as built: the mission texts

Shared state in place of node writes: `rules::MissionScreen` (`rules/systems/presentation.rs`), kept every frame by `rules::screen`
from the mission's script (or a skirmish map's) and mission one's opening, whose line `briefing::update` now keeps in
`Opening::line`. `rules::screen` also hands gameplay speech's face to the talking head (`panels::Talk`), as `rules::ui` did. Gone:
`classic/mission_ui.rs`, the `Ui` markers and `rules::ui`, and `BriefingUi`, `Subtitle`, `Portrait`. The briefing's "Space: next line"
is gone (A5); its black strip at the bottom stays.

`retail.json` draws them as `screens.messages` widgets, in the classic z order: the cutscene bars, the `OP Fade` cover, the cutscene
banner (frame, portrait, line), the opening's strips, the gameplay subtitle (a skirmish map script's too), the hint and the end
text, then slice 1's notice and end line. The sizes are the classic pixels in a 720-line window (layout units of 1/1080: 1.5 times
the pixels), and scale with the window (A3); the strips and margins are shares of the window as before (`0.14 * @screen.h`). New in
the format: the bindings in docs/hud-layout.md "Messages", the colour binding `{mission.speech_colour}` (a text's colour binding now
follows the game), `wrap` on a text, and `opacity` bound to a value. The message layer is built again when the player's art set
changes (its sprites are the set's). The fade order test is now `the_retail_fade_cover_is_above_the_bars_and_below_the_mission_texts`.

Found on the way: nothing sets `Script::hint` (the rules only clear it), so `mission.hint` never shows; the widget is kept, as the
classic one was. #834 then removed the hint from `rules::Script` and `rules::MissionScreen` (the original has no hint line): the
`mission.hint` flag is always off and its text always empty, kept for format 1.

Checked in game (main's build against this one, fixed step at 1280x720):
- **The opening** (`--mission 1`, frame 420): the strip, Amelia's frame and portrait on main's pixels; the line's gold up to 2 levels
  off (`#ffa61a` for (1, 0.65, 0.1)); the bottom strip without "Space: next line".
- **Gameplay speech** (`--mission 1 --script briefing-skip`, frame 180): on main's pixels.
- **A cutscene** (`--mission 2`, frames 250 and 550): the banner, the portrait, the white line and both bars pixel-identical to main.
- **The end text** (`--mission 3 --fire-rule "Go To Next level"`, frame 60): pixel-identical to main.
- PROVISIONAL, copied: every place, size and colour (measured from the reference video), the speech gold, the font.

Not seen: the fade cover (no retail mission fades: `OP Fade` is an engine extension; the cover's alpha is tested), a skirmish map
script's speech (none ships here), another window height, and the hint (never set).

### Slice 4 as built: the player list

`retail.json` draws the player list as the battle screen's `players` panel: the three frame pieces, then a repeat over the new list
`players` (`alliance::Roster`'s rows) with the flag (front-end art set), the name and the alliance icon. Gone: `classic/player_names.rs`
and, with its last user, `classic/panels.rs` (its asset test moved to `sprites.rs`). The format gained:
- `@value(GROUP, KEY)`: a plain hud.hdt number as a length (A4), so the three margins, the flag's size, the row gap and the
  cross-out thickness are read from the data; `--check-mod` looks each one up (a warning when missing from some art set).
- The player bindings: the list `players`, the conditions `players`, `players.changeable`, `item.alive`, `item.local`, `item.allied`,
  the texts `players.count`, `item.name`, `item.flag`, the colour `{item.colour}`; the actions `item` (the name: `RosterName`) and
  `alliance` (the icon: `AllianceIcon`), still read by the shared `alliance::click`.
- `strike` on a text: a line of a colour and a thickness through its middle, as wide as the text.

The six icon widgets are the three cases (plain while alliances are fixed, a button while they may change and the player is in, the
change art without a button once the player is out) for allied and not allied. The row height is the flag's height plus the gap
between flags (21 + 2: the classic code's 23), and the name's box ends an `ALLIED` icon's width before the edge (the classic 29).

### Slice 5 as built: the boarding bar

`retail.json`'s `world.boarding` draws the boarding status bar, drawn by `layout/boarding.rs` (a tree per live fight, on its target's
point, hidden in a cinematic and beyond `near`). Gone: `classic/boarding_bar.rs`. The format gained the part `world.boarding`
(`near`, `widgets`; a mod can replace it like the other parts), the scope of a fight, `item.share` and `item.attacking`. The
strength bar is one bar gauge with a track (the classic two fills), its box `RelativeStrengthBar_*` from hud.hdt (the classic code's
fixed 40, 13 to 130, 29 are those numbers). PROVISIONAL, kept from the classic code: the place (the classic 171 x 40 bar half its
width left and 1.6 times its height above the target's point; the sprite is 172 x 41), the 250 and the two colours.

Checked in game against main, fixed step at 1280x720: `--map red_rover --script board --dist 100`, frames 1280, 1300 and 1330, both
builds with a local patch that lets the crews meet at once (see below): both bars (the player boarding, and the enemy boarding
back) on main's pixels, the discs, the sword and shield on the right sides; main drew a 1 px dark seam between the blue and the red
that the gauge does not. Out of range (`--dist` left out): no bar, as on main.

Found on the way: in a plain `--script board` run (red_rover, mousetrap, ambush) the fight never goes live on main either: the grapple
is lost while the hulls close ("loses ... centres 11.4 apart, bit at 88.6"), and the fight breaks off before the crews meet.

