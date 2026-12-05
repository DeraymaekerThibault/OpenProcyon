# What the relay keeps

OpenProcyon's internet games go through a relay server (#833). This page says what that server keeps about you, for how long,
and how to have it deleted. It covers the project's own relay; anyone can run a relay (`docs/relay-server.md`), and this page
only describes what the relay program does.

PROVISIONAL: the 30-day periods are a first choice, to be revisited once there is experience with real reports (#833 phase C).

## The relay log (always)

One line per event: a game listed or closed, a join, a connection refused, a splice (the link between two machines) opened or
closed, a report stored or refused. Each line holds the time, the game code, and the **IP addresses** of the machines
involved, with the number of bytes carried and how long things lasted (`relay/README.md` shows lines as they are written).

It never holds what the machines send each other: no orders, no chat, no player names, no game data. A test checks this.

The relay needs the log to find out why a connection failed and to stop abuse. It is kept **30 days**, then deleted
(`docs/relay-server.md`, log rotation).

## Reports of failed matches (only when you send one)

When a match ends badly (a desync, a lost connection) or the game crashed, the game can offer to send a report. It is never
sent on its own: you are asked each time, and you can look at it first.

A report holds:

- `openprocyon.log` of that run: what the game did, step by step (loading, the lobby, the match's ticks, warnings and errors);
- for a desync, that match's `desync-<tick>-p<player>.csv` files: the numbers of each ship at the tick the machines differed.

Before it is sent, your home folder and your user name are replaced in the text. Neither file holds game content (models,
sounds, text of the game). The game code and your player number label the report, so the reports of every machine of one match
can be read together with the relay log.

The relay stores a report as a file it never opens or changes, and deletes it **30 days** after it arrived. The IP address you
sent it from is only in the relay log, not in the report.

## Having it deleted

Before the 30 days are over, ask the relay's operator. For the project's relay, open an issue in the project's repository with
the game code and the day of the match (do not attach the report or your log to the issue). The operator deletes the matching
reports and log lines.
