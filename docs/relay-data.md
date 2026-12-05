# What the relay keeps

OpenProcyon's internet games go through a relay server (#833). This page says what that server keeps, and why none of it points
to you. It describes what the relay program does; anyone can run a relay (`docs/relay-server.md`).

PROVISIONAL: the 30-day periods are a first choice, to be revisited once there is experience with real reports (#833 phase C).

## The relay log (always)

One line per event: a game listed or closed, a join, a connection refused, a splice (the link between two machines) opened or
closed, a report stored or refused. Each line holds the time, the game code, the number of bytes carried, how long things lasted,
and the **networks** of the machines involved: an address with its last part left out (`203.0.113.0` for `203.0.113.7`). That is
enough to see that one network has trouble, but not which machine or which person. The relay uses the whole addresses for its
limits (connections, joins and reports per address) only while it runs, in memory, and never writes them down.

It never holds what the machines send each other: no orders, no chat, no player names, no game data. Tests check this.

The log is kept **30 days**, then deleted (`docs/relay-server.md`, log rotation).

## Reports of failed matches (only when you send one)

When a match ends badly (a desync, a lost connection) or the game crashed, the game can offer to send a report. It is never
sent on its own: you are asked each time, and you can look at it first.

A report holds:

- `openprocyon.log` of that run: what the game did, step by step (loading, the lobby, the match's ticks, warnings and errors);
- for a desync, that match's `desync-<tick>-p<player>.csv` files: the numbers of each ship at the tick the machines differed.

Before it is sent, the game replaces in it your home folder, your user name, the player names of the match and every IP address.
Neither file holds game content (models, sounds, text of the game). The game code and the player's number in the match label the
report, so the reports of every machine of one match can be read together.

The relay stores a report as a file it never opens or changes, and deletes it **30 days** after it arrived. It does not write down
where a report came from, not even shortened.

What a report can still hold is text players typed themselves: a game's name, or a mod's name. Look at a report before you send
it if that matters to you.

## Why there is no deletion request

Nothing the relay keeps names you or your machine, so there is nothing to find for you and delete before the 30 days are over.
