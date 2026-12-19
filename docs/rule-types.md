# Mission rule Types

Reference of every condition and action `Type` a `mission.json` rule can use, for mod authors. How rules fit together (folder
layout, the keys of `mission.json`, a worked example) is in `docs/missions.md`; the engine-added extensions are introduced in
`docs/modding.md`. The tables below are generated from the rule schema (`--dump-rule-schema`, `game/src/rules/eval/schema.rs`) by
`tools/gen_rule_types.py`: do not edit between the markers, edit `tools/rule_types_notes.json` and re-run the script.

## Conventions

- A rule is `{"name", "Run Once", "Is Active", "conditions": [...], "actions": [...]}`. All conditions must hold; actions run in order.
  Every condition or action is an object with a `"Type"` and the fields listed below. Field names are exact, spaces, odd capitals
  and typos included.
- **Booleans are the strings `"TRUE"` / `"FALSE"`.** A JSON `true` reads as FALSE. Only the rule field `Is Active` and the task keys
  take JSON booleans.
- **Numbers must be JSON numbers.** A number written as a string reads as 0. Fields marked as a fraction (0..1) are fractions:
  damage, throttle, vulnerability and volume are `0.5`, never `50`.
- A missing field reads as its default. A field marked required is a mistake when absent: its default is a silent no-op or a condition
  that never holds. `--check-mission` reports it.
- A group spec is `Group` (a group of the mission, or an owner when no group has the name) or `Group,Unit` (one named ship).
  A misspelled name has no members: conditions on it are false, actions on it do nothing. `Player0 Group` always means the human player.
- `Equivalence` is `Greater Than`, `Less Than` or `Equal To`; anything else is false. `Equal To` on a measured number is rarely useful.
- Event conditions (kills, captures, entering a volume once per unit) count events, and are true when **more than** the quota has
  been seen since the rule last fired. A quota of 0 therefore means "at least one".
- An unknown `Type` is logged once, a condition is then false and an action does nothing.
- Origin: **retail** Types come from the original game's rule editor. **engine** Types were added by OpenProcyon
  and start with `OP `; the original ignores or rejects them.
- "ignored" in a field's description means the retail editor exports it but the engine never reads it.
- Things written PROVISIONAL are not verified against the original.

<!-- generated:begin -->
## Mission flow, timers and flags

Rule plumbing: run once at start, remember state in flags, measure time, end the mission.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `World Initialize` | condition | retail | none | True on the first evaluation of the world only, then never again. The usual trigger for setup rules. |
| `Flag Condition` | condition | retail | `Flag Name` (flag; required)<br>`Boolean Value` (bool; required; default `FALSE`) | Holds when the flag equals `Boolean Value`. A flag that was never set reads FALSE, so `TRUE` needs a prior `Set Flag Action`. |
| `Set Flag Action` | action | retail | `Flag Name` (flag; required)<br>`Boolean Value` (bool; required; default `FALSE`) | Sets the flag to `Boolean Value`. Flags are created on first use. |
| `Timer Condition` | condition | retail | `Timer Name` (timer; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Time in seconds` (number; required; default `0`) | Compares the timer's seconds with `Time in seconds`. A timer that was never started is false for every comparison. `Equal To` allows a tiny tolerance and is rarely useful; use `Greater Than`. |
| `Start Timer` | action | retail | `Timer Name` (timer; required) | Resets the timer to 0 and runs it; starting a running timer restarts it. Timers stand still during the opening-briefing pause. |
| `Stop Timer` | action | retail | `Timer Name` (timer; required) | Stops the timer advancing; it keeps its last reading (PROVISIONAL: reading after a stop is as the code stores it, not checked against the original). |
| `Goto Next Level` | action | retail | `World` (text; required)<br>`Display Loading String` (bool; ignored; default `FALSE`) | Ends the battle with the human players (and everyone allied with them) as the winners. `World` is not read: the next mission is the campaign's (PROVISIONAL: see `docs/missions.md`). Once the end line has shown, the mission's journal opens (its exit goes on to the next mission; #913); a map without a journal shows the Game Summary (in its campaign layout on a campaign map), then the next mission. Only the first end rule takes effect. |
| `End Game` | action | retail | `Loser - Custom Message String ID` (message; required)<br>`Winner - Custom Message String ID` (message; required)<br>`Use Custom Message` (bool; ignored; default `FALSE`)<br>`Show Stats Screen` (bool; required; default `TRUE`) | Ends the battle. The winners are those a winner action of the same rule named (`Team X Wins`, `Remaining Team Wins`, `Goto Next Level`); alone, the survivors win on a skirmish map (as `Remaining Team Wins`) and nobody wins in a mission (its defeat path; PROVISIONAL). The messages show on the end line and the Game Summary: a game-string id (`IDGS_...`), or an id of `media.json` `messages`; anything else ("GAME STRING") shows the default Game Won / Game Lost. `Show Stats Screen` FALSE skips the Game Summary: the next mission or the main menu follows the end line. |
| `Add Victory Points for SinglePlayer` | action | retail | `Victory points to be added` (number; required; default `0`) | Adds to the mission's score. Must be a whole non-negative JSON number. |

## Objectives and the star map

Tasks and the objective point are declared in `mission.json` (`tasks`, `points`); these Types change their state. Star map labels are `map_text`.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Set Objective Task Active State` | action | retail | `Objective Task` (task; required)<br>`Active State` (bool; required; default `FALSE`) | Shows or hides the task. A name that is not in `tasks` does nothing. |
| `Set Objective Task Failed State` | action | retail | `Objective Task` (task; required)<br>`Failed State` (bool; required; default `FALSE`) | Marks the task failed (or clears it). A name not in `tasks` does nothing. |
| `Set Objective Task Complete State` | action | retail | `Objective Task` (task; required)<br>`Complete State` (bool; required; default `FALSE`) | Marks the task complete (or clears it). A name not in `tasks` does nothing. |
| `Set Current Objective Point` | action | retail | `Objective Point` (point; required) | Selects the objective point by `Name` from `points`; `NO OBJECTIVE POINT` clears it. |
| `Set Current Objective Point On Ship` | action | retail | `Group Name` (group; required) | A snapshot: appends a new objective point where the group's first ship is now, under one fixed name, and makes the first point of that name current. The marker does not follow the ship, and running the action again keeps pointing at the first run's position. A group with no ship changes nothing. |
| `Set Current Objective Point Visible On Starmap` | action | retail | `Visible On Starmap` (bool; required; default `FALSE`) | Shows or hides the objective marker on the star map. |
| `Set Map Text Visibility` | action | retail | `Map Text Name` (map_text; required)<br>`Visible On Starmap` (bool; required; default `FALSE`) | Shows or hides one `map_text` label on the star map. |
| `Is Starmap Open` | condition | retail | none | Holds while the star map is open. |
| `TUTORIAL - Pause when starmap opens?` | action | retail | `Pause when starmap opens` (bool; required; default `FALSE`) | Tutorial helper: when TRUE the battle pauses whenever the star map opens. |

## Triggers, positions and counting events

Conditions that look at where ships are, how often they were hit or fired, and what the player has killed or captured.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Is Group In Volume` | condition | retail | `Group Name` (group; required)<br>`Volume Name` (volume; required)<br>`Entire Group` (bool; default `FALSE`) | Level condition: true while any member of the group is inside the volume; with `Entire Group` TRUE, while every member is (an empty group then counts as all inside). Hidden and sinking members count until they are removed. (`Entire Group` is read only here, not by `Enter Volume`.) |
| `Enter Volume` | condition | retail | `Group Name` (group; required)<br>`Volume Name` (volume; required) | Edge condition: true on the pass a ship of the group comes into the volume (from no ship of the group inside to one inside). Its first evaluation only notes whether a ship is inside, so a group already inside then does not count until it has left once. Each condition keeps its own state, and a condition after a false one in the same rule is not evaluated, so its first evaluation is the first pass the rule reaches it. Hidden and sinking ships count until the ship is removed; rocks and other non-ships do not. An unknown volume reads as outside (and logs an error). |
| `Exit Volume` | condition | retail | `Group Name` (group; required)<br>`Volume Name` (volume; required) | Edge condition: true on the pass the group goes from having a ship inside the volume to having none (also when its last ship inside is removed after sinking). Its first evaluation only notes the state, as for `Enter Volume`. |
| `All Units from Group have entered trigger volume Once` | condition | retail | `Group Name` (group; required)<br>`Volume Name` (volume; required)<br>`Player Name` (player; ignored)<br>`Object that have already entered - Size` (number; ignored; default `0`) | True once every living member has been inside the volume at some time (not necessarily together). The extra exported fields are ignored. |
| `Unit from Group enters trigger volume ( Once per Unit )` | condition | retail | `Group Name` (group; required)<br>`Volume Name` (volume; required)<br>`Team Name` (team; required)<br>`Number of objects entered, waiting to report` (number; ignored; default `0`)<br>`Object that have already entered - Size` (number; ignored; default `0`) | Event: each unit counts the first time it is inside; true when at least one new unit has entered since the rule last fired. `Team Name` is read as the team credited, not a filter on the ships (PROVISIONAL). The other exported fields are ignored. |
| `Group to Group Distance` | condition | retail | `GroupA Name` (group; required)<br>`GroupB Name` (group; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Distance` (number; required; default `0`) | Compares the smallest distance between any visible living member of A and of B, in game units, with `Distance`. False if either group has no such member. |
| `Unit is Within any Nebula` | condition | retail | `Unit Name` (group; required) | True while any living member is inside any nebula polygon of the mission. |
| `Group Destroyed` | condition | retail | `Group Name` (group; required) | True once, on the pass the group becomes empty: a ship leaves its groups when the world removes it, after its break-up (a capture or transfer also takes it out). Its first evaluation notes whether the group has any member; a group empty then never fires (a misspelled group never does). |
| `Group has X members` | condition | retail | `Group Name` (group; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`number` (number; required; default `0`) | Compares the number of living members with `number` (the field really is named `number`). |
| `Does Group Contain Unit Name` | condition | retail | `Unit Name` (group; required)<br>`Exists?` (bool; required; default `FALSE`) | `Unit Name` is `Group,Unit`. With `Exists?` TRUE, true while that living unit is owned by that group; with FALSE, true when it is not. |
| `Group/Unit contains no mission essential ships` | condition | retail | `Group Name` (group; required) | True when the owner named has no living primary ship. This is the loss rule for the player's fleet. |
| `Group Under Attack` | condition | retail | `Group Name` (group; required) | True when a member of the group has been hit (any attacker, since its hit count was last reset) and its last gun hit (a bullet or shell, not a blast or ram) was under 2.5 s ago. A ship counts as freshly hit for its first 2.5 s. |
| `Group/Unit Hit at least x Times` | condition | retail | `Group/Unit Name` (group; required)<br>`Number Of Times Hit` (number; required; default `0`) | True when the members' total hit count reaches `Number Of Times Hit` (at least, not more than). Counted until `Reset Hit Count`. |
| `Group/Unit Hit at least x Times by Player ( with eqivalence )` | condition | retail | `Group/Unit Name` (group; required)<br>`Player Name` (player; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Number Of Times Hit` (number; required; default `0`) | Hits on the members by one player, compared with `Number Of Times Hit` using `Equivalence`. The retail name has the typo `eqivalence`; keep it. |
| `Player has hit Group/Unit at least x Times` | condition | retail | `Player Name` (player; required)<br>`Group/Unit Name` (group; required)<br>`Number Of Times Hit` (number; required; default `0`) | True when one member of the group has been hit at least `Number Of Times Hit` times by the player (per member, not summed over the group). False for an unknown player or an empty group. |
| `Reset Hit Count` | action | retail | `Group/Unit Name` (group; required) | Clears the hit counts the hit conditions read. |
| `Group/Unit Fired X Shots` | condition | retail | `Group/Unit Name` (group; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Number Of Rounds Fired` (number; required; default `0`) | Compares the members' total shots fired since the last `Reset Shots Fired Count` with `Number Of Rounds Fired`. |
| `Reset Shots Fired Count` | action | retail | `Group/Unit Name` (group; required) | Zeroes the shot counter of the group's ships. |
| `Group/Unit has >,<,= X damage` | condition | retail | `Group/Unit Name` (group; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Damage Percent` (number; fraction 0..1; required; default `0`) | Compares the group's first ship's damage with `Damage Percent`: 1 - (current over maximum hit points, the sections plus the core). The first ship is the first of the group's listed ids (`groups`), else the lowest world object id. Damage is a fraction 0..1 (0.5 is half), despite the name. `Equal To` is exact. False for an empty group; non-ships are skipped. |
| `Group/Unit Vital Section has >,<,= X damage` | condition | retail | `Group/Unit Name` (group; required)<br>`Vital Section` (text; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Damage Percent` (number; fraction 0..1; required; default `0`) | Vital sections are not modelled: the whole-ship damage of the worst member stands in (PROVISIONAL). `Vital Section` is ignored. |
| `Unit Flag Texture` | condition | retail | `Unit Name` (group; required)<br>`Flag Type` (text; required)<br>`Boolean` (bool; required; default `FALSE`) | With `Boolean` TRUE, true when every member flies the flag texture `Flag Type`; with FALSE, the negation. The group may include ships that left it. |
| `Player Killed A Object` | condition | retail | `Player Name` (player; required)<br>`World Object Type` (one of `Asteroid`, `Ship`; required) | Event per object the player destroyed: `World Object Type` is `Ship` or `Asteroid`. In a repeating rule it fires once per kill. |
| `Player World Object Kill Count` | condition | retail | `Player Name` (player; required)<br>`World Object Type` (one of `Ship`, `Asteroid`, `Island`; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Number Of Kills` (number; required; default `0`) | Compares the player's kills of one object type (`Ship`, `Asteroid` or `Island`, as the battle statistics count them) with `Number Of Kills`. False for an unknown player or type. PROVISIONAL: no shipped map uses it, so the field names and type spellings are this engine's. |
| `Player Vs Player capture count` | condition | retail | `Player Name A` (player; required)<br>`Player Name B` (player; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Number Of Captures` (number; required; default `0`) | Compares the lifeboats the first player picked up from the second with `Number Of Captures` (boarding never counts). False when either player is unknown. |
| `Player has no lifeboats` | condition | retail | `Player Name` (player; required) | True when no lifeboat is owned by the player, or the player is unknown. |

## Groups and ships: spawn, ownership, appearance

Actions that change what a ship is: owner, name, visibility, whether it exists. A group spec is `Group` (a TWT group or an owner) or `Group,Unit` (one named ship).

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Destroy Group/Unit` | action | retail | `Group Name` (group; required) | Kills the group at once (core to 0). |
| `Transfer Group/Unit to Group` | action | retail | `Group/Unit to transfer` (group; required)<br>`Target Group` (group; required) | Hands the ships to the target owner. |
| `Set Group/Unit Owner` | action | retail | `Group/Unit Name` (group; required)<br>`New Owner` (player; required) | Same effect as the transfer action, with a player name. `NO PLAYER` is a retail placeholder for unset. |
| `Set Ship Name` | action | retail | `Group/Unit Name` (group; required)<br>`New Ship Name` (ship_name; required) | `New Ship Name` is an id in `media.json` `ship_names`; an unknown id logs a warning and leaves the name. |
| `Set Ships Flag Texture` | action | retail | `Group Name` (group; required)<br>`Flag Texture` (text; required) | Changes the flag texture of the ships. |
| `Set Ship Banner Type` | action | retail | `Group/Unit Name` (group; required)<br>`Banner Type` (text; required) | Changes the banner type of the ships. |
| `Set Group/Unit Visibility` | action | retail | `Group/Unit Name` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | Hides or shows the ships. Hidden ships do not trigger volume or distance conditions; they still fire, as in the original. |
| `Set Group/Unit Cloak State` | action | retail | `Group Name` (group; required)<br>`Cloak State` (bool; required; default `FALSE`)<br>`AI Can Override` (bool; required; default `FALSE`) | Cloaks or uncloaks. `AI Can Override` lets the computer captain uncloak on its own. |
| `Teleport Group/Unit` | action | retail | `Group/Unit Name` (group; required)<br>`Point Set Name` (point_set; required) | Moves the group to the first position of the point set; the others are ignored. Engine-added on top of retail: the members keep their layout round the point, a ship that would land inside another hull is moved to the nearest free spot, and every ship is left at a full stop (the human's also drops its throttle and course; a computer ship keeps its order). |
| `Set Group/Unit Mission Essential` | action | retail | `Group Name` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | Accepted and ignored: essential ships are the primary ships (see `Group/Unit contains no mission essential ships`). |
| `Set Group/Unit Movable` | action | retail | `Group Name` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | Allows or forbids the ships to move. |
| `SetCollidable` | action | retail | `Group/Unit Name` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | Switches collisions for the ships. |
| `Set Lifeboat Creation State` | action | retail | `Group Name` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | Allows or forbids the ships to release lifeboats when destroyed. |

## Orders, movement and AI

Scripted orders given to computer ships. The human's own course and throttle are left alone by most of these.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Group to follow path` | action | retail | `Group Name` (group; required)<br>`Path Name` (path; required)<br>`Find Closest Point` (bool; required; default `FALSE`)<br>`Follow Mode` (one of `to end`, `loop`, `teleport loop`, `end to end`; required) | Makes the group follow `Path Name`. When the group's first ship belongs to a fleet that keeps formation, only the fleet's leader takes the path and the others follow it in formation. Ships and dragons take it on their waypoint follower, so their border zone clamps every point; whales, rocks and meteor groups on their own movers (whales as `Setup Space Animal Flock` builds their paths). `Follow Mode` is `to end`, `loop`, `teleport loop` or `end to end`; only `loop` loops a ship or dragon, the others differ for whales, rocks and meteor groups. `Find Closest Point` starts at the nearest point instead of the first. |
| `Set Group Throttle Percent` | action | retail | `Group Name` (group; required)<br>`Throttle Percent` (number; fraction 0..1; required; default `0`) | Sets the current throttle (a fraction 0..1 of top speed) of every ship of the group, the human's included, on every map; 0 stops a ship without ending its course. Not a cap (see `Set Max Throttle Percent`): the ship sails on at that share until its captain, its path or the player's next engine order sets another. |
| `Set Max Throttle Percent (Max user settable)` | action | retail | `Group Name` (group; required)<br>`Throttle Percent` (number; fraction 0..1; required; default `0`) | Caps the throttle as a fraction 0..1, also for the human. |
| `Set Ship Top Speed Percentage` | action | retail | `Group Name` (group; required)<br>`Throttle Speed` (number; fraction 0..1; required; default `0`) | Treated as the same cap as the max throttle (PROVISIONAL), fraction 0..1. |
| `GroupA to attack GroupB` | action | retail | `Attack Group` (group; required)<br>`Target Group` (group; required) | Adds the target group to the attackers' orders. |
| `GroupA to Ram GroupB` | action | retail | `Group Name` (group; required)<br>`Group Unit Target` (group; required) | Attack order flown bow-on at emergency speed; contact damage comes from the normal collision rules. |
| `Is Group A attacking Group B` | condition | retail | `GroupA Name` (group; required)<br>`GroupB Name` (group; required) | True when a member of A has B in its orders, or fired at B within the last 6 seconds. |
| `Clear all AI commands` | action | retail | `Group/Unit Name` (group; required) | Drops the ships' scripted orders. The human's own course and throttle stay. |
| `Set Group/Unit Hold Position` | action | retail | `Group/Unit Name` (group; required)<br>`Boolean` (bool; default `TRUE`) | The ship's hold, the same as the right-click menu's Hold, on every map: TRUE stops the ship (its course, order and throttle end) and keeps it where it is, still firing, until FALSE or a move, dock, tow or board order clears it. Ships only: dragons are not held. A missing `Boolean` means TRUE, unlike most boolean fields. |
| `Set Group/Unit AI Stance` | action | retail | `Group/Unit Name` (group; required)<br>`AI Stance` (one of `Stance_Dummy`, `Stance_Neutral`, `Stance_Defensive`, `Stance_Aggressive`, `Stance Persistant`, `Stance Persistent`, `AI STANCE`; required) | Stances: `Stance_Neutral`, `Stance_Defensive`, `Stance_Aggressive`, `Stance Persistant` (sic) and others listed. |
| `Set Group/Unit AI Captain` | action | retail | `Group/Unit Name` (group; required)<br>`AI Stance` (one of `Captain_Human`; required) | Per ship of the group. `Captain_Human` hands the ship to the human: it joins the human's fleet, becomes its primary and is selected (with several ships the last one ends up primary). Other captains are only stored on the ship and keep the stance AI. |
| `Set Group/Unit Warning Shot Mode` | action | retail | `GroupUnit Name` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | Makes the ships fire warning shots. |
| `Set Group/Unit Border Zone` | action | retail | `Group/Unit Name` (group; required)<br>`Polygon Name` (volume; required) | Gives the ships and dragons a border zone, a polygon (a `volume`): every waypoint they are given afterwards, except a script's path (`Group to follow path`), is kept inside it (one beyond it is moved to where the line toward it leaves the zone). Nothing steers one that is already outside back in; see the return-point action. Without a zone the map's world box is the zone. |
| `Clear Group/Unit Border Zone` | action | retail | `Group/Unit Name` (group; required) | Removes the border zone: the map's world box is the zone again. |
| `Set Group/Unit Border Zone Return Point` | action | retail | `Group/Unit Name` (group; required)<br>`Pointset Name` (point_set; required) | The first position of the point set becomes the return point: a ship or dragon outside its border zone is given it instead of any other waypoint, and a dragon past its damage threshold flies to it. |
| `Set Ships Slowdown Factor` | action | retail | `Group Name` (group; required)<br>`Slowdown Factor` (number; required; default `0`) | Does nothing (the original looks the group up and stops there). PROVISIONAL: no shipped map uses it, so the Type spelling and field names are this engine's. |

## Damage and vulnerability

Fractions, not percentages: `0.5` is half. A JSON number is required.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Damage Group/Unit by X percent` | action | retail | `Group Name` (group; required)<br>`Percent` (number; fraction 0..1; required; default `0`) | `Percent` is a fraction 0..1 (1 is 100 percent), not 0..100. Each hull section loses that share of its current hit points through the normal hit routine, so it respects vulnerability and a fraction below 1 does not destroy the core by itself. |
| `Set Group/Unit Vulnerability` | action | retail | `Group Name` (group; required)<br>`Invulnerable Percent` (number; fraction 0..1; required; default `0`) | `Invulnerable Percent` is a fraction 0..1 of incoming damage the ship ignores; 1 is invulnerable. |
| `Dragon - Set AI Stance` | action | retail | `Group/Unit Name` (group; required)<br>`AI Stance` (one of `Stance_Dummy`, `Stance_Neutral`, `Stance_Defensive`, `Stance_Aggressive`, `Stance Persistant`, `Stance Persistent`, `AI STANCE`; required) | Stance for the dragon, same names as the ship stance: Aggressive attacks the nearest hostile ship in sight, Persistent and Neutral only one that targets it (Persistent keeps its path and never breathes), Dummy drops its targets, any other name (Defensive) never picks a target itself. |
| `Dragon - Set Damage Threshold` | action | retail | `Group Name` (group; required)<br>`Damage Threshold` (number; fraction 0..1; required; default `0`) | The fraction of its strength lost (0..1) at which the dragon breaks off and flees to its border-zone return point; redone every think, so raising it re-engages. |

## Docking, towing and boarding

Docking itself is simulated by `docking.rs`; these Types request it or toggle what is allowed.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Dock Ships` | action | retail | `Docking Group` (group; required)<br>`Target to Dock to` (group; required) | Orders the first group to dock with the second. |
| `Group/Unit Docked` | condition | retail | `Dockers Group/Unit Name` (group; required)<br>`Targets Group/Unit Name` (group; required) | True when any docker is docked at any target. |
| `Group/Unit Is Docked` | condition | retail | `Dockers Group/Unit Name` (group; required)<br>`Targets Group/Unit Name` (group; required) | Same as `Group/Unit Docked`. |
| `Set Group/Unit Dockable` | action | retail | `Group Name` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | Allows or forbids docking at the ships. |
| `Set Group/Unit Boardable` | action | retail | `Group Name` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | Allows or forbids boarding the ships. |
| `Toggle Island Repair When Docked` | action | retail | `Group Name` (group; required)<br>`Repair when docked` (bool; required; default `FALSE`) | Island (base) repairs ships docked to it when TRUE. |
| `Set Dock Time` | action | retail | `Docking GroupUnit` (group; required)<br>`Dock Time` (number; required; default `0`) | The ship's dock time, in seconds: its next docking lasts this long, or its repair time if longer, and each docking keeps the longer of the two for later dockings. |
| `Tow Ship` | action | retail | `Docking Group` (group; required)<br>`Target to Tow` (group; required) | Starts a tow: the first group tows the second. |
| `Break Tow` | action | retail | `TowerGroupA` (group; required)<br>`TowerGroupB` (group; required) | Ends a tow between the two groups, whichever one is the tower. |
| `Is Ship In Tow` | condition | retail | `Towing Group` (group; required)<br>`Target to Tow` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | With `Boolean` TRUE, true while a member of the first group tows a member of the second; FALSE negates. |
| `Set Group/Unit Towable` | action | retail | `Group Name` (group; required)<br>`Boolean` (bool; required; default `FALSE`) | Allows or forbids towing the ships. |

## Camera and NIS cutscenes

A cutscene (NIS) is `NIS Start`, camera Types, then `NIS End`. Use the engine-added `OP Wait` between steps to pace it. Camera motion is smoothed by the engine, so the exact feel is PROVISIONAL.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `NIS Start` | action | retail | `All Objects Visible` (bool; ignored; default `FALSE`)<br>`Open NIS bars instantly` (bool; ignored; default `FALSE`) | Begins a cutscene: letterbox bars on, camera under rule control. The exported visibility and instant-bars fields are ignored. |
| `NIS End` | action | retail | none | Ends the cutscene, returns the camera and makes all objects visible again. |
| `NIS Set Camera Path` | action | retail | `Path Name` (path; required)<br>`Jump to start` (bool; ignored; default `FALSE`) | Camera follows `Path Name` (speed default 60 until a speed action). `Jump to start` is ignored. |
| `NIS Set Camera Speed` | action | retail | `Max Velocity` (number; required; default `0`)<br>`Acceleration` (number; ignored; default `0`) | Sets the speed along the camera path. `Acceleration` is ignored. |
| `NIS Set Transition Camera Speed` | action | retail | `Max Velocity` (number; required; default `0`)<br>`Acceleration` (number; ignored; default `0`) | Same arm as `NIS Set Camera Speed`. |
| `NIS Focus camera on Group/Unit` | action | retail | `GroupUnit Name` (group; required) | The camera looks at the unit; clears a point focus and an attached camera. |
| `NIS Focus camera on Point` | action | retail | `Point Set Name` (point_set; required) | The camera looks at the point set. |
| `NIS Attach Camera` | action | retail | `Group/Unit Name` (group; required)<br>`Distance` (number; required; default `0`)<br>`Angle YZ` (number; required; default `0`)<br>`Angle XY` (number; required; default `0`) | Places the camera at `Distance` and the two angles relative to the unit and keeps it there. |
| `NIS Position Camera Relative to Object` | action | retail | `Unit Name` (group; required)<br>`Distance` (number; required; default `0`)<br>`Angle YZ` (number; required; default `0`)<br>`Angle XY` (number; required; default `0`)<br>`Jump to point` (bool; ignored; default `FALSE`) | A fixed offset from the unit, shown like an attached camera (PROVISIONAL). `Jump to point` is ignored. |
| `NIS Focus on Main Ship` | action | retail | none | Focus on the human's flagship. |
| `NIS Zoom` | action | retail | `FOV` (number; required; default `0`)<br>`Speed` (number; required; default `0`) | Field of view (radians, vertical, PROVISIONAL) and how fast it changes per second. |
| `NIS Toggle NIS mode Gun Accuracy` | action | retail | `Use NIS Gun Accuracy` (bool; required; default `FALSE`) | Uses the cutscene gun accuracy while in a NIS. |
| `NIS Toggle All Objects Visibility` | action | retail | `All Objects Visible` (bool; required; default `FALSE`) | Shows or hides every object during a cutscene. |
| `Focus Camera On Group` | action | retail | `GroupUnit Name` (group; required)<br>`Distance` (number; required; default `0`)<br>`Relative Angle` (number; required; default `0`)<br>`Use Transition` (bool; ignored; default `FALSE`) | Orbit camera around a group at a distance and relative angle. `Use Transition` is ignored. |

## Sound, speech, music and HUD

Speech events come from `media.json` `speech` (or the mission's own `opening_speech`).

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Play speech event` | action | retail | `Speech Event Name` (speech_event; required) | Queues a speech event from `media.json` `speech`. Lines play one after another. |
| `Speech Event Played Once` | condition | retail | `Speech Event Name` (speech_event; required) | True after the event has played. |
| `Speech Event Not Played Yet` | condition | retail | `Speech Event Name` (speech_event; required) | True while the event has neither played nor been queued nor is playing. |
| `Play Music Track` | action | retail | `File Name` (text; required)<br>`Crossfade transition` (bool; ignored; default `FALSE`)<br>`Fade In Time ( secs )` (number; required; default `0`)<br>`Fade Out Time ( secs )` (number; required; default `0`)<br>`New Volume ( 0 to 1 )` (number; fraction 0..1; required; default `0`) | Plays `File Name` with fades. Volume is a fraction 0..1. `Crossfade transition` is ignored. |
| `Play Special Effect` | action | retail | `File Name` (text; required)<br>`Play As Dialog` (bool; ignored; default `FALSE`) | Plays a sound file by name. `Play As Dialog` is ignored. |
| `Crew Speech - Toggle On Off` | action | retail | `Crew Speech State State` (bool; required; default `FALSE`) | Turns the crew's spoken warnings on or off (the field name has `State State`, as exported). |
| `Crew Speech - Helm Off Course` | action | retail | none | Triggers the helmsman's off-course line. |
| `Open Crew and Arms Screens` | action | retail | none | Opens the crew and arms screens (tutorial). |
| `Open HUD Texture Overlay` | action | retail | `Texture Base Name` (text; required) | Shows a HUD overlay texture by base name. |
| `Close HUD Texture Overlay` | action | retail | none | Hides it. |
| `Open Weapon Bar` | action | retail | `OpenState` (bool; required; default `FALSE`) | Opens or closes the weapon bar (`OpenState`). |
| `Set Radar Active State` | action | retail | `Radar Active` (bool; required; default `FALSE`) | Turns the radar on or off. |

## Environment, nebula, animals and asteroids

Scenery and hazards. Nebula and current setups are read from the mission's `environment` data.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Setup Space Animal Flock` | action | retail | `Group Name` (group; required)<br>`Path Name` (path; required)<br>`Find Closest Point` (bool; required; default `FALSE`)<br>`Follow Mode` (one of `to end`, `loop`, `teleport loop`, `end to end`; required)<br>`Velocity` (number; required; default `0`) | Gives the flock group a path and a speed. Each whale follows the path moved by its offset from the group's centre; `Find Closest Point` starts them all at the point nearest that centre. `Velocity` (units per second) becomes the throttle: Velocity over the whale's top speed, at most full. Fields are as for `Group to follow path` plus `Velocity`. |
| `Setup Asteroid Belt` | action | retail | `Group Name` (group; required)<br>`Path Name` (path; required)<br>`Find Closest Point` (bool; required; default `FALSE`)<br>`Follow Mode` (one of `to end`, `loop`, `teleport loop`, `end to end`; required)<br>`Velocity Lower m/sec` (number; required; default `0`)<br>`Velocity Upper m/sec` (number; required; default `0`)<br>`Tumble Lower Rads/sec` (number; required; default `0`)<br>`Tumble Upper Rads/sec` (number; required; default `0`) | Turns the group into a moving belt along the path, with a random speed in `Velocity Lower/Upper m/sec` and tumble in `Tumble Lower/Upper Rads/sec`. |
| `Set Group Space Objects velocity` | action | retail | `Group Name` (group; required)<br>`Velocity` (number; required; default `0`) | Changes the speed of a group of moving space objects (rocks, animals). |
| `Set Nebula Fadeout Distance` | action | retail | `Fadeout Distance` (number; required; default `0`) | Distance over which the nebula fades out. |
| `Set Nebula to Lock Objects` | action | retail | `Trap` (bool; required; default `FALSE`) | When TRUE ships cannot leave the nebula (`Trap`). |
| `Set Is In Calyan Abyss` | action | retail | `Boolean Value` (bool; required; default `FALSE`) | Sets a mission-wide "in the Calyan Abyss" state that other engine systems read. PROVISIONAL: what exactly changes is not described here. |
| `Create/Release Event Effect` | action | retail | `Point Set` (point_set; required)<br>`Effect Name` (text; required)<br>`Boolean State` (bool; required; default `FALSE`) | Creates or releases a named effect at a point set. `Effect Name` is a free text that must match an engine effect. |
| `Mission 9 - Do Dark Matter Explosion` | action | retail | `Affected Area` (volume; required) | Mission 9 only: the dark-matter blast in the area. |
| `Mission 9 - Teleport Longboat` | action | retail | `Longboat Group Name` (group; required) | Mission 9 only: moves the longboat group. |
| `Mission 9 - If Mortar explodes within Area` | condition | retail | `Volume Name` (volume; required) | Mission 9 only: true after a mortar burst inside the volume, and stays true afterwards. |

## Fleets, alliances and formations

Player names are the owners listed in `players`; a leading `Player0 Group` always means the human player.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Set FleetFormation Type` | action | retail | `Player Name` (player; required)<br>`Formation Type` (one of `None`, `Custom`, `LineAbreast`, `EchelonRight`, `EchelonLeft`, `Column`, `Diamond`, `Convoy`; required)<br>`Hold Formation` (bool; required; default `FALSE`) | Sets the fleet's formation (None, Custom, LineAbreast, EchelonRight, EchelonLeft, Column, Diamond, Convoy) and whether it is held. |
| `Set Fleet Hold Formation` | action | retail | `Player Name` (player; required)<br>`Hold Formation` (bool; required; default `FALSE`) | Only changes whether the formation is held. |
| `Set Fleet Primary Ship` | action | retail | `Group/Unit Name` (group; required) | Makes the unit the fleet's primary ship. |
| `Set Fleet Hold Fire` | action | retail | `PLAYER FLEET` (player; required)<br>`HOLD FIRE` (bool; required; default `FALSE`) | Fleet holds or releases fire. |
| `Set alliance between PlayerA and PlayerB to TRUE/FALSE` | action | retail | `PLAYER A` (player; required)<br>`PLAYER B` (player; required)<br>`SET ALLIANCE TO` (bool; required; default `FALSE`) | TRUE allies the two players, FALSE makes them hostile (both directions). |
| `Set Group Formation` | action | retail | `Group Name` (group; required) | Does nothing (the original's editor lists it as an obsolete action); use `Set FleetFormation Type`. PROVISIONAL: no shipped map uses it, so the Type spelling and field names are this engine's. |

## Teams and the end of a battle

Teams, team points and the end of a battle. End rules are ordinary rules of a map's script, on every map (a mission's `mission.json` or a skirmish map's `script.json`): a rule whose conditions hold names the winners (`Team X Wins`, `Remaining Team Wins`, `Goto Next Level`) and `End Game` ends the battle with its messages. The battle is decided on the next once-a-second pass; the first rule to speak in a step decides.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `Team Member Enters Volume` | condition | retail | `Team Name` (team; required)<br>`Volume Name` (volume; required) | Edge condition, as `Enter Volume`, over every ship of every player of the team: true on the pass one comes into the volume. No visibility or alive test. |
| `Team has captured a ship from Group/Unit` | condition | retail | `Team Name` (team; required)<br>`Group/Unit` (group; required)<br>`Number Of Captures` (number; required; default `0`) | Event quota: true when more than `Number Of Captures` of the group's ships were captured by the team since the rule last fired. So 0 means "at least one". |
| `Team has destroyed a ship from Group/Unit` | condition | retail | `Team Name` (team; required)<br>`Group/Unit` (group; required)<br>`Number Of Ships Destroyed` (number; required; default `0`) | Event quota like the capture one: more than `Number Of Ships Destroyed`. |
| `Team has X points` | condition | retail | `Team Name` (team; required)<br>`Points` (number; required; default `0`) | True once the team's points, the sum of its players' scores, reach `Points` (at least). |
| `Grant Team X Points` | action | retail | `Team Name` (team; required)<br>`Points` (number; required; default `0`) | Shares the points equally over the team's players (points / number of players, not rounded) and adds each share to that player's score. An unknown team gets nothing. |
| `Team With Most Points Wins` | action | retail | none | Walks every player with the best score so far starting at 0: a higher score restarts the list with that player's team, an equal one adds its team again, a lower one is skipped. With exactly one entry that team wins (pair it with `End Game`); otherwise the winner is left as it was, so two players of one team tied on top, or everyone at 0, decide nothing. PROVISIONAL: no shipped map uses it, so the Type spelling is this engine's. |
| `Setup Team Objective` | action | retail | `Team Name` (team; required)<br>`Objective Point` (point; required)<br>`Objective Task` (task) | For the battle's human players of the team only (other teams' players are not touched): sets the objective point the star map rings (`NO OBJECTIVE POINT` clears it, any other unknown name leaves it) and adds the task's text to the team's objectives. The winner is decided by the map's end rules, not by this. |
| `Team X Wins` | action | retail | `Team Name` (team) | The team's players win, those with no ships left included (no team: the survivors, as `Remaining Team Wins`). Pair it with `End Game` in the same rule. |
| `Remaining Team Wins` | action | retail | none | The players with ships afloat win when they all fight together (allied, or on one team), with every player allied with one of them; survivors hostile to each other, or none, give no winner. |
| `No Human Controlled Ships Remain` | condition | retail | none | No ship of a human player is afloat (lifeboats do not count). |
| `No Team Has Ships` | condition | retail | none | No player's ship is afloat. |
| `Skirmish Game Complete` | condition | retail | none | Every two players with ships afloat fight together (allied, or on one team), or no human player has a ship. A battle with one player only never completes. |
| `Team Game Complete` | condition | retail | none | Exactly one team (allied teams count as one) still has ships afloat. A battle with one player only never completes. |
| `Team X has no ships` | condition | retail | `Team Name` (team; required) | No player of the team has a ship afloat; a team the map does not list has none, so it holds. |

## State-init setup actions

Retail missions place their world with these actions at load time. Most of them are applied while the mission spawns (`campaign.rs`, `environment.rs`) rather than when a rule fires. A hand-written mission normally puts ships, nebulae and currents in `ships` and `environment` instead.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `*State Init* Setup Ship` | action | retail | `World Object ID` (number; required; default `0`)<br>`Ship Name` (text)<br>`Ship Path` (path)<br>`Follow Mode` (one of `to end`, `loop`, `teleport loop`, `end to end`)<br>`AI Stance` (one of `Stance_Dummy`, `Stance_Neutral`, `Stance_Defensive`, `Stance_Aggressive`, `Stance Persistant`, `Stance Persistent`, `AI STANCE`)<br>`Player/Owner` (player)<br>`Primary Ship` (bool; default `FALSE`)<br>`Crew Skill Level` (text)<br>`Boardable` (bool; default `FALSE`)<br>`Localized Ship Name` (text) | Placement-time AI stance and path of the ship with `World Object ID`. The name, owner, primary and boardable fields are applied at spawn, not here. |
| `*State Init* Setup Island` | action | retail | `World Object ID` (number; required; default `0`)<br>`Combat Strength` (number; default `0`)<br>`Player/Owner` (player)<br>`Gunnery Level` (one of `CREW SKILL LEVEL`, `Green`, `Average`, `Elite`)<br>`AI Stance` (one of `Stance_Dummy`, `Stance_Neutral`, `Stance_Defensive`, `Stance_Aggressive`, `Stance Persistant`, `Stance Persistent`, `AI STANCE`) | Applied at spawn (owner, combat strength); the action itself does nothing when a rule runs it. |
| `*State Init* Setup Nebula` | action | retail | `World Object ID` (number; ignored; default `0`)<br>`New Nebula Name` (text)<br>`Polygon Name` (volume)<br>`Lightning On/Off` (bool; default `FALSE`)<br>`Lightning Blast Recharge Time` (number; default `0`)<br>`Meteors On/Off` (bool; default `FALSE`)<br>`Meteor Strike Recharge Time` (number; default `0`)<br>`Nebula Cloud Effect Name` (text)<br>`Solar Storm Effect Name` (text)<br>`Meteor Shower Effect Name` (text)<br>`Nebula Cloud Point Set Name` (point_set)<br>`Solar Storm Point Set Name` (point_set)<br>`Meteor Shower Point Set Name` (point_set)<br>`Rotational Winds On/Off` (bool; default `FALSE`)<br>`Wind Magnitude` (number; default `0`)<br>`Nebula Cloud Energy Drain On/Off` (bool; default `FALSE`)<br>`Nebula Occlusion On/Off` (bool; default `FALSE`)<br>`Solar Storm Wind Damage Frequency` (number; default `0`)<br>`Ambient sound max distance` (number; default `0`) | Applied at spawn by the environment code; running the action does nothing. Read PROVISIONAL for the weather fields' units. |
| `*State Init* Setup Etherium Current` | action | retail | `World Object ID` (number; ignored; default `0`)<br>`Etherium Name` (text; ignored)<br>`Etherium Path` (path; required; a broken reference is only a warning) | Adds a current along `Etherium Path`. A path the mission does not have only logs a debug message (a retail mission has such a break). |

## Engine-added OP types

Not in the retail game. Every name starts with `OP `. See `docs/modding.md`, "Mission rule extensions", for sequences, rule activation, self-completing tasks, ship orders, the new conditions and the campaign counters.

| Type | Kind | Origin | Fields | What it does |
|---|---|---|---|---|
| `OP Any Of` | condition | engine | `Conditions` (condition_list; required; default `[]`) | True if any condition in `Conditions` is true; an empty list is false. Every member is evaluated. |
| `OP Not` | condition | engine | `Condition` (condition; required) | Inverts the inner condition's answer of this frame. Not an "is not inside" test for edge conditions: use a level condition. |
| `OP Counter Condition` | condition | engine | `Counter Name` (counter; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Value` (number; required; default `0`) | Compares a counter (0 when never set) with `Value`. |
| `OP Set Counter` | action | engine | `Counter Name` (counter; required)<br>`Value` (number; required; default `0`) | Sets a counter to `Value`. |
| `OP Add To Counter` | action | engine | `Counter Name` (counter; required)<br>`Value` (number; required; default `0`) | Adds `Value` (may be negative) to a counter. |
| `OP Wait` | action | engine | `Seconds` (number; required; default `0`) | Pauses the rest of this rule's action list for `Seconds`. Outside a rule's action list it does nothing. |
| `OP Wait Until Speech Done` | action | engine | `Speech Event Name` (speech_event) | Pauses until the speech event is neither queued nor playing; an empty name waits for all speech. Put it after the `Play speech event` it waits for. |
| `OP Set Rule Active` | action | engine | `Rule Name` (rule; required)<br>`Boolean` (bool; required; default `FALSE`) | Activates or deactivates every rule of that name. A deactivated rule stops a sequence that is waiting. |
| `OP Board Ship` | action | engine | `Group Name` (group; required)<br>`Target Group` (group; required) | Each ship of `Group Name` boards the nearest live ship of `Target Group`, by the order a player gives: it sails into harpoon range, fires its harpoon, and once the hook holds the boarding fight starts, with the same odds, winch and capture as a player's (a capture changes the owner, so the capture conditions count it). Needs a live harpoon on the boarder, a target that is hostile to it and `Set Group/Unit Boardable` TRUE; without a harpoon, or against a friend, nothing happens (the log says so). A ship that loses the grapple, whose target is destroyed or stops being an enemy, or that is itself abandoned, drops the order. Ships of a base or island are not targets. |
| `OP Abandon Ship` | action | engine | `Group Name` (group; required) | The crews of the group's ships leave in their lifeboats as on a death by damage (the same boats, drift and pickup; they need `Set Lifeboat Creation State` TRUE on the ship and a class that carries boats). The hull stays afloat and counts as alive: it cannot move or fire (its throttle cap is held at 0, it takes no orders, no gun shoots, a beam that was on stops), it collects no lifeboat, and it can still be boarded and towed. Nothing undoes it. A destroyed or already abandoned ship is skipped. PROVISIONAL: the boarding crew strength is not reduced. |
| `OP Teleport` | action | engine | `Group/Unit Name` (group; required)<br>`Point Set Name` (point_set; required)<br>`Point Index` (number; default `0`)<br>`Heading` (number) | Like `Teleport Group/Unit`, which stays as it is, but it takes the point `Point Index` of the set (0 is the first, the default; an index that is negative, not whole or past the end moves nothing and warns), the members keep their positions relative to each other (the group's centre goes to the point) instead of stacking, and their speed is cleared (and any push from a collision or a current). With `Heading` (degrees, game axes: a compass bearing, 0 toward +y up the map, 90 toward +x; same as the clockwise-from-north of `map.json` `rot`) every ship takes that heading and the layout turns with the group's first ship; without it ships keep their headings. Waypoints are cleared as in the retail action; the engine order and any follow or attack order stay. |
| `OP Spawn Ship` | action | engine | `Ship Type` (text; required)<br>`Player/Owner` (player; required)<br>`Point Set Name` (point_set; required)<br>`Point Index` (number; default `0`)<br>`Heading` (number)<br>`Unit Name` (text) | Places a new ship of the library class `Ship Type` (a `Ship_` class, as a map names it) at the point `Point Index` of the set (0, the first, by default; an index that is negative, not whole or past the end places nothing and warns), for the player `Player/Owner`: it fights for that player's side and joins that player's fleet, with the guns, hit points and crew a map's ship of that class and owner has (a computer player's crew factor for any owner but the human's). `Heading` is a compass bearing in degrees as in `OP Teleport` (default 0, up the map). `Unit Name` is its name for the rules (`Group,Unit`); without one it is `Spawned N`. It has no orders: its captain AI picks targets as any ship of its player does. It is not a member of any group until the action has run, so later actions of the same rule do not see it; it has no world object id. An unknown class places nothing (the log says so). It stands where it is put, even inside another hull. Reinforcements no longer need hidden ships placed up front. |
| `OP Follow Group` | action | engine | `Group Name` (group; required)<br>`Target Group` (group; required)<br>`Station` (one of `Astern`, `Ahead`, `Abeam Starboard`, `Abeam Port`; required)<br>`Distance` (number; range 0..100000; required; default `0`) | The ships of `Group Name` keep station on a ship of `Target Group`: `Station` `Astern`, `Ahead`, `Abeam Starboard` or `Abeam Port`, `Distance` units from the leader's centre, in the leader's frame. They pick the nearest ship of the group once and keep that one until it is gone; they sail at the leader's speed when in station, and still fire at their targets. Ships with the same station and distance line up one behind the other; a ship is not told to follow its own group. Ends with `Clear all AI commands`, `Group to follow path`, an attack or ram order or `Set Group/Unit Hold Position`. Campaign missions only: a skirmish script stores the order but the skirmish captain AI does not read it. The human's own ship never follows. PROVISIONAL: station is the leader's position plus the offset, with no lead for its turns. |
| `OP Group Is Cloaked` | condition | engine | `Group Name` (group; required)<br>`Boolean` (bool; default `TRUE`) | Holds when every live member of the group is fully cloaked (`Boolean` TRUE, the default) or none is (FALSE). A ship that is cloaking or decloaking is not cloaked. A group with no live member holds neither way. |
| `OP Group Speed` | condition | engine | `Group Name` (group; required)<br>`Which` (one of `Fastest`, `Slowest`; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Speed` (number; required; default `0`) | Compares the speed of the fastest (`Which` `Fastest`) or the slowest live ship of the group with `Speed`, in units per second, along its heading (not the push of a current or a collision). Only ships have a speed: a group of rocks or islands never holds. `Which` `Fastest` with `Less Than` is "every ship is slower than", which is what "stopped alongside" needs. |
| `OP Task State` | condition | engine | `Objective Task` (task; required)<br>`State` (one of `Active`, `Complete`, `Failed`; required) | Holds while the named objective task is `Active` (shown and neither complete nor failed), `Complete` or `Failed`, however the state was set (a rule, or `complete_when` / `fail_when`). A task the mission does not have is in no state. |
| `OP Place Mines` | action | engine | `Point Set Name` (point_set; required)<br>`Bullet` (text; default `Bullet_StarMine_Med`)<br>`Player/Owner` (player) | Lays a mine of `Bullet` (default `Bullet_StarMine_Med`) at every point of the point set now, of the same kind a map places before the battle. With `Player/Owner` the mines fight for that player's side (hostile to the human's side when that player is), without it they are hostile to every ship. In a mission a mine answers to an explicit group only, never to its owner's name. An unknown bullet lays none (the log says so). |
| `OP Etherium Current` | action | engine | `Etherium Path` (path; required)<br>`Strength` (number; range 0..1000)<br>`Width` (number; range 0..100000)<br>`Boolean` (bool) | Sets up or changes the etherium current that flows along the mission path. A current is found by its path name (also one the retail `*State Init* Setup Etherium Current` made); if none runs there it is made. `Strength` multiplies the retail push (default 1; the push is a force divided by the ship's mass, so it moves a light ship much more than a heavy one), `Width` is the lane's full width (default 120), `Boolean` FALSE switches the push and the ribbon off and TRUE on again. A setting left out stays as it is. |
| `OP Set Campaign Counter` | action | engine | `Counter Name` (campaign_counter; required)<br>`Value` (number; required; default `0`) | Sets a campaign counter: a number that, unlike `OP Set Counter`, the next mission of the same mod campaign starts with if this one is won. Kept in memory for the session only (not saved to disk). |
| `OP Add To Campaign Counter` | action | engine | `Counter Name` (campaign_counter; required)<br>`Value` (number; required; default `0`) | Adds `Value` (may be negative) to a campaign counter, as `OP Add To Counter` does to a mission counter. |
| `OP Campaign Counter Condition` | condition | engine | `Counter Name` (campaign_counter; required)<br>`Equivalence` (one of `Greater Than`, `Less Than`, `Equal To`; required)<br>`Value` (number; required; default `0`) | Compares a campaign counter with `Value`; one that nobody set reads 0. The checker does not insist that it is set in this mission: an earlier mission may have set it. |
| `OP Fade` | action | engine | `Seconds` (number; range 0..600; required; default `0`) | Fades the picture to black and back over `Seconds` in all (half going to black, half coming back; the whole screen is black at the middle, which is the moment to teleport or switch the scene). Presentation only: nothing in the simulation reads it, and a new fade replaces one that is running. The speech banner, subtitles and end text stay readable above the cover. The mission clock drives it, so it stops while the game is paused. Campaign missions only: a skirmish has no mission screen to draw it. |
<!-- generated:end -->
