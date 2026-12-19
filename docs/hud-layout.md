# HUD layouts (not retail)

A mod can redraw the battle HUD and the star map without engine changes: it ships `data/hud/layout.json`, a tree of widgets that
the engine draws itself (panels with gradients, edges, rounded corners and shadows; text; pictures; bar and arc gauges; buttons)
and fills with live game state through named **bindings**. What the HUD *does* stays in the shared code (`panels.rs`, `starmap.rs`):
a layout only says what is drawn where, and which value or action a widget stands for. Clicks, pausing, orders and every gameplay
effect are the same as in the classic HUD, so a layout cannot give the player information or powers the classic HUD does not have.

The retail HUD is a layout as well: `content/` ships `data/hud/retail.json`, and `data/hud/layout.json`, the file the game
draws, extends it. It holds the whole retail screen HUD: the weapon panel, the talking head, the compass corner, the main bar, the
ship bar and the commands window, the player list, the cursors, the right-click menu, the banners, the chevrons, the boarding bar,
the star map, the Chat History panel, the name plate, and what shows over the whole window (the mission texts and the cutscene
bars, the mission overlay, the battle notice, the end line, the loading cover) (the `game-speed` mod adds its speed plate to the main bar with an edit,
`mods/game-speed/data/hud/layout.json`). Nothing else draws these parts. The classic objective indicator is world rendering, not
part of the file: its retail meshes show unless a layout has `world.ring`, which hides them.

A mod's `layout.json` that extends `"layout"` changes the retail layout (see "Changing another layout"). One without `extends`
replaces it part by part: each part the file has replaces the retail one, and each part it leaves out is drawn from the retail
file:

| key | replaces |
|---|---|
| `screens.battle` | the battle HUD: main bar, compass and speed dial, weapon panel, talking head, ship bar, commands window, player list (a file with a battle screen of its own gets none of them but what it draws) |
| `screens.map` | the star map's art |
| `screens.chat` | the Chat History panel |
| `screens.plate` | the selected ship's name plate |
| `screens.messages` | what shows over the whole window: the mission overlay, the mission texts and the cutscene bars, the network match's battle notice, the end line, the loading cover |
| `world.ring` | the compass disc and objective arrow under the ship |
| `world.labels` | the ship-name banners |
| `world.course` | the look of the course line and the waypoint marks |
| `world.target` | the chevrons on the target |
| `world.boarding` | the boarding status bar over a fight |
| `pointer.cursors` | the context cursors (each one the file names; the others keep the retail file's), and a plain pointer in battle |
| `pointer.menu` | the right-click options menu |

Nothing of the battle screen is drawn in Rust but world rendering (the objective indicator's meshes, the lob marker, the ropes) and
the console (see "Stages").

Status: **stage 4** done: the whole battle screen is the retail layout. Format version 1; every key
below is PROVISIONAL until the first mod has been played.

The file is checked when the game reads it and by `--check-mod`: keys nothing reads, unknown widget types, anchors, style names,
bindings (and bindings used where their `item` does not exist, such as `item.selected` in a repeat over guns), actions and colours
are reported with their place in the file (`screens.battle[2].children[0].show: no condition 'pasued' (did you mean 'paused'?)`).
With imported assets `--check-mod` also reports pictures and fonts that neither the overlay nor `content/` has. The game draws the
layout anyway: an unknown `show` hides its widget, an unknown value reads 0 and an unknown text is empty.

## Units and placement

- Lengths are **layout units**: 1 unit is 1/1080 of the window height, so a layout made at 1920x1080 is pixel-exact there and
  scales with the window height elsewhere (the classic HUD scales the same way). `"units": "ref"` on a widget makes its own and its
  children's lengths retail reference px instead (see "Retail art").
- `anchor` places a widget in its parent: `top-left`, `top`, `top-right`, `left`, `centre`, `right`, `bottom-left`, `bottom`,
  `bottom-right` (default `top-left`). `at: [x, y]` offsets it from that anchor point, x right and y down. `size: [w, h]`.
  The widget's own matching point sits on the anchor point (a `bottom` widget is centred and stands on the bottom edge).
- Children are laid out in their parent's box with the same keys. A `row` or `column` parent places its children one after the
  other instead (`gap` between them, `align`: `start`, `centre`, `end`), which is how a mod adds a button without moving the others.

## Colours and styles

Colours are `#RRGGBB` or `#RRGGBBAA`. A **paint** is a colour, or a gradient:
`{"linear": <degrees, 0 = top to bottom>, "stops": ["#1a2636d7", "#080d15dc"]}`, `{"radial": [cx, cy], "stops": [...]}` (centre in
0..1 of the box) or `{"conic": <start degrees>, "stops": [...]}`. Stops are spread evenly, or given as `["#colour", 0.4]` pairs (position 0..1).

A **style** is a set of drawing keys, written inline on a widget or named once under `styles` and referred to by name
(`"style": "glass"`, or a list of names merged left to right, then the widget's own keys on top):

| key | value |
|---|---|
| `fill` | paint of the box |
| `edge` | `[paint, width]`: the border, drawn inside the box |
| `radius` | corner radius, or `[tl, tr, br, bl]`; `"round"` for a circle or pill |
| `shadow` | `[colour, x, y, blur]`, or a list of them |
| `opacity` | 0..1, the widget's own fill, edge and shadow; or a value binding they follow (`"opacity": "mission.fade"`) |
| `tint` | colour multiplied into a picture or a text; or `{"by": <value>, "stops": [colours]}`: the colour that far along the stops (the retail file's waiting volley: `{"by": "pulse", "stops": ["#ffe64d", "#ffffff"]}`) |

`hover`, `pressed` and `on` (while the widget's `active` condition holds) are styles merged over the widget's own while that state
holds, so a button lights up without a second picture. `opacity` fades the widget's own paints; `tint` colours its picture or text.
`when` is a list of styles, each with an `if` condition, merged in order over all of these while their conditions hold (a later one
wins): `"when": [{"if": "item.recharging", "tint": "#8c8c8c"}, {"if": "item.hover & item.recharging", "tint": "#666666"}]`. A
picture's tint follows the state (a text keeps the tint it was built with).

## Widgets

Every widget has `type`, the placement keys, a style and optional `id` (unique in the layout, checked; a later mod finds the widget by it) and `show` (a condition,
see "Bindings"; the widget and its children are hidden while it is false). A key starting with `_` (`"_comment"`) is a note for
people, anywhere in the file.

| type | draws | own keys |
|---|---|---|
| `panel` | a box | `children` |
| `row`, `column` | a box that lines its children up | `children`, `gap`, `align`, `padding` |
| `image` | a picture from the overlay (`hud/...png`, any size), or a retail sprite (see "Retail art") | `src` (path or a picture binding), `sprite`, `fit`: `stretch` (default: the picture fills the box, whatever its shape), `contain` (the whole picture, as large as fits, centred) `cover` (fills the box, centred, the overflow cut off) or `none` (the picture at its own size in px, centred, whatever the window's size); a retail sprite keeps its shape in its box unless it says `stretch` (see "Retail art") |
| `text` | text | `text` (a string with text bindings in braces: `"{ship.name}"`), `font` (a name under `fonts`, or an overlay path), `font_size`, `colour`, `align` (`left`, `centre`, `right`: of the text in the widget's box; a box of no width centres the text on its point), `wrap` (`true`: the lines break at the box's width, and stand at the box's edge on its anchor's side, so a bottom-anchored text grows upwards; give it a `size` such as `["0.6 * @screen.w", 0]`), `strike` (`{"colour": "#d91a1a", "width": 2}`: a line of that colour and thickness, a length, through the middle of the text and as wide as it: a player out of the battle) |
| `gauge` | a value 0..1 as a bar or an arc | `value` (binding), `shape`: `bar` (fills from `from`: `left`, `right`, `bottom`, `top`) or `arc` (`from`, `to` in degrees clockwise from up, `width`), `fill` and `track` paints; or `crop`: a retail `sprite` in its untrimmed box, of which only the part `value` of the way from `from` shows, in whole reference px (the weapon panel's recharge bars; a trough is an image of its own) |
| `button` | a box that does `action` when clicked | `action` (binding), `active` (condition), `children` (its icon and label) |
| `repeat` | its `children` once per item of a list binding (gun banks, fleet ships, engine orders, formations), placed by the parent `row`/`column`, or at each item's own place (see "Placing a repeat's items") | `over`, `children`, `max`, `place`, `grid` |
| `chat` | the Chat History's lines, only in `screens.chat` (see "The Chat History") | `font`, `font_size`, `colour`, `gap`, `thumb` |
| `radar` | the ships the radar shows (the shared contacts: living, seen ships within its range; none while a mission switched the radar off), only in `screens.battle`: one icon per ship at its bearing and distance, ahead up, from the box's centre (`size` needed) | `range` (the full range's distance from the centre, as a share of the box's width; default 0.5), `icons`: `enemy` and `friend`, each `{"sprite": ...}` (retail sprites) |

A mod that only changes part of another layout says so with `extends` and edits the widgets by `id` (see "Changing another
layout"); without `extends` its file replaces the layout below it whole.

## Bindings

A binding is a dotted name, resolved once when the widget is built. Inside a `repeat`, `item.` names the current item, and only
the `item.` names of that list can be used there (each list below says which).

**Values (0..1)**: `ship.hull`, `ship.crew` (the retail "combat strength" gauge), `ship.sail`, `head.open`; per gun bank
`item.recharge`; per fleet ship `item.health`; `pulse`: 0..1 and back twice a second of real time, the beat a clicked bank's
volley pulses to while it waits for its guns (PROVISIONAL, not the original's); `engine.level`: the ordered engine order as 0, 1/3,
2/3, 1 (Stop, Slow, Full, Emergency), for a frame `by` it; `mission.fade` (not retail: how black `OP Fade` makes the picture);
`journal.open` (how far the mission's journal has opened).

**Conditions** (for `show` and `active`; `!name` negates, `a & b` needs both, `a | b` either; `&` binds tighter): `menu.enemy`,
`menu.friendly`, `menu.own` (which options menu is open; see "Under the mouse"), `paused`, `cinematic`, `weapons_shown` (the weapon-panel toggle),
`direct` (the command ship is the one flown), `selected.other` (a ship other than the command ship is selected: the name plate shows), `ships_open`, `commands_open`, `chat_open`, `advanced_movement`, `speed_control`
(the game-speed mod is on), `notice` (the battle notice shows), `ended` (the battle is decided: its end line shows), `loading` (the battle is loading), `overlay` (the mission rules show a full-screen picture), the mission texts' `mission.speech` (a line at the docked talking head), `mission.cutscene` (a line while the cutscene bars are up), `mission.top` and `mission.bottom` (a line at the floating talking head at the top left or the bottom right), `mission.portrait` (the floating head's line has a speaker's face), `mission.bars`, `mission.fade`, `mission.hint` (retired by #834: the original has no hint line, so it is always off; kept for format 1), `mission.end` (always off since #939 step 8: a mission ends through the end line and the Game Summary; kept so older layouts load), `briefing` (mission one's opening runs), `briefing.line` (a line of it plays), `head.speaking`, `head.named` (the speaker has a name: not a crew callout), `head.closed`, `head.opened` (the talking head's iris is shut, or
fully open: `head.open` is 0, or 1), `docking`, `boarding`, `auto_fire`, `radar` (the mission has not switched the radar
off), `cease_fire` (the fleet holds fire), `engine.<stop|slow|full|emergency>` (the ordered engine order, or one at or below it with `engine.at_least.<order>`);
per gun bank `item.ready`, `item.recharging`, `item.destroyed`, `item.out_of_range`, `item.armed`, `item.volley`, `item.detonate`
(not retail, #257: the bank has a shell in flight that a click on its icon sets off), `item.hover`
(the mouse is on the bank's button, hovered or pressed: what else of the bank shows it, such as its frame); per fleet ship
`item.selected`, `item.docking`, `item.boarding`; per formation `item.active`; `formation.<key>` (the fleet holds that formation:
`formation.line_abreast`, the keys of `item.key`); per row of the ship bar (`fleet_rows`) `item.last` (the bottom row); `players` (the battle
has a player list: `alliance::Roster`), `players.changeable` (alliances may change in this battle); per player `item.alive`, `item.local` (the
player at this machine), `item.allied` (allied with the local player); `journal` (the mission's journal is open:
`menu/journal.rs`), `journal.ready` (its opening has reached its contents), `journal.has_prev`, `journal.has_next` (a page before or
after the one shown), `journal.book` (the journal's book picture `menu/journal_bg.png` is in the assets).

**Text** (anywhere in a text: `"Speed {speed.label}"`): `ship.name`, `ship.class`, `selected.name` (the selected ship's name: the plate's text), `skin` (the
player's art set in lower case, `navy`, `pirate` or `procyon`: `"src": "hud/bar/{skin}.png"`), `faction` (the same as retail names
write it, `Navy`, `Pirate` or `Procyon`: `"sprite": "ShipName_HUDComponent_Backdrop_Left_{faction}"`; such a name is fixed for the
art set, so an image is sized by it and `--check-mod` looks it up in each set with the set's name filled in), `speed.label` ("2x", "Paused"), `notice.text` (the battle notice), `end.line` (the end line), `overlay.name` (the mission overlay's name, `credit01`: empty without one), `mission.speech` (gameplay speech's line), `mission.cutscene` (a cutscene's line), `mission.top` and `mission.bottom` (the floating talking heads' lines), `mission.hint` (retired by #834: always empty; kept for format 1), `mission.end` (always empty since #939 step 8; kept so older layouts load), `briefing.line` (the opening's line), `head.name` (the speaker's
name, PROVISIONAL: read off the face picture's name; the retail HUD names nobody); `item.name`
of a fleet ship or an engine order; `item.key` of an engine order or formation (`full`, `line_abreast`), for picture paths such as
`"src": "hud/my/formation_{item.key}.png"` (in a repeat, braces inside a path are filled once per item; outside one the path follows
the game, `"hud/overlay/{overlay.name}.png"`, and draws nothing while a binding in it is empty; `{binding}` alone is a live picture);
`item.bank`, a gun bank's number on its class, for retail names (`@WeaponBar_SlotOffset_From_TopLeft_{item.bank:02}`).
`players.count`, the player list's rows, a number for lengths too; per player `item.name` (a computer player's is the retail
"Computer"), `item.flag` (the flag's number: `"FrontEnd_Flag_Small_Icon_{item.flag:02}"`), and `{item.colour}` as a colour (the
player's). `fleet.rows`, the ship bar's rows (two fleet ships a row, at least one), a number for lengths: `"{fleet.rows} * @ShipBar_StretchedCenter.h"`.
`journal.title`, `journal.text` (the journal's title and the text of its page shown), `journal.backdrop` (the path of its book
picture, empty without one: `"src": "{journal.backdrop}"` draws nothing on an older import), and the colour binding `{journal.ink}`
(the journal's title and text colour: hud.hdt's green on the black glass, a dark ink of ours on the book, PROVISIONAL).
`{name:0N}` pads a text with zeros to `N` characters (`N` at most 9).

**Pictures**: `ship.icon` (the command ship's `ShipBar` icon), `ship.outline` (its weapon-panel outline), `head.portrait`
(the speaker's face), `item.icon` (a gun bank's or fleet ship's icon), `mission.portrait` (the floating talking head's speaker),
`journal.picture` (the picture of the journal's page shown).

**Lists**: `guns` (the command ship's selectable banks), `fleet` (the ship bar's ships), `engine_orders` (the four orders),
`formations` (the six formation buttons), `fleet_rows` (the ship bar's rows: two ships a row, at least one), `players` (the player
list's players, in the roster's order).

**Actions**: `pause`, `panic_fire`, `toggle_weapons`, `ships`, `commands`, `chat`, `movement`, `ship` (back to the command
ship), `map`, `engine.<order>`, `formation.<key>` (the fleet takes that formation), `engine_dial` (the retail speed dial: the order whose segment is nearest the click in the
widget's box, PROVISIONAL segment centres from the Navy art in every set), `speed.slower`, `speed.faster`, `attack`, `cease_fire`; `item` on a gun bank (fire or arm it),
a fleet row (select it), an engine order, a formation or a player (the camera goes to the player's first ship, when the local player
has none left or is allied with it); `alliance` on a player (ask to change the alliance with it: shared `alliance::click`);
`journal.prev`, `journal.next`, `journal.exit` (the journal's buttons: turn a page; close it, or after a won mission go on to the
next one).

## Retail art

A layout can draw the retail HUD art the way the classic HUD does, with the retail numbers as they are in the data.

**Reference units.** `"units": "ref"` on a widget makes its lengths and those of its children (`at`, `size`, font sizes, gaps,
radii, edges, shadows) **reference px**: the retail art's 640x480 pixels, 1/960 of the window height, so at 960 px high a sprite is
drawn 1:1 (1 reference px = 1.125 layout units). As in every unit, a box's place and size are rounded to whole pixels the way the
classic HUD places its sprites, so a sprite lands on the pixels the classic HUD draws it on. Each widget's place is rounded in its
parent, so a part lands on the classic pixels when it is nested as the classic HUD nests it: the weapon toggle's button is the
compass's child at the arm's place plus its own offset, not the arm's child. A child may switch back with `"units": "layout"`. `"units": "canvas"` is
the retail front-end screens' 800x600 canvas: 1/600 of the window height, and the retail numbers (`@` terms, a sprite's own size) are
read as its own px, as those screens' art is drawn (the journal: an `"anchor": "centre"` box of `[800, 600]`). A
box centred by its anchor (`bottom`, `left`, ...) centres its whole-pixel length and rounds the half pixel down, as the classic HUD
centred the main bar (in layout units it rounds its offset).

**Sprites.** `sprite` on an `image` or a `button` draws a retail HUD sprite by name (`hud/sprites/<name>/<set>/...` of the import),
in the player's art set: one widget looks Navy, Pirate or Procyon with the player's ship.

```json
{"type": "panel", "anchor": "bottom-left", "at": [0, 0], "units": "ref", "size": "@COMPASS_OVERLAY.size", "children": [
  {"type": "button", "action": "map", "sprite": "Compass_Background", "at": "@COMPASS_WINDOW_BACKGROUND"},
  {"type": "image", "sprite": "COMPASS_OVERLAY"},
  {"type": "button", "action": "pause", "sprite": "MAINBAR_IS_NOT_PAUSED_BUTTON", "on_sprite": "MAINBAR_IS_PAUSED_BUTTON",
   "active": "paused", "at": [200, -80]}]}
```

| key | |
|---|---|
| `sprite` | the sprite's name. A picture binding (`"{head.portrait}"`) or a name with text bindings (`"ShipStatus_Icon_{...}"`) follows the game, and then the widget needs a `size`, except `{ship.icon}` and `{ship.outline}`, which are known when the battle screen is built. A fixed name the art set lacks hides the widget, as the classic HUD leaves such parts out |
| `size` | left out: the sprite's own untrimmed size (its hud.hdt rectangle). Given, that box is stretched over it |
| `states` | the sprite's hover and pressed art (`CursorOver`, `CursorDown`) while the button is hovered or pressed; a state the art set lacks shows the idle art. Default `true` on a button; an image has no states |
| `on_sprite` | the sprite shown, with its own hover and pressed art, while the widget's `active` condition holds (the pause button's paused art) |
| `idle` | `false`: nothing is drawn while the button is idle, only its hover, pressed and `on_sprite` art (for a button whose idle art is part of a bigger picture, such as the composed main bar) |
| `clip` | `true`: what is past the widget's box is not drawn (any widget) |
| `skin` | the art set its sprite and its own `@` terms are read in: `player` (default), `menu` (the front-end Navy set) or `Navy`, `Pirate`, `Procyon` |
| `fit` | `stretch`: the sprite stretched over its box to the pixel, whatever its shape (the commands window's pieces). Left out, it keeps its shape in its box as the classic HUD drew its sprites: a box rounded a fraction of a pixel off the art's shape changes nothing, and a box of another shape shows the art at its own shape, centred (the star map's world lines). Also on a `button` with a `sprite` |
| `min` | the least size of a `panel`, `row` or `column` without `size` (which fits its contents): two lengths, retail terms allowed |
| `padding` | a row's or column's room inside its edges: one number, or `[top, right, bottom, left]` lengths with retail terms (`"0.5 * @ShipNameBackdrop_Left_WhiteBanner.w + 4"`) |
| `slice` | on a `panel`, `row` or `column`: the strip as its backdrop, under its children, over its whole box (its `tint` applies). On an `image`: an `image` drawn as a group of `data/hud/slices.json` (`"tooltip"`, `"ribbon"`): the group's strip in the widget's art set, its end caps kept at their width (grown with the box's height) and its middle stretched over the widget's `size`; not with `sprite` or `src`. `--check-mod` looks the strip up in every art set (the game-speed plate's backdrop) |
| `flip` | `x`, `y` or `xy`: an image's sprite mirrored across its box, its trim mirrored with it (the star map's world lines, one corner picture in four quarters) |
| `scroll` | `{"count": 10, "speed": [10, 100]}`: `count` copies of an image strewn over its parent, each scrolling right at its own speed between the two (units a second, real time) and starting again past the parent's left edge once it has left on the right (the star map's alien text). The widget's own `at` and `anchor` are not read; the places and speeds are the classic map's |
| `sprite` on a `panel`, `row` or `column` | its backdrop: the sprite's idle art stretched over the whole box under its children, placed by its trim (across in shares of the box, whose width may follow its contents; down in whole px when the box has a `size` or `min` height). The name plate's centre piece, as wide as the name |
| `crop` | `true`: the sprite's untrimmed box is cut to the widget's `size` from its top-left instead of stretched over it (the main bar's buttons, whose art reaches past their part's box); a still sprite only |
| `snap` | `edges`: both edges of the box on whole pixels, so boxes that tile one picture share their edges (the main bar's parts); needs a `size` and the top-left anchor. `box` (default): its place and its size rounded on their own |
| `frames` | an animation (images only): the sprite's `{frame}` is filled with each frame in turn, a count `n` (`0` to `n - 1`) or a list of texts. The widget's box is the first frame's, and each frame fills it as drawn, in whole px |
| `fps` | the frames a second of an animation, looping on game time (it stops while the game is paused, as the classic HUD's animations did; not confirmed against the original) |
| `clock` | the clock `fps` runs on: `game` (default) or `real` (it runs on while the game is paused, as the star map's do) |
| `by` | a value (0..1) that picks the frame instead: `round(v * (n - 1))`, the first at 0 and the last only at 1 |

```json
{"type": "image", "sprite": "TalkingHead_Portal_{frame}", "by": "head.open",
 "frames": ["Closed", "ClosedToOpen0", "ClosedToOpen1", "...", "ClosedToOpen9", "Open"]}
{"type": "image", "sprite": "TalkingHead_Portal_VoiceBox_{frame}", "frames": ["Start", "Frame0", "Frame1", "Stop"], "fps": 10}
```

The sprite is drawn **trim-aware**: the import cuts the transparent border off every sprite, and the trimmed picture is put back
where it was in the untrimmed box, at the picture's own resolution (a mod's 2x copy of a sprite stays sharp). The widget's box is the
untrimmed box: a button takes the pointer on all of it. An image lets the pointer through, as any picture does; art that must take
the clicks (so they do not reach the sea under it) stands in a painted panel, which may be transparent (`"fill": "#00000000"`). A
sprite's `tint` colours it.

**Retail numbers.** `at` and `size` may read the art set's numbers, in reference px (times 1.125 in layout units):

| form | value |
|---|---|
| `"@NAME"` | the hud.hdt offset `NAME` (its `TopLeft X, Y`) |
| `"@NAME.size"` | the untrimmed size of the sprite `NAME` |
| `"@A + @B - @C.size"` | a sum of those |
| `[x, y]` with `x`, `y` numbers or `"@NAME.x"`, `"@NAME.y"` (an offset's), `"@NAME.w"`, `"@NAME.h"` (a sprite's size), summed with `+`, `-` and numbers | one length each: `[0, "@Move_ToggleWeaponBar_Detail_Down.y - @WeaponBar_ToggleDetail.h"]` |
| `"@bar.size"`, `"@bar.w"`, `"@bar.h"` | the art set's composed main bar (`hud/bar/<set>.png`, made at import; its boxes are in the `.json` beside it) |
| `"@bar.NAME"`, `"@bar.NAME.size"`; `"@bar.NAME.x"`, `.y`, `.w`, `.h` | the box of the bar's part `NAME` (its sprite's name): its top-left `(x, 0)` and its size |
| `"@screen.size"`, `"@screen.w"`, `"@screen.h"` | the window, in reference px (`"0.5 * @screen.size"`: a quarter of it) |
| `"@value(GROUP, KEY)"` | a plain number of hud.hdt (`hud/hud.json`), by its group and key, as both axes: `"@value(Player Names Window, PlayerNamesWindow: Flag Pixel Width)"`; the art set's own number, else the one all sets share. `--check-mod` looks it up: in no art set is an error, missing from some a warning |
| `N * term` | any term times numbers, or times a number binding filled when the widget is built: `"{fleet.rows} * @ShipBar_StretchedCenter.h"` |

A name the art set lacks reads 0. `--check-mod` checks the forms and, with imported assets, looks up every fixed sprite and offset
name: in no art set is an error, missing from some a warning. A name may hold text bindings, filled when the widget is built:
`"at": "@WeaponBar_SlotOffset_From_TopLeft_{item.bank:02} + @Offset_WeaponBar_GunIcon"` puts a part on its gun bank's slot
(`--check-mod` checks the bindings; such a name is looked up when the widget is built).

## Placing a repeat's items

A `repeat` in a `row` or `column` lines its items up; elsewhere each item is a box of the repeat's `size` at its `at`, or at its own
place by `place`, from the repeat's `at`. `grid` takes numbers or `@` expressions.

| `place` | items stand |
|---|---|
| `"sides"` (guns) | by where their guns stand: port, centre line and starboard columns, bow first; `grid: [column distance, row pitch]` |
| `"stack"` | one `grid` step from the last: item `i` at `i * grid` (the ship bar's frame rows: `grid: [0, "@ShipBar_StretchedCenter.h"]`) |
| `"pairs"` (fleet) | two a row, the two columns spread evenly over `grid[0]` (as much space beside them as between them), rows `grid[1]` apart, the last ship alone in its row centred (the retail ship bar's slots) |

**Floor.** `"floor": <length>` on a vertically centred widget of a screen (anchor `left`, `centre` or `right`, with a `size`) keeps
its bottom edge at least that far above the screen's bottom: the retail ship bar is centred on the right edge but never lower than
just above its toggle. A widget inside another ignores it.

**The ship bar.** The battle screen is built again when the number of fleet ships changes, so a bar sized by `{fleet.rows}` and
slots placed by `pairs` follow the fleet.

## Changing another layout

A layout file with `"extends"` is laid over another layout and changes it, so a mod that moves one button does not copy the rest:

```json
{"extends": "layout",
 "styles": {"red": {"fill": "#7a1f1fe0"}},
 "edits": [
   {"id": "compass.dial", "set": {"at": [140, -20]}},
   {"id": "weapons", "remove": true},
   {"id": "name", "set": {"style": "red", "edge": null}},
   {"after": "name.text", "insert": [{"type": "text", "id": "name.speed", "text": "{speed.label}"}]},
   {"id": "bar", "add": [{"type": "button", "id": "bar.map", "action": "map"}]},
   {"id": "clock", "replace": {"type": "text", "id": "clock", "text": "{ship.class}"}}
 ]}
```

`extends` works as for every mod file (docs/modding.md): `"layout"`, the file's own name, is **the layout below this one**: the
next mod down that has a `data/hud/layout.json` (list it in `mod.json` `requires`), else the engine's `content/`, whose
`layout.json` is the retail layout. Any other name is the file `data/hud/<name>.json` beside it (in this mod, else below), for a
mod that keeps a base layout under a name of its own; `"retail"` is the retail layout as the mods below left it, past their
`layout.json`. Mods stack: each one's edits apply to the layout the mods
under it made.

The file is merged over its base the way any mod file is: objects key by key (`styles`, `fonts`, `world`, `pointer`, `screens`
keep the base's entries and take the file's), a list or a value the file gives replaces the base's (a `screens.battle` list given
here replaces the base's list, and its edits then apply to the new list). A top-level `"set"` of JSON pointers runs next. Then
`edits`, in order:

| edit | does |
|---|---|
| `{"id": X, "set": {...}}` | each key given replaces that key of widget X (a whole key: `children`, `style`, `at`); `null` removes the key |
| `{"id": X, "remove": true}` | removes X and its children. Removing `screens.chat` or `screens.plate` gives that part back to the retail file's |
| `{"id": X, "replace": {...}}` | puts a widget in X's place |
| `{"id": X, "add": [...]}` | adds widgets to X's children, after the ones it has |
| `{"before": X, "insert": [...]}`, `{"after": X, ...}` | puts widgets in X's list just before or after it (not beside a part that stands alone, such as `screens.plate`) |

An id is found anywhere: in every screen and world list, in children, in a chat `thumb`, in the menu's backdrop and slots. An
edit that cannot apply (no widget has the id, the id is on two widgets, two operations in one edit) is left out and logged when
the game starts; the other edits still apply.

The retail layout's ids follow a `part.thing` scheme (`bar.pause`, `compass.dial`, `ships.slot.icon`) and are frozen: a later
version of `retail.json` keeps every id it has now, on the widget it names, so an edit written against it keeps applying. New
widgets get new ids. The test `the_retail_layout_ids_are_frozen` (`hud_layout.rs`) holds the list.

`check` and `--check-mod` check the merged layout as one: an `id` used twice is an error, as are an unknown id in an edit, a base
that no layer has, and files whose `extends` go round in a circle. What an edit puts in or sets is reported in the edit
(`edits[3].insert[0].text: no text 'ship.nam'`), the rest where it stands in the merged layout. `--check-mod` finds the base in
the mods the mod `requires` (when installed), then `content/`, then the imported assets. `edits` in a file without `extends` is
an error.

## The Chat History

`screens.chat` is one widget, the panel, drawn while the Chat History is open (the `chat` action, the main bar's speech bubble).
Opening and closing it, which lines it holds and their order are the classic log's (`panels::ChatLog`); over the panel the mouse
wheel scrolls the lines instead of the camera, and a new line scrolls them to the end, as in the classic panel. The panel takes the
clicks that land on it. Inside, one widget of type `chat` is the box of the lines:

```json
"chat": {"type": "panel", "anchor": "bottom", "at": [0, -150], "size": [560, 190], "style": "glass", "children": [
  {"type": "chat", "at": [16, 30], "size": [528, 146], "font": "body", "font_size": 15, "gap": 6,
   "thumb": {"type": "panel", "size": [5, 28], "radius": "round", "fill": "#c8a560"}}]}
```

| key | |
|---|---|
| `font`, `font_size` | the lines' font |
| `colour` | every line in this colour; left out, each line keeps its own (the speaker's colour, else the subtitle gold) |
| `gap` | space under each line, and between the lines and the thumb |
| `thumb` | a widget (its `size` and look) that runs down the box's right edge, at the top with the oldest line showing and at the bottom with the newest; its `at` moves it from the box's top-right corner (the retail thumb stands past the lines' right edge: `[5.5, 0]`); left out, no thumb |

Lines wrap at the box's width (less the thumb and `gap`).

## The name plate

`screens.plate` is one widget drawn while a ship other than the command ship is selected, where the classic HUD shows that ship's
name plate (and hides the controls that only work on the command ship). Its text is `{selected.name}`:

```json
"plate": {"type": "row", "anchor": "top", "at": [0, 12], "padding": 8, "style": "glass", "children": [
  {"type": "text", "text": "{selected.name}", "font": "title", "font_size": 26, "colour": "#e8cf94"}]}
```

## Messages

`screens.messages` is a list of widgets drawn over the whole window on a root of their own, above the battle HUD, the Chat History
and the star map and below the options menu and the cursor. The shared HUD systems do not hide it: it shows in cinematics, with
the HUD hidden, and before the player's ship exists. Each widget shows by its own `show`; the list's order is the drawing order (a
later widget draws over an earlier one). A painted message never takes a click.

Its bindings: the mission texts (shared: `rules::MissionScreen`, kept from the mission's script or a skirmish map's): `mission.bars`,
`mission.fade` (with the value `mission.fade` for the cover's `opacity`), `mission.cutscene` and `{mission.cutscene}` (any line while the
cutscene bars are up), `mission.top` / `{mission.top}` and `mission.bottom` / `{mission.bottom}` with `mission.portrait` /
`{mission.portrait}` (the floating talking heads: speech `head` 0 at the top left, `head` 1 at the bottom right in a cutscene; the retail
file's `mission.banner` and `mission.head_bottom`), `briefing`, `briefing.line` and `{briefing.line}` (mission one's
opening), `mission.speech` and `{mission.speech}` (gameplay speech, a skirmish map script's included), `mission.hint` and
`{mission.hint}` (retired by #834: kept for format 1, never set), `mission.end` and `{mission.end}`, and the colour binding `{mission.speech_colour}` (the speech event's own text
colour; gold without one, PROVISIONAL); `overlay` and `{overlay.name}`, the mission rules' full-screen picture (`Open HUD Texture Overlay`: the end credits, the
tutorial pages; the retail file draws `hud/overlay/{overlay.name}.png` at its own size, `fit: "none"`); `notice` and `{notice.text}`,
the network match's line ("Connection lost with Bob.") while it shows (6 s of real time, PROVISIONAL); `ended` and `{end.line}`, the
battle's game-over line ("Game Lost!  Exiting...") from the decision until the Game Summary; `loading`, while the battle loads
behind a cover (not retail: the retail file's is black with one word, last in the list so it covers the rest; the pointer is hidden
meanwhile).

```json
"messages": [
  {"type": "text", "show": "ended", "anchor": "centre", "text": "{end.line}", "font_size": 40, "colour": "#ffffff"}
]
```

## The ring under the ship

`world.ring` replaces the classic objective indicator (the compass disc and the arrow under the player's ship):

```json
"world": {"ring": {"image": "hud/sequel/ring.png", "radius": 1.0, "north": true,
                   "objective": {"image": "hud/sequel/objective.png", "at": 1.25, "size": 0.25},
                   "contacts": {"enemy": "hud/sequel/pip_enemy.png", "friend": "hud/sequel/pip_friend.png", "at": 1.12, "size": 0.09}}}
```

The ring picture lies flat under the ship, its top edge facing north (`north`; false turns it with the ship), sized to the ship's
selection ring times `radius`. `objective` is a picture whose top points at the current objective point, placed `at` times the
ring's radius (hidden when there is no objective point, as the classic arrow). `contacts` puts one picture per ship the classic
radar would show at its bearing on the ring (same range, same visibility rules), so a layout may drop the radar disc.

## Ship labels

`world.labels` is a list of widgets drawn over every ship whose classic banner would show (alive, visible to the mission, seen by
the player, the HUD on, `N` not pressed, within 150 units of the camera, as the original's 'On When Close'). They hang by their
anchors from the point above the ship's sails: `"anchor": "bottom", "at": [0, -12]` stands a widget 12 units above it. Inside,
`item` is the ship: `item.name` (the banner's text: mission name, own name or class), `item.health`, `item.friendly`, `item.enemy`,
`item.player`, and the colour binding `{item.colour}`: the banner's colour (the rules' banner type, else the owner's map colour,
else red for our side and blue for the others), usable as a `fill`, `edge`, text `colour` or picture `tint`. A row or column
without a `size` fits its contents and centres on its anchor (a name pill as wide as the name). A label never takes a click: a
painted label lets it through to the ship, as the retail banner does. A label fades in and out over a second of real time, as the
retail banner (`banner_alpha`). The retail file's banner is a `row` with the `ribbon` slice as its backdrop, tinted `{item.colour}`,
fitting the name between its caps (`min`, `padding`).

## Boarding fights

`world.boarding` hangs widgets on every live boarding fight (the crews are fighting), on the projected point of the boarded ship:

```json
"world": {"boarding": {"near": 250, "widgets": [{"type": "gauge", "units": "ref", "at": [-45, -40], "size": [90, 16], "shape": "bar", "from": "left", "value": "item.share", "fill": "#408cff", "track": "#e64033"}]}}
```

They show while the camera is within `near` world units of that ship (default 250, the retail bar's PROVISIONAL distance) and not
in a cinematic. Inside, `item` is the fight: `item.share` (the strength left on the player's side, 0..1: `boarding::friendly_share`)
and `item.attacking` (the player's side boards: its disc carries the sword). The retail file's bar is hud.hdt's
`BOARDINGSTATUS_*` art: the strength bar between the `RelativeStrengthBar_*` corners as one bar gauge (blue the player's share, the
red track the rest), the barbell over it, and the two discs at their hud.hdt offsets.

## The target

`world.target` replaces the classic chevrons on the target. It marks what they mark (the target the player aimed at while flying
the selected ship, else the one that ship was ordered at) and shows and hides with them:

```json
"world": {"target": {"min": 56, "scale": 1.25, "widgets": [{"type": "panel", "anchor": "top-left", "size": [16, 2], "fill": "#ec6a52"}]}}
```

The widgets hang in a square box centred on the target, as wide as its hull on screen times `scale` and never narrower than `min`
units, so a widget anchored to a corner sits on that corner of the target. `units` (`layout` or `ref`) is the units of `min` and
`corners`. `corners` draws four copies of a retail sprite round the target, as the retail chevrons: `{"sprite":
"ShipTargeted_Icon_Enemy", "size": [0.3, 16, 40], "from": [0.8, 20, 0.2]}`; the sprite's own picture is the bottom-left one and the
others are it turned a quarter each; with `r` the target's radius on screen in units, each is `clamp(size[0] * r, size[1],
size[2])` square, its centre `from[0] * max(r, from[1]) + from[2] * side` out from the target's centre along both axes. Inside, `item` is the target with the names of a ship
label (`item.name`, `item.health`, `item.friendly`, `item.enemy`, `item.player`, `{item.colour}`); a space animal has none of them
(no name, 0 health, neither friendly nor enemy). The mark takes no clicks.

## Under the mouse

`pointer.cursors` gives the cursors their pictures, by key:

```json
"pointer": {"cursors": {"default": {"image": "hud/my/pointer.png", "size": [36, 36], "hot": [4.5, 3.4]},
                        "attack": {"image": "hud/my/attack.png", "size": [36, 36]}}}
```

`size` is in layout units and `hot` is the point of the picture on the mouse, in units from its top-left (default its centre). A
cursor may instead be a retail `sprite` of the player's art set, placed by its trim in its untrimmed box (its `size` by default),
with `"units": "ref"` and a `hot` made of retail terms, as the retail file's: `{"sprite": "Cursor_PrimaryShip_Select", "units":
"ref", "hot": "-@Offset_Cursor_PrimaryShip_Select"}` (the classic cursor's top-left stood `Offset_<sprite>` from the mouse).
Which cursor shows when is the classic choice: `focus` (the selected ship), `select_command` and `select_other` (a ship of the
fleet), `dock`, `cant` (nothing to do), `attack` (an enemy, flying the command ship) and `attack_order` (an enemy, giving a fleet
ship its order), and over the sea with a lob bank armed `lob_grav`, `lob_nova`, `lob_star`, each with a `_no` twin for no firing
solution. A key the file leaves out keeps the retail file's cursor (the cursors are filled in key by key, not as one part).
`default` is the plain pointer in battle (the system pointer is hidden while it shows); without it the system pointer stays.

`pointer.menu` draws the right-click options menu. When it opens, which slots it has, which are greyed and what a click does are the
classic menu's:

```json
"pointer": {"menu": {"slot": 54, "ring": 66, "start": 0,
                     "backdrop": [{"type": "panel", "anchor": "centre", "size": [204, 204], "radius": "round", "fill": "#101a28e0"}],
                     "slots": [{"type": "image", "src": "hud/my/menu_{item.key}.png", "anchor": "centre", "size": [38, 38], "show": "item.enabled"}]}}
```

`backdrop` hangs on the click point (anchor its widgets `centre`); `menu.enemy`, `menu.friendly` and `menu.own` say which menu is
open (an enemy ship or base; another ship of ours, a dockable base or scenery; the selected ship itself). Each slot is a `slot` x
`slot` box whose centre stands `ring` units from the point, the first `start` degrees clockwise from up and the others following
clockwise, evenly spread; the box is the slot's click target. With `"place": "offsets"` (the retail file's) the slots stand as the
retail menu's instead: each is its retail icon's untrimmed box at the art set's hud.hdt `OPTIONS_MENU_SLOT_OFFSET_<i>_OF_<n>` from
the point, in reference px, and `slot`, `ring` and `start` are not read. `slots` is drawn in every box with `item` the slot:
`item.key` (`focus`, `stop`, `dock`, `tow`, `tow_stop`, `board`, `board_stop`, `grapple`, `grapple_stop`, `hold`, `hold_stop`,
`cloak`, `cloak_stop`), `item.sprite` (its retail icon, `OPTIONS_MENU_BUTTON_DOCK`: `"sprite": "{item.sprite}", "size":
"@{item.sprite}.size"`), `item.enabled` (it can be clicked) and `item.hover` (the mouse is on it; a slot widget's `hover` style
applies then too). The menu's widgets take no clicks.

## The course line

`world.course` changes how the predicted course and the waypoint marks look; where the dashes fall, how the line fades after an
order, where it stops and where the accept and cancel marks take clicks stay the original's:

| key | default (retail) |
|---|---|
| `dash` | `hud/tex/hud_waypointline2.png`: the picture of one dash, its top along the path |
| `dash_size` | `[2, 6]`: across and along the path, world units |
| `blend` | `"add"` (dark parts show nothing); `"alpha"` for a picture with transparency |
| `fade_along` | `0.4`: how much fainter the last dash is than the first |
| `colour` | `#ffffff`, multiplied into the dash |
| `marks` | `{"accept", "plot", "cancel"}` pictures: the course's end, points not accepted yet and the star under the cursor, and the cancel X |
| `mark_size` | `9` (drawing only) |

## The star map

`screens.map` is the widget tree drawn while the star map is open. Opening and closing (the `map` action, M, Esc, a click), its
sounds and what it may show are the shared map's (`starmap.rs`). Its root covers the screen; a full-screen dimmer is a panel of
`"@screen.size"`. It adds one widget, `chart`: the playable square stretched over the widget's box, north up, with

| key | |
|---|---|
| `backdrop` | the mission's backdrop picture under it (default true; `tint` colours it) |
| `lines` | `[paint, width, cells]`: a grid of `cells` x `cells` |
| `icons` | per kind (`player`, `ally`, `enemy`, `whale`, `objective`): a picture, `{"image", "size", "turn"}`, or a retail sprite of the player's art set, `{"sprite", "turn"}`, drawn trim-aware in its untrimmed box (in reference px, or a square of `size` in the chart's units). A sprite with `{frame}` in its name animates: `"frames": 4, "fps": 10`, on the `clock` `game` (default) or `real`. `turn` turns it with the ship. A kind left out is not drawn; an icon whose point is off the chart is not drawn |
| `labels` | the place names the mission shows: `{"font", "font_size", "colour"}`, centred under their point; left out, none |
| `clip` | `false`: an icon near the edge is drawn whole, past the chart's box (default: cut to it) |

The objectives text is the text binding `map.objectives` (the active tasks, one per line), with the condition `map.has_objectives`.
Two charts may lie on one square: the retail file's first draws the backdrop (fading in), the second the icons and names (shown at
once), with the alien text between them and the objectives box.

**Opening.** The original's map opens over 1 s (`Animation Speed MapBackdrop`): its blue background and world lines fade in over the
whole second, the alien text over its last fifth. A widget of the map with `"reveal": [from, to]` fades in, children and all, over
that share of the second (`[0, 1]` the whole of it, `[0.8, 1]` its end); a widget without it shows at once. The second is the
original's whatever the layout says: `reveal` only chooses what shows when. Closing is at once, as in the classic map.

## Stages

1. Stage 1: the format, the battle screen, `world.ring`, `world.labels`, `world.course`, `world.target`, `pointer` and
   `screens.map`.
2. Stage 2: `screens.chat`, `screens.plate` (and `selected.name`, `selected.other`), `fit` on pictures, the map's open animation
   (`reveal`).
3. Stage 3 (design: `docs/hud-layout-stage3.md`): retail units, sprites and offsets (done, "Retail art"); `extends` with edits by
   `id` (done, "Changing another layout"); the classic HUD written as a layout in `content/` (the weapon panel, the talking head, the compass corner, the main bar, the ship bar and the commands window, the cursors, the options menu, the ship banners, the target chevrons, the star map, the Chat History panel and the name plate: `retail.json`, done), and the Rust classic HUD removed (done), so there is one
   HUD and the retail one is its default file. Stage 3 is done; the retail layout's ids are frozen ("Changing another layout").
4. Stage 4 (design: `docs/hud-layout-stage4.md`): the rest of the battle screen: `screens.messages` (the battle notice, the end line,
   the loading cover, the mission overlay, the mission texts), the player list and `world.boarding`, with the bindings and keys they
   needed (`@value`, `strike`, `wrap`, a bound `opacity`, `fit: none`). Done; their ids joined the frozen list.
