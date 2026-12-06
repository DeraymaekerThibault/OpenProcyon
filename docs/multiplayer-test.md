# Testing a network match on two machines

A one-page checklist for the first test of #369 phase 4: phase 0 (does a recording replay the same on the other machine?), then a
LAN match. Commands are for PowerShell, run from the root of the checkout on each machine. `M1` is the host, `M2` joins.

Windows and Linux machines play each other (the simulation's maths is portable since #745); both need the same CPU architecture
(x86_64). On Linux run the same commands in a POSIX shell: `game/target/fast/openprocyon`, environment variables as
`PROCYON_REPORT=90 ...` before the command, and open the host's port in its firewall if it has one (Fedora:
`sudo firewall-cmd --add-port=7777/tcp --add-port=47624/udp`, until the next reboot).

## Before you start (both machines)

- **The same build.** Both on the same commit (`git rev-parse HEAD` prints the same hash), built with
  `cargo build --profile fast --manifest-path game/Cargo.toml`. Between two machines with the same OS, copying the built program
  (`game\target\fast\openprocyon`) is fine too: it is our own program, not game data. `game\target\fast\openprocyon --version` must print the same.
  The handshake checks it: a build of another commit is refused as Different Versions (#750 N). A release download (built for a
  pushed `v*` tag, `PROCYON_RELEASE` in `game/build.rs`) carries its version alone, so two players of one release always match
  (#833 phase D); a development build never matches a release, nor does a build from a source archive without git, which says `<version>-source`. The game list hides games of another version or protocol; its
  "Show all" button shows them greyed, with what differs when one is picked.
- **Each machine its own import** of its own copy of the game (`make assets ...`, or `python -m tools.import_assets --game <install>`).
  Never copy `assets\` from one machine to the other.
- **The same gameplay data.** Mods that change only looks (`remaster`, `faction-colors`, a sky, sounds) may differ between the
  machines; mods that change ships, weapons, maps or other simulation data must be the same on both. The host compares what each
  machine's simulation loaded, item by item (`commands/net/digest.rs`), not the list of mods.
- The lobby used below: `$lobby = "map=border_dispute;points=1000;limit=10;slots=human,human,2*computer"` (two human slots, 0 and 1).
- Set `$game = "game\target\fast\openprocyon"` in each PowerShell window.

## Phase 0: the same battle on both machines (no network)

1. On M1, record a scripted battle (it quits after 90 game seconds):
   ```powershell
   $env:PROCYON_REPORT = "90"; $env:PROCYON_COMMANDS = "local\p0.jsonl"; $env:PROCYON_TRACE = "local\p0_m1.csv"
   & $game --lobby $lobby --seed 1 --fixed-step --script commands *> local\p0_m1.log
   ```
2. Copy `local\p0.jsonl` to M2's `local\` (it holds ids and numbers only, no game data).
3. On M2, replay it:
   ```powershell
   $env:PROCYON_REPORT = "90"; $env:PROCYON_TRACE = "local\p0_m2.csv"; Remove-Item Env:PROCYON_COMMANDS -ErrorAction Ignore
   & $game --replay local\p0.jsonl --seed 1 *> local\p0_m2.log
   ```
4. Copy `local\p0_m2.csv` (and `p0_m2.shells.csv`) back to M1 and run `python tools\tracediff.py local\p0_m1.csv local\p0_m2.csv`.

**Pass:** the replay's log has no `desync at tick`, and `tracediff` prints `same` for both files. **Fail:** `desync at tick N` in
`p0_m2.log` (M2 also wrote `local\p0.jsonl.desync-N.csv`), or `tracediff` names the first differing row: attach the logs, the
CSVs and `p0.jsonl` to #369. A phase 0 failure means a network match will desync too; the match below is still worth a try.

## The LAN match

1. On M1, find its address: `ipconfig` (the IPv4 address of the LAN adapter, e.g. `192.168.1.20`).
2. Clear the variables from phase 0 in both windows: `Remove-Item Env:PROCYON_* -ErrorAction Ignore`.
   Optionally record each side, so a desync can be replayed later: `$env:PROCYON_COMMANDS = "local\match_m1.jsonl"` (`_m2` on M2).
3. On M1 (host, slot 0):
   ```powershell
   & $game --host 7777 --lobby $lobby --as-player 0 *> local\match_m1.log
   ```
   The first time, Windows asks whether OpenProcyon may use the network: allow **private networks**. If it never asks and M2
   cannot connect, allow TCP port 7777 inbound in Windows Defender Firewall.
4. On M2 (slot 1), within a minute:
   ```powershell
   & $game --join 192.168.1.20:7777 --as-player 1 *> local\match_m2.log
   ```
   M2 needs no `--lobby` and no `--seed`: M1 opens a network lobby filled in from `$lobby`, M2 joins it on row 1 (`--as-player 1`)
   and says it is ready, and M1 launches by itself once every human row is held and ready. The launch sends M2 the rows and the
   seed (`network: the host launched the match (seed N)` in its log); each machine loads the battle, and tick 0 waits until both
   have (`network: Bob has loaded` in M1's log).
5. Play: each player commands their own fleet. There is no pause and no speed control in a match. Quit from the in-game menu or
   by closing the window.

For a match that plays itself and ends on its own, add `--fixed-step --script commands` on both (and `--seed 1` on M1) and set
`$env:PROCYON_REPORT = "90"` first: each log then ends with one `battle report {...}` line.

**Pass:** both logs say `the match starts` (M1: `network: every player has loaded; the match starts`; M2: `network: the host starts
the match`), the battle plays on both screens alike, and there is no `desync at tick` in either log. With the scripted variant, the two
`battle report` lines are equal apart from `frame_ms` and `entities`.

**The lobby by hand (#750 phase 2):** a host started without `--lobby` opens an empty network lobby on its map.
```powershell
& $game --host 7777 --map border_dispute --name Ann *> local\lobby_m1.log
```
```powershell
& $game --join 192.168.1.20:7777 --name Bob *> local\lobby_m2.log
```
Without `--map` the host picks the map on Create Skirmish and presses Next. M2 opens on the lobby: both lobby screens show Bob
on the first Open row, and M1's log says `network: Bob joined the lobby on row 1`. Closing M2 frees the row again. A machine the
host refuses prints why and exits with code 2. Bob assembles a fleet and presses I'm Ready (or start M2 with `--as-player 1`, which asks
to be ready as soon as its row may be); M1 presses I'm Ready too, and its Launch then starts the match on both machines. Launch does nothing until every player is ready; a machine that tries to join after it is told the game started.

**From the menus (#750 phase 4 I):** start the game normally on both machines. M1: Multiplayer, Create, pick a map (an open map:
a historical map's other rows start as computers, so nobody can join until the host opens one), type a game name, Next: M1 hosts on
TCP port 7777 and opens its lobby. M2: Multiplayer; the game appears in the list within ten seconds (Refresh asks at once) with
its status; pick it and press Join (or double-click it). Type your name in the box on the left of the game list first; it is
kept for next time. If M1's game never shows (a virtual LAN), type M1's address in the Address box and press Enter. A refusal,
or M1 leaving, brings M2 back to the game list with why.

**The lobby screens (#750 phase 4 J):** M1 sees the Host Game Lobby (Launch Game, Abort Game), M2 the Join Game Lobby (no Launch,
Quit). Each can change only what the rules let it: M2 its own fleet type (free-for-all maps) and fleet; M1 every team and, from the
name cell's arrow, opens, closes or fills the other rows, or kicks M2. Under the player list the lobby notes who joined or left,
"The host has changed your team", and why I'm Ready was refused; the gold line under it says what the lobby waits for (on M1 why
Launch is grey). I'm Ready greys once pressed and the player's name turns gold. The information panel shows the map, the game name,
the open map's limits and the gameplay mods. After Launch each machine shows Waiting For Players over its loaded battle until every
machine has loaded (usually a moment; a slow machine shows as Loading). Two processes on one machine play this route by themselves:
`--script net-play-host` on M1 and `--script net-play-join` on M2 (both started from the main menu; they need the same mods).

**When it fails (#750 phase 4 K):** a refusal shows the original's dialog on M2 (Different Versions, Game Started, Game Full, Bad
Game Data, or Connection Lost Kicked), with why under it (Bad Game Data lists each item that differs); a host that cannot be
reached, or that leaves, shows Connection Lost; hosting without a network shows No LAN Connection. In a battle started from the
menus, the host leaving or a desync shows Connection Lost over the battle (not once the battle has ended). A machine that falls
silent for 30 s without closing its connection (its network or power gone) counts as having left (#750 N).

**A player who leaves the battle (#750 phase 5 L):** when M2 quits mid-battle, M1 shows "Connection lost with <name>." and the
computer captains M2's fleet from then on, on every machine still playing; the battle goes on. `python3 -m tools.battle_check
net_leave` plays three machines on one computer, one of which quits a third of the way in, and checks the other two agree. OK goes back to the game list.
From the command line the program still exits with codes 2 and 4 instead.

**Finding the game (#750 phase 3):** while M1's lobby is open, M2 can list the games on the network instead of typing an address:
```powershell
& $game --find-games
```
It listens for 3 seconds, prints each game (name, map, type, players, victory points and fleet size, whether this machine can join
it, and the address to give `--join`) and quits. The status says `Open to join`, `Different version`, `Map not installed`,
`Needs mod "<name>" <version>` (the host plays with a gameplay mod this machine lacks) or `Game data differs`. Hosts answer on UDP
port 47624: if M1's game is missing from the list, allow that port inbound on M1 as well (or use the address directly; a virtual LAN
often does not carry broadcasts). Only one host per machine answers the list (the others log that the port is taken).

**Through a relay, over the internet (#833 phase A):** nobody opens a port; both machines connect out to a relay server
(`relay/`, `relay/README.md`). Give both the relay's address with `--relay`, or type it in the Relay row of Options > Display Options (saved as `"relay"` in `settings.json` in
the user folder). A release download uses the project's relay unless the player sets another: its `release.json` beside the program
names it (#833 phase D); an empty Relay keeps the game on the local network, contacting no relay. A development build has no
`release.json`, so it contacts no relay unless one is given. M1 hosts as usual and its log prints the game code:
```powershell
& $game --host 7777 --relay relay.example.org:47625 --map border_dispute --name Alice *> local\relay_m1.log
Select-String "game code" local\relay_m1.log
```
M2 joins by that code instead of an address:
```powershell
& $game --join-code K7QXM --relay relay.example.org:47625 --name Bob *> local\relay_m2.log
```
The lobby's notices also show the code. If M1 cannot reach the relay it hosts a LAN game on its port instead and says so in its log
(`hosting a game on the local network instead`). M2's refusals: `no game with code ...` (mistyped, or the host left or launched),
`the host did not answer`, `the host left before letting this machine in`, `too many join attempts from this address` (wait a minute),
`... update the game` (another relay protocol version). On one computer: `python3 -m tools.battle_check net_relay` starts a local relay
and plays a match through it.

**From the menus, through a relay (#833 phase B):** with a relay set, Create Network Game has a toggle where the original had Friends
Only, captioned *Players find it*: *On the internet* (the default; the game shows in every player's game list), *By game code only*
(a private game) or *On the local network* (as without a relay). The lobby shows the game code under Launch with a **Copy** button. On M2 the game list
shows local and internet games together (the **Net** column says Local or Internet); pick the game and Join, or type (or paste with
Ctrl+V) the code into the **Game code** box under the player name and press Join. The box fills itself when the clipboard holds a code
as M2's game list opens or its window comes back to the front. If the relay cannot be reached, the list says *Internet games
unavailable* and still shows LAN games; hosting an internet game then falls back to the local network and the lobby says so.
`python3 -m tools.battle_check net_menu_relay` plays all of this from the menus on one computer.

**Reports (#833 phase C):** when a match from the menus ends badly (a desync, a lost connection) and a relay is set, a panel above
Connection Lost offers to send a report of the match to the relay: **Send Report**, **View** (the report in a text viewer, as it
would be sent), **What Is Kept** (`docs/relay-data.md`). After a crash, the main menu offers one of that run the same way, with
**No Thanks**. Nothing is sent without a click. The relay must have `report_dir` set (`docs/relay-server.md`); without it the panel
says the relay does not take reports. `python3 -m tools.battle_check net_report_desync` forces a desync between two machines and
checks that the relay keeps one report of each.

**Invite links (#833 phase B):** `openprocyon://join/K7QXM` opens the game on the game list, joining that game (the relay comes
from `settings.json`; a link takes no other argument). On Windows a plain start of the game registers the link scheme for the
current user (`HKEY_CURRENT_USER\Software\Classes\openprocyon`, no administrator rights; the log says so) unless another
existing install of the game holds it; a release build takes it over from a development build. Try it from a Run box
(Win+R) or a browser's address bar: `openprocyon://join/K7QXM`. Elsewhere links are not registered yet: paste the code.

**Failures, and what they say:**

| On screen / in the log | Meaning | What to do |
|---|---|---|
| M2: `cannot reach the host at ...` (after a minute) | wrong address, firewall, M1 not running | check the IP, the firewall prompt, start M1 first |
| M2: `the host refused this machine:` and a list (exit code 2) | builds, seed, lobby or simulation data differ | fix what the list names: same commit; each data line names the item (`ship <id>`, `gun <id>`, `map <id>`, a table) and the mod, or the base import, behind each side's value: switch on the same gameplay mods, at the same version; when the last line says to re-import, the imports themselves differ. The joining machine gets 20 lines and a count; the host's log has them all |
| Both: `desync at tick N` (exit code 3) | the battles parted ways | attach both logs and both `desync-N-p0.csv` / `desync-N-p1.csv` (or `*.jsonl.desync-N.csv` when recording) and the recordings |
| `the match ends at tick N: player K left (...)` (exit code 4) | the other machine quit, crashed or lost the connection | the reason in brackets says which; attach both logs |
| One side stops with `lock-step: tick N waits for a turn` and never moves on | a hang | attach both logs |

What to attach to #369: the `local\*.log` files, `desync-*.csv`, the `.jsonl` recordings and traces. They hold ids, numbers and
your folder names only; never attach anything from `assets\` or a game installation.
