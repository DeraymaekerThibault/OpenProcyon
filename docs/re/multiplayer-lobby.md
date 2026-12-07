# Multiplayer: finding, hosting and joining a game (original)

How the original gets players from the main menu into a networked battle and back: the screens, what each button does, the
lobby rules, why a join is refused, and what happens when a machine leaves. Sources: `Screens/*.tst` layouts and the original's
behaviour, in our own words. Issue #750 (part of #369 phase 4).

**Status: read, not measured.** Every rule below was read from the original but none has been seen in a running networked game.
Treat it all as PROVISIONAL until a two-machine run checks it. Points marked *(inferred)* are meanings guessed from use.

## Screens and flow

| Screen (file) | Reached from | Buttons → where they go |
|---|---|---|
| Multiplayer choice (`Multiplayer Lan Internet Screen`) | Main menu, Multiplayer | **Local Area Network** → game list (LAN), or *No LAN Connection* if the machine has no LAN connection. **Internet** → game list (Internet), or *No Internet Connection*, or *Matching Server* when the matching server's host name does not resolve. **Cancel** → main menu |
| Game list (`Multiplayer Lan Screen` on LAN, `Multiplayer Screen` on Internet; same layout) | the choice screen; every lobby exit; every connection error | **Create** → Create Network Game. **Join** (enabled only with a game selected) → Join Game Lobby, or a Connection Failed screen. **Refresh** → query again now. **Cancel** → the choice screen |
| Create Network Game (`Create Network Game Screen`) | Create | **Back arrow** → game list. **Next arrow** → start hosting → Host Game Lobby; if hosting fails, *No LAN Connection* (LAN) or *No Internet Connection* (Internet) |
| Host Game Lobby (`Host Game Lobby`) | Create Network Game | **Launch Game** → Waiting For Players → battle. **Abort Game** → game list. **Assemble Fleet**, **I'm Ready**, **Map Info**, chat |
| Join Game Lobby (`Join Game Lobby`) | Join | **Quit** → game list. **Assemble Fleet**, **I'm Ready**, **Map Info**, chat. No Launch button |
| Waiting For Players (`Waiting For Players Screen`) | Launch Game | a list of the players and a loading bar; one row per connected player, coloured by whether that machine has finished loading *(inferred)* |
| Error dialogs: No LAN, No Internet, Matching Server | the choice screen, Create | **Back/OK** → the choice screen |
| Connection Failed / Lost dialogs | Join, or a dropped session | **OK** → leaves the battle if one is loaded, then the game list |
| Multiplayer Stats (`Multiplayer Stats Screen`, `scoring-saves.md`) | end of battle | **Next** → main menu |

- The two lobbies share the Skirmish Game Lobby's layout (`skirmish-setup.md`), with a taller player list (the list area starts
  higher, at y 78 instead of 155) and a chat box under it: a scrolling list and a one-line entry. The skirmish lobby has no chat
  entry.
- The game list screens also carry an online chat and an online friends list (lower half). Both belong to the online service
  and are left out (below).
- There is no way back from a battle to its lobby: after the stats (or straight away, see *After the battle*) the game returns to
  the main menu.

## Finding a game

- **LAN:** the game list machine broadcasts a query every **10 s**; Refresh, and switching between LAN and Internet, send the next
  query at once. The original broadcasts on a small fixed range of ports (11 ports) *(port range read, not checked)*.
- Each hosted game answers with: game name, map, maximum and current players, victory points, fleet size limit, whether the map
  is historical, whether the game is friends-only, the host's version, whether it is a LAN game, and its address.
- **Rows:** four columns: **Game Name**, **Map** (the map's display name), **Type** ("Historical" or "Open"), **Players**
  ("current/maximum").
- A game is listed only if its map is installed on the joining machine.
- Friends-only games are listed only to the host's friends, and before the public games (online service; left out).
- After a refresh the selection is kept only if the selected game's answer has not changed; otherwise nothing is selected.

## Create Network Game

- **Game Name:** a text entry, at most **20** characters, no leading space; Enter acts as Next. The layout's placeholder text is
  "Default Name" (where the starting value comes from: not read).
- **Map list** with a **Historical / Open** radio pair, starting on Historical. Open lists the maps that need an assembled fleet
  and are not campaign maps; Historical lists the rest. This is the same map list and radio pair as Create Skirmish Game.
- **Victory Points** and **Fleet Size Limit** sliders: the same controls as Create Skirmish Game (50 to 1000 in steps of 10,
  default 300; 1 to 10, default 5; *(inferred from the shared control, not read)*). Both are hidden while Historical is selected.
- **Friends Only** toggle: online service; left out.
- **Next** is enabled once a map is chosen, the fleet size is 1 to 10, and the game name is not empty.
- Hosting sets the game's **maximum players to the map's number of player start entries**.

## The lobbies

The lobby has three modes: host, joined machine, and skirmish (the single-player lobby, `skirmish-setup.md`). The host shares the
skirmish rules except where noted.

**Player list rows** (eight slots). The name cell shows "Closed", "Computer", "Open" (an empty slot) or the player's name. On the
Internet a remote player's name is hidden ("Player N", N = slot + 1) unless that player is a friend; on a LAN names are shown
*(inferred: which flag means LAN)*.

**Who may change which cell.**

| Cell | Host | Joined machine |
|---|---|---|
| Name cell of another slot (slot pull-down) | open/closed/computer slot: **Open / Close / Computer**; a slot held by a remote human: **their name / Kick** | never |
| Fleet type | their own row (while not ready) and computer rows; **never a remote human's**; not on historical maps or when the map fixes the team's race | **their own row only**, while not ready |
| Team | any row that is not ready, remote humans included (same map limits as skirmish) | never |

- A new computer slot takes a name from a list of eight not already in use, the fleet type rule of the skirmish lobby, a built
  fleet, and counts as ready.
- **Kick** drops that machine from the session with a "kicked" notice. Its screen shows *Connection Lost Kicked*.
- **The host changed your team:** each frame a joined machine compares the fleet type on its row with its own. When they
  differ, it shows "The host has changed your team, resetting your fleet." (only when the map allows alliance changes and the
  fleet is not empty) and then always empties its fleet, crew and arms, takes the new fleet type, clears its flag, and is no
  longer ready. So it is the fleet type change that resets, which a team change on a team-race map brings.

**I'm Ready** (both lobbies; always greyed in skirmish).
- Enabled while not ready and the player list is not empty.
- Pressing it on an open map with an empty fleet shows "You must select a fleet to continue."; without a flag, "You must select
  a flag to continue."
- Otherwise the machine sends its setup (flag, fleet type, fleet) to the host and is ready. **Ready is one-way**: nothing
  un-readies a player except the reset above.
- While ready: the player list and Assemble Fleet are greyed; on a joined machine Map Info too. Assemble Fleet is also greyed on
  historical maps, and on a joined machine until it has chosen a fleet type.

**Launch Game** (host only) is enabled when:
1. on maps that allow alliance changes (the free-for-all maps): at least two rows, and at least one row on a team other than
   the host's; and
2. every connected human is ready (computers are ready), and at least two players count.

Launch opens Waiting For Players on the host. How a joined machine gets there was not read.

**Lobby chat.**
- A line is at most **100** characters.
- Enter sends a non-empty line to everyone. On the Internet only friends see each other's lines; on a LAN everyone does
  *(inferred, as for names)*.
- Each line shows as the sender's name and the text in two colours. No history limit was found.

**Lobby Information panel** (top left): the map name; the game name in a network lobby (on the Internet, "Anonymous Game"
when the host is not a friend); Victory Points and Fleet Size Limit on open maps.

**How lobby state travels.**
- The host keeps the eight slot records and sends the whole list to every machine after each change.
- A joined machine sends its setup changes, its ready, and later "loaded".
- Chat lines go as the same chat message the battle uses.

## Joining: checks and refusals

The joining machine sends its version, a count of its loaded game definitions, a password (always empty), and a friend code
(only for friends-only games). The host checks, in this order, and the first failure decides:

| # | Check | Screen on the joining machine |
|---|---|---|
| 1 | friends-only game and the joiner is not a friend | *Connection Failed Private Game*: "Game Is Private." |
| 2 | password differs (never happens: always empty) | none |
| 3 | version differs | *Connection Failed Different Versions*: "Chosen game has a differing version number." |
| 4 | the game is no longer in its lobby | *Connection Failed Game Started*: "Game Already Started." |
| 5 | the game is full (players ≥ the map's start entries) | *Connection Failed Game Full*: "Game Is Full." |
| 6 | the count of loaded game definitions differs | *Connection Failed Bad Game Data*: "Local Data Differs From Host's." |

- The "data" check compares a count of loaded definitions, not a checksum of files *(inferred)*.
- A host that never answers gives *Connection Lost*.
- Every one of these dialogs has one button, **OK**, back to the game list.
- An accepted machine takes the **first free slot**, as a human who is not ready. A free slot is an Open row. A computer on another
  row, including a computer on the other team, does not make the game full and does not hide an Open row after it. On Border
  Dispute the rows are Navy, Procyon, Navy, Procyon; a computer in the first Procyon row (team 2) leaves the second Navy row
  open, and the joiner takes that row.
- **Flags on an open map.** Fleets of one type cannot share a flag (the skirmish lobby's rule, `skirmish-setup.md`). Every row
  opens on flag 0, so the second live fleet of a type — the second Navy on Border Dispute, once a player takes it — takes the
  lowest flag of that type that no other live row flies, the same rule as turning a row into a computer. A flag nobody else
  flies is kept. Historical maps are not under this rule: they open with every row on flag 0. PROVISIONAL: not watched in a
  retail two-machine game; it is the lobby's own flag rule applied when a row becomes a player.

## Leaving and losing the connection

- **A machine leaves or drops (in the lobby):** its slot becomes Open again, and the chat shows "<name> has left the game."
- **A machine leaves or drops (in battle):** the same chat line, and **the battle goes on: its ships stay and the computer
  captains them**, flagship included. The change is made on the same tick on every machine.
- **The host leaves in battle:** another machine takes over as host and the battle goes on. The old host's fleet goes to the
  computer as above.
- **The host leaves in the lobby:** the session ends for everyone *(inferred)*; each machine shows *Connection Lost*.
- **Session ended:** *Connection Lost Kicked* ("You were kicked by the server.") when the host kicked this machine, otherwise
  *Connection Lost*. During a battle that is already showing its end sequence, a lost session is ignored. In battle, Connection
  Lost is a full screen; elsewhere it is a dialog.
- **A slow machine:** the host stops letting the battle advance while any machine is more than **150 ticks** (about 5 s)
  behind, and lets it go on once that machine catches up. Nobody is dropped on a timer here: a dead link ends through the network
  layer's own drop.

## After the battle

- **10 s** after the battle's end sequence starts, the game opens the Multiplayer Stats screen if the map's end rule asks for
  stats, otherwise the main menu.
- Next on the stats screen goes to the main menu. This is the same path as a single-player skirmish; nothing returns to the
  lobby.
- Not read: whether going back to the main menu closes the session.
- A later Create Network Game opens its lobby on the **map's own rows** (historical: the other rows start as computers; open:
  the other rows start Open, every flag 0), with that screen's victory points and fleet size. It does not keep the previous
  match's seats, teams, fleets or player names. PROVISIONAL: the original's session close was not read; this is what "the lobby
  opens from the map picked on Create Network Game" already requires. A second game in one retail run was not watched.

## Online-service parts: left out

The original's Internet mode depended on a matching server and an online friends service that no longer run, and this project
runs no such service (#369 section 1). These parts are left out:
- Internet mode as a whole: the matching server and its *Error Matching Server* / *No Internet Connection* checks. Internet play
  goes through our own relay instead (#833; not retail, below), or a virtual LAN (#369 section 8).
- Friends: friend codes, the Friends and Create Friend dialogs, Edit Friends on the Player Profiles screen, Friends Only, the
  friends-first ordering, the private-game refusal.
- The online chat and online friends lists on the game list screens.
- Name and chat hiding between non-friends. On a LAN everyone sees names and chat.

## Player names

- A player's network name is their player profile's name *(inferred)*.
- Profile names: at most **10** characters, no leading space; Create/Add needs a non-empty name.
- The Player Profiles screen (Create, Remove, Edit Friends) and the Create First Player Profile dialog set the profile.
- Where the first-profile dialog is opened from: not read.
- Ship and crew names: `player-names.md`.

## Mapping onto this project's network code

| Original | Ours today (`commands/net.rs`) |
|---|---|
| Different Versions | protocol / build mismatch in the handshake |
| Bad Game Data | the handshake's simulation data differences, item by item (ours compares more than a count; mods that change only looks never count) |
| Game Started | "the match has already started" |
| Game Full | no free human slot |
| Connection Lost | host unreachable; the host leaving mid-battle |
| Kicked | the host's slot menu Kick (`NetPeer::kick`); the machine is refused with the kicked kind |

Ours for internet play (#833 phase B, not retail; the original's Internet screens served its matching server): there is no
LAN / Internet choice screen. With a relay set, the one game list holds the local network's games and the relay's (a **Net**
column, Local or Internet), and a **Game code** box under the player name joins a game by its code. Create Network Game's Friends
Only place holds a toggle of where the game is found, captioned *Players find it*: On the internet (the default with a relay), By
game code only (private), On the local network. An internet lobby shows its game code with a **Copy** button under Launch / I'm Ready. A join that never reaches a lobby
(an unknown game code, a host that cannot be reached) shows the Game Started dialog's frame with its first line only, *Unable To
Join Game.*, and why: nothing was connected, so not Connection Lost. Without a relay these screens are as before. Positions are ours and PROVISIONAL.

Ours on the lobby screens (#750 phase 4 J), where the spec is silent: a ready player's name is drawn in gold; Waiting For Players
shows on every machine (ours loads first and waits after, so it appears once this machine has loaded, and its bar counts the
machines that have); the chat area shows only the lobby's notices (no chat, #750 decision 7); on a free-for-all map a machine that
joins takes the first team no other live row is on when its Open row's team (from the map file) is another row's, as a new
computer does, so two ready players can never be stuck on one team with nothing left to change. On an open map a joiner whose
row would share a flag with another live fleet of its type is given the lowest free flag before the lobby is sent, and a game
hosted from the menus opens on the map's own rows rather than the previous match's seats. All PROVISIONAL.

Two places where ours differs from the original:
- The host leaving ends our match (ours relays every turn through the host); in the original another machine takes over as host.
  A joined machine leaving hands its fleet to the computer, as in the original (#750 phase 5 L).
- Our desync check stops the match. The original's reaction to a detected desync was not followed.

## Not read / open

- How a joined machine reaches Waiting For Players. What the host does when a slow machine never finishes loading.
- The chat text colours.
- The game name's starting value.
- What the slider ranges on Create Network Game are, if not the skirmish ones.
- The ship property "Available in Multiplayer?": some hulls may be barred from network fleets (not yet read where it is used).
