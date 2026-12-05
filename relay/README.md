# openprocyon-relay

The relay server for internet matches (#833). Every machine connects *out* to it, so nobody opens a port. It joins a joiner's
socket to a socket the host opened for it and copies bytes both ways without reading them. The match protocol
(`game/src/commands/net.rs`) runs unchanged inside the joined sockets.

The crate uses only std and has no dependencies, and it does not depend on the game crate: a VPS builds it in seconds. Build, test and run:

```sh
cargo build --release --manifest-path relay/Cargo.toml   # the server binary: relay/target/release/openprocyon-relay
cargo test --manifest-path relay/Cargo.toml
relay/target/release/openprocyon-relay --config relay.conf
```

Settings: `relay.conf.example` lists every key with its default. Server setup: `docs/relay-server.md`.

## Protocol (relay version 1)

Every connection starts with **one line**: a JSON object with `"relay":1` and an `op`, ended by `\n`, at most `max_line` bytes
(4096), sent within `first_line_secs` (10 s). What follows depends on the op. Every answer from the relay is one JSON line
carrying `"relay":1`.

A first line that is not ours (not JSON, no `relay` key, too long, too slow) is closed **without an answer**. A first line
with another `relay` version gets `{"relay":1,"error":"version"}`: the game says "update the game", not "cannot connect".

### Ops

| First line | Answer and what follows |
|---|---|
| `{"relay":1,"op":"host","info":{...}}` | `{"relay":1,"code":"K7QXM","key":"<32 hex>"}`. The connection stays open as the host's **control connection** (below). `info` is the lobby's `GameInfo`, any JSON object. The relay keeps it as sent and never reads it. |
| `{"relay":1,"op":"host","private":true,"info":{...}}` | A **private** game: as above, and the answer also carries `"private":true`. `list` leaves the game out, so it is joined by its code only. |
| `{"relay":1,"op":"join","code":"K7QXM"}` | No answer yet. The relay tells the host `{"relay":1,"waiting":n}` and holds this socket up to `join_wait_secs` (10 s). When the host accepts: `{"relay":1,"ok":true}`, then the host's bytes. The code's case does not matter. |
| `{"relay":1,"op":"accept","code":"K7QXM","n":3,"key":"..."}` | From the host, a new connection for joiner `n`: `{"relay":1,"ok":true}`, then the joiner's bytes. |
| `{"relay":1,"op":"list"}` | `{"relay":1,"games":[{"code":"K7QXM","info":{...}},...]}`, then the relay closes. |
| `{"relay":1,"op":"status"}` | `{"relay":1,"games":1,"waiting":0,"splices":2,"connections":5,"uptime":3600}`, then the relay closes. |
| `{"relay":1,"op":"report","code":"K7QXM","player":1,"bytes":52311}` | A report of a failed match (below): `{"relay":1,"ready":true}`, then the client sends exactly `bytes` bytes, and the relay answers `{"relay":1,"ok":true,"report":"<id>"}` and closes. |

**Private games** were added after the first relay release without a version bump: an older relay ignores the `private` key
and lists the game. The answer's `"private":true` tells the host that this relay honoured it; the game says so when it is
missing. A host that does not ask gets the same answer as before.

A client may send its first game bytes right after its `join` or `accept` line, without waiting. The relay keeps whatever
arrives before the splice and passes it on after the `ok` line.

**Reports** were added after the first relay release without a version bump: an older relay answers `bad_request`.

### Reports

A player who chooses to send a report of a failed match (#833 phase C; what the game puts in one is in `docs/relay-data.md`)
opens a connection with the `report` op. `code` (the match's game code) and `player` (the player's row, 0 to 15) are optional:
a report of a crash outside a match has neither. `bytes` is the report's size, 1 to `report_max` (2 MiB).

The relay checks the first line before any byte of the report is sent, answers `ready`, then reads exactly `bytes` bytes within
`report_secs` (120 s). It takes at most 4 reports at once, from all addresses together, and writes each to disk as it arrives.
It stores them as they came in `report_dir`, as `<UTC time>-<code or none>-p<player or x>-<8 hex digits>.report` (the id in the answer is the name without `.report`). The name is built from those checked values only, never
from other text the client sent. The relay never opens a report. It deletes reports older than `report_days` (30) once an hour,
and only its own `.report` files (and `.part` files left by a crash) in that folder.

```
client -> relay   {"relay":1,"op":"report","code":"K7QXM","player":1,"bytes":52311}
relay  -> client  {"relay":1,"ready":true}
client -> relay   the 52311 bytes
relay  -> client  {"relay":1,"ok":true,"report":"20261205T201402Z-K7QXM-p1-3f9a01c2"}
```

### A join, step by step

```
host    -> relay   {"relay":1,"op":"host","info":{...}}            (control connection, stays open)
relay   -> host    {"relay":1,"code":"K7QXM","key":"9f2c..."}
joiner  -> relay   {"relay":1,"op":"join","code":"k7qxm"}           (may be followed at once by the game's ask)
relay   -> host    {"relay":1,"waiting":1}                          (on the control connection)
host    -> relay   {"relay":1,"op":"accept","code":"K7QXM","n":1,"key":"9f2c..."}   (a new connection)
relay   -> host    {"relay":1,"ok":true}                            (on the accept connection)
relay   -> joiner  {"relay":1,"ok":true}
                   ... then the game's own protocol, both ways, untouched
```

- **The accept key.** The answer to `host` carries a secret `key` (32 hex digits) with the code. Every `accept` must repeat it,
  or the relay answers `wrong_key`. The code is not secret (`list` shows it and players share it), so without the key anyone
  could accept a waiting joiner in the host's place. The key never leaves the host's control connection: the game keeps it in
  memory only and never shows it.
- **The ok line, or a refusal.** Before the splice, both ends get exactly one line from the relay: `{"relay":1,"ok":true}`
  when it starts, or `{"relay":1,"error":"<reason>"}` (below) followed by the close. The client reads this line first, and only
  then treats the stream as a game connection. So "the host did not answer" (`no_answer`) or "the game is gone"
  (`unknown_code`, `host_left`) reach the player as such, not as a broken game message.

### The host's control connection

Lines from the host, each a JSON object:

- `{"op":"ping"}`: the answer is `{"relay":1,"pong":true}`. A control connection that sends nothing for `control_idle_secs` (60 s)
  is closed and its game unlisted, so the game pings every few seconds.
- `{"op":"info","info":{...}}`: the lobby changed, and `list` shows the new info.
- `{"op":"close"}`: the host launched or quit. The game is unlisted, joiners still waiting are turned away, and the relay closes
  the control connection. Splices already open keep running.

Anything else ends the game. The relay sends on it `{"relay":1,"waiting":n}` (a joiner to accept), the `pong`s, and
`{"relay":1,"error":"unused"}` just before it drops a game that had no join and no `info` for `lobby_unused_secs` (2 h).

### Splices

A splice copies bytes both ways until both directions have ended. When one side closes its sending half, the relay passes that
on, so the other direction keeps going (a half close). A splice that carries nothing either way for `splice_idle_secs` (60 s,
longer than the game's own 30 s `SILENT_FOR`) is closed. Each direction is capped at `bandwidth` bytes a second (64 KiB/s) and
may send up to `burst` (128 KiB) at once. Over the cap, the relay slows the splice down and does not close it.

### Errors

`{"relay":1,"error":"<reason>"}`, then the relay closes:

| Reason | When |
|---|---|
| `version` | The first line's `relay` is not 1. |
| `bad_request` | An unknown op, a `host` without an `info` object, or a bad control line. |
| `busy` | Too many connections from this IP address (`conns_per_ip`) or in all (`conns_total`), sent before the first line is read; or, to a `report`, 4 reports are already arriving. |
| `too_many_games` | This IP address already lists `games_per_ip` games, or the relay lists `games_total`. |
| `too_many_joins` | More than `joins_per_minute` join attempts from this IP address in the last minute. Failed attempts count too, so guessing codes stays slow. |
| `unknown_code` | No listed game has this code, for example because its host left or launched. |
| `host_left` | To a waiting joiner: the host left or launched first. |
| `no_answer` | To a waiting joiner: the host did not accept within `join_wait_secs`. |
| `wrong_key` | An `accept` whose code is not listed, or without the key the host got with that code: the two get the same answer, so `accept` cannot tell which codes are in use. Such an `accept` counts against `joins_per_minute` like a join. |
| `not_waiting` | An `accept` for a joiner that is not waiting (never joined, timed out, or already accepted). |
| `unused` | To the host: its game was dropped as unused. |
| `reports_off` | A `report` to a relay without `report_dir`. |
| `too_large` | A `report` over `report_max`. |
| `too_many_reports` | More than `reports_per_hour` reports from this IP address in the last hour (refusals before this check do not count). |
| `full` | Stored reports, with the bytes announced by reports still arriving, would take more than `report_space`. |
| `too_slow` / `cut_off` | The report's bytes did not all arrive within `report_secs`, or the connection closed first. Nothing is stored. |
| `store_failed` | The relay could not write the report (disk full, permissions). |

### Game codes

5 characters (`code_len`, 4 to 6) from `ABCDEFGHJKLMNPQRSTUVWXYZ23456789`, with no 0/O or 1/I. 32^5 is about 33 million
codes. With 200 games listed and 10 tries a minute from one address, a guesser needs about 170,000 tries to hit any game,
which takes one address more than ten days. A code alone is not enough to accept a joiner: `accept` also needs the host's `key`, so a stranger who
knows the code cannot take over the host's place.

## The relay log

`relay.log` in `log_dir` (stderr when unset) has one line per event:
`<UTC time> <game code or -> <event> key=value ...`. It records games listed (`private` marks a private one) and closed (with the reason and how long the game
was listed), joins, refusals (with the reason), splices opened and closed (with the reason, bytes each way, and duration), and
`list`/`status` calls, and reports (`report_stored` with the player, size and id, `report_refused` with the reason, and
`reports_deleted` with how many old ones went). It never holds what the machines send each other, and addresses only shortened:
an IPv4 address with its last number 0, an IPv6 address to its first 48 bits. That is enough to see one network's trouble, but no
line points to one machine. The limits use the full addresses, in memory only. Tests check both. A `report_stored` line has no
address at all, so nothing links a report to where it came from.

```
2026-12-05T20:14:02Z K7QXM listed ip=203.0.113.0
2026-12-05T20:14:31Z K7QXM join n=1 ip=198.51.100.0
2026-12-05T20:14:31Z K7QXM splice_opened n=1 host=203.0.113.0 joiner=198.51.100.0
2026-12-05T20:16:10Z K7QXM closed reason=host_closed secs=128
2026-12-05T20:41:55Z K7QXM splice_closed n=1 reason=joiner_closed up=210345 down=1630877 secs=1644
```

`up` counts bytes from the joiner to the host, and `down` counts bytes from the host to the joiner.

## Limits are PROVISIONAL

Every default in `relay.conf.example` is a first guess, until real internet matches have been measured (#833).
