# Upstream issue drafts: multiplayer lobby (0.3.0)

Drafts for DeraymaekerThibault/OpenProcyon. Not filed. Written from a two-player session on the official 0.3.0 Windows
build (relay `relay.openprocyon.com:47625`): host accbar on Border Dispute and the other open maps, joiner SYPIAC.
Lines below are from the host's `openprocyon.previous.log` and `openprocyon.log`.

## Rematch keeps the previous lobby

**Repro**

1. Two machines, the same 0.3.0 build, a relay set. Host: Multiplayer, Create Network Game, an open map, a game name, Next.
2. Friend joins, both ready, Launch. Play until the summary and return to the main menu. Or abort the lobby without launching.
3. Host creates another game without relaunching the program, and without clicking the map again when it is already selected.
4. Friend joins.

**Expected**

The new lobby is the map's own rows: on an open map the host alone and every other row Open; on a historical map the other
rows computers, until the host opens one. Victory points and fleet size are whatever Create Network Game shows. The previous
match's seats, teams, fleets and names are gone.

**Actual**

The lobby still showed the teams and seats from the game just played (or just aborted). On Border Dispute, after a computer
had been put on the Procyon row, every re-host in the same process seated SYPIAC on row 2 again
(`SYPIAC joined the lobby on row 2` for game codes UW77E, 4K8CT and 65NM6). Free-for-all rematches in that same process did
launch (The Maw, Shadow Dance twice, later Diablo Strait).

**Root cause**

`Skirmish` is the lobby the next host captures (`NetLobby::sync` → `SkirmishSetup::capture`). Leaving a battle
(`net::end_match`) dropped `MenuMatch`, the lock-step and the connection, and Launch already dropped `NetSeats` and
`LobbyView`, but the skirmish rows, seat names and seat were left as the match had them. Aborting a lobby (`lobby::leave`)
does not reload the map either. Create Network Game only calls `load_map` when the map is clicked, so Next hosted those
stale rows. A computer left on row 1 is why the next joiner was offered row 2.

## A computer on team 2 blocks the other player (Border Dispute)

**Repro**

1. Host creates a game on Border Dispute (open team map: Navy, Procyon, Navy, Procyon).
2. Host sets the first Procyon row (team 2) to Computer. The other rows stay Open.
3. Friend joins from the game list.

**Expected**

The friend takes the first Open row, which is the second Navy row. That fleet gets its own flag (the next free Navy flag).
Both players can ready and launch. A computer on one team does not refuse a joiner, and does not hide an Open row past it.
On a historical map the other rows start as computers and nobody can join until the host opens a row; that part is the
original's behaviour and is not this bug.

**Actual**

The host log shows the friend accepted and seated, then immediately not sticking:

- `SYPIAC joined the lobby on row 2`
- `the host's edits do not fit the lobby's new rows (lobby setup row 2: another fleet of its type flies flag 1); they are dropped`
- and on the next joins, `lobby setup row 0: another fleet of its type flies flag 0`
- `the lobby refused machine 1's request: row 2 may not change its fleet type now`

SYPIAC then connected again (joiner 2, 3, 4 on the same game code) and was seated on row 2 each time, until one later
attempt landed on row 1. The game never reached "is ready" / Launch on Border Dispute. Diablo Strait, with no second fleet
of the host's type, seated SYPIAC on row 1 and launched.

**Root cause**

`Lobby::seat` made the Open row human and left its flag at 0. On Border Dispute row 0 and row 2 are both Navy, so both live
rows flew flag 0. `SkirmishSetup::set` rejects that (`another fleet of its type flies flag N`), so the host's screen never
showed the joiner. The screen still differed from the lobby, and the host wrote those old rows back, which unseats a machine
whose row is no longer human — the repeated "joined the lobby on row 2". The joiner's screen could not show the rows either,
so it sent its own row as a fleet-type change; a team map refuses that (`row 2 may not change its fleet type now`).

The original gives each fleet of a type its own flag, including the second Navy on Border Dispute. A new computer already
takes the lowest free flag. A joining player did not.

Co-authored with Grok
