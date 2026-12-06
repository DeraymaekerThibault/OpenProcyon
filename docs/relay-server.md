# Running a relay server

How to run `openprocyon-relay` (`relay/`, protocol in `relay/README.md`) on a rented Linux VPS, so players can join internet
matches without opening ports (#833). These steps were checked end to end once, on an Ubuntu 26.04 VPS (2026-12-05; the hardened unit and the DNS records on 2026-12-06). Commands are
for Debian or Ubuntu. `relay.example.org` stands for your server's name or address.

## What the server needs

- Any small VPS: one core, 512 MB of memory and a few GB of disk are plenty. A match moves a few KB/s per player.
- Pick a region close to most players: every turn crosses the VPS.
- One TCP port for the relay (default 47625) and SSH. Nothing else is open.
- A DNS name (`relay.` under a domain you own), so players and the game's settings do not depend on the IP and a server move
  is a DNS change: an `A` record to the VPS's IPv4 address. Add an `AAAA` record only if the relay listens on IPv6 (see Open
  questions): with the default `listen = 0.0.0.0:47625` nothing answers there. The project's relay is `relay.openprocyon.com` (#842).
- Records that say the domain sends no mail, so nobody can send mail that looks like it comes from it (#851). At the registrar:

  | Name | Type | Value |
  |---|---|---|
  | the domain itself | TXT | `v=spf1 -all` |
  | `relay` | TXT | `v=spf1 -all` |
  | `_dmarc` | TXT | `v=DMARC1; p=reject;` |
  | the domain itself | MX | `.` with priority 0 (a "null MX") |

  Check them with `nslookup -type=TXT _dmarc.example.org` (or `Resolve-DnsName -Type TXT ...` in PowerShell). Leave them out if
  the domain does send mail.

## 1. Base system

Many providers log you in as a sudo user (`ubuntu` on Ubuntu images), not as root, so the commands use `sudo`. Some (OVH, for
one) make you change the password at the first login: log in once interactively (`ssh ubuntu@relay.example.org`) before anything
else. Until then, a command given to `ssh` fails with "Password change required but no TTY available". Copy your key next
(`ssh-copy-id ubuntu@relay.example.org`).

```sh
sudo apt update && sudo apt full-upgrade
sudo apt install unattended-upgrades ufw build-essential curl git
systemctl status unattended-upgrades             # automatic security updates: often on already
sudo dpkg-reconfigure -plow unattended-upgrades  # only if it is not
```

Some images ship unattended-upgrades enabled and ufw installed already. Then these commands only check that. fail2ban is optional
(`sudo apt install fail2ban`); its default `sshd` jail works without changes.

**SSH: keys only.** Put the settings in a drop-in file, `/etc/ssh/sshd_config.d/00-hardening.conf`:

```
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin no
```

Cloud images ship their own drop-ins (`50-cloud-init.conf`, `60-cloudimg-settings.conf`), and sshd keeps the first value it reads
for each setting. So an edit to `/etc/ssh/sshd_config` itself may have no effect, while a `00-` file is read first. Then:

```sh
sudo sshd -t                                              # no output: the config is valid
sudo sshd -T | grep -Ei 'passwordauth|permitroot'         # passwordauthentication no, permitrootlogin no
sudo systemctl reload ssh
```

Keep the current session open and check from a second terminal: a normal login still works, and
`ssh -o PubkeyAuthentication=no ubuntu@relay.example.org` must give "Permission denied (publickey)".

## 2. Firewall

Right after the base system, before anything listens. Allow SSH **before** `ufw enable`, or you lock yourself out:

```sh
sudo ufw default deny incoming
sudo ufw default allow outgoing
sudo ufw limit OpenSSH
sudo ufw enable
```

`limit` instead of `allow` slows down SSH connection floods even without fail2ban: an address that opens 6 or more connections
within 30 seconds is refused for a while. A server set up with `allow` changes with `sudo ufw limit OpenSSH` (ufw updates the rule).
Keep a second SSH session open while you change the firewall.

The relay's port is opened in step 5, once the relay runs. Also check the hosting provider's own firewall, if it has one: it
must allow the same ports (OVH's Edge Network Firewall, for one, is off by default on a VPS).

## 3. Build the relay

The relay is std-only Rust and builds in seconds without the game or Bevy. Build it as your own user, not as the relay's user:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh     # rustup, Rust >= 1.97.1
git clone --depth 1 https://github.com/DeraymaekerThibault/OpenProcyon.git && cd OpenProcyon
cargo test --manifest-path relay/Cargo.toml
cargo build --release --manifest-path relay/Cargo.toml
sudo install -m 755 relay/target/release/openprocyon-relay /usr/local/bin/
```

Build `main` for now: no release tag has `relay/` yet (the latest, v0.2.0, predates it). From the first release that has it, check
out that release's tag instead (`git clone --depth 1 --branch <tag> ...`).

## 4. An unprivileged user, its config and its log folder

```sh
sudo useradd --system --no-create-home --shell /usr/sbin/nologin relay
sudo install -d -o root -g root -m 755 /etc/openprocyon-relay
sudo install -m 644 relay/relay.conf.example /etc/openprocyon-relay/relay.conf
sudo install -d -o relay -g relay -m 750 /var/log/openprocyon-relay
sudo install -d -o relay -g relay -m 750 /var/lib/openprocyon-relay/reports
```

In `/etc/openprocyon-relay/relay.conf`, set at least `log_dir = /var/log/openprocyon-relay`, and
`report_dir = /var/lib/openprocyon-relay/reports` to take players' reports of failed matches (left empty, the relay refuses
them and the game says so). The other keys keep their
defaults unless real matches show they need to change.

## 5. systemd unit and the relay's port

`/etc/systemd/system/openprocyon-relay.service`:

```ini
[Unit]
Description=OpenProcyon relay server
After=network-online.target
Wants=network-online.target

[Service]
User=relay
Group=relay
ExecStart=/usr/local/bin/openprocyon-relay --config /etc/openprocyon-relay/relay.conf
Restart=on-failure
RestartSec=2
# Files the relay creates (logs, reports) are owner-only.
UMask=0077
# A relay that grows is restarted, not the VPS pushed into swap.
MemoryMax=256M
LimitNOFILE=4096
# One thread per connection, two per splice: room for conns_total.
TasksMax=4096
# The relay needs only its port, its log folder and its reports folder.
NoNewPrivileges=yes
CapabilityBoundingSet=
AmbientCapabilities=
ProtectSystem=strict
ReadWritePaths=/var/log/openprocyon-relay /var/lib/openprocyon-relay/reports
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectProc=invisible
ProcSubset=pid
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
RemoveIPC=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM

[Install]
WantedBy=multi-user.target
```

```sh
sudo systemd-analyze verify /etc/systemd/system/openprocyon-relay.service   # warnings about other units can be ignored
sudo systemctl daemon-reload
sudo systemctl enable --now openprocyon-relay
sudo journalctl -u openprocyon-relay -n 5       # "openprocyon-relay: listening on 0.0.0.0:47625"
sudo ufw allow 47625/tcp
```

`systemctl status` may not show the "listening on" line among the few it prints; the journal has it. The default port is above
1024, so the relay needs no privilege to bind it.

`systemd-analyze security openprocyon-relay` rates this unit 1.5 OK (checked 2026-12-06; without the sandboxing lines, 6.5 MEDIUM).
The relay uses about 1 MB of memory when idle (PROVISIONAL: not yet measured under load), so `MemoryMax=256M` leaves
ample room.

## 6. Log rotation

The relay opens `relay.log` again for each line, so logrotate can move the file without `copytruncate` or a signal.
`/etc/logrotate.d/openprocyon-relay`:

```
/var/log/openprocyon-relay/relay.log {
    su relay relay
    daily
    rotate 30
    maxage 30
    compress
    delaycompress
    missingok
    notifempty
    create 600 relay relay
}
```

`su relay relay` makes logrotate work as the relay's user: the folder belongs to `relay`, and logrotate refuses (or would be
unsafe) working as root in a folder an unprivileged user can write to. `sudo logrotate -d /etc/logrotate.d/openprocyon-relay`
does a dry run and must report no error.

The log holds players' IP addresses only shortened (relay/README.md), so it points to no one. It is kept 30 days (PROVISIONAL,
#833 phase C) and then deleted. The relay itself
deletes reports older than `report_days` (30) once an hour, so reports need no timer. What is kept, and why, is in
`docs/relay-data.md`; keep `rotate`/`maxage` and `report_days` in line with it.

## 7. Check it

On the server (Ubuntu's `nc` is netcat-openbsd; `-q 2` waits for the answer before closing):

```sh
echo '{"relay":1,"op":"status"}' | nc -q 2 127.0.0.1 47625
```

From your own machine, the same through the firewall. Linux or macOS:

```sh
echo '{"relay":1,"op":"status"}' | nc relay.example.org 47625
echo '{"relay":1,"op":"list"}'   | nc relay.example.org 47625
```

Windows has no `nc`; in PowerShell:

```powershell
$c = New-Object Net.Sockets.TcpClient('relay.example.org', 47625); $s = $c.GetStream(); $w = New-Object IO.StreamWriter($s); $w.Write("{`"relay`":1,`"op`":`"status`"}`n"); $w.Flush(); (New-Object IO.StreamReader($s)).ReadLine(); $c.Close()
```

Each prints one line such as `{"relay":1,"games":0,"waiting":0,"splices":0,"connections":1,"uptime":42}`.
On the server, `sudo tail -f /var/log/openprocyon-relay/relay.log` shows each event.
A monitor can poll `status` every minute and alert when it fails.

With `report_dir` set, check that a report is taken, on the server: this sends a 5-byte report and expects `{"relay":1,"ready":true}`,
then `{"relay":1,"ok":true,"report":"<id>"}`, a file `<id>.report` in the reports folder and a `report_stored` line without an
address in the log. The file must be `-rw-------` (owner-only, from `UMask=0077`). Delete it afterwards.

```sh
{ echo '{"relay":1,"op":"report","bytes":5}'; sleep 1; printf hello; } | nc -q 3 127.0.0.1 47625
```

## 8. Updating

```sh
git pull        # or, once releases carry relay/: git fetch --depth 1 origin tag <new tag> && git checkout <new tag>
cargo build --release --manifest-path relay/Cargo.toml
sudo install -m 755 relay/target/release/openprocyon-relay /usr/local/bin/
sudo systemctl restart openprocyon-relay
```

Compare `relay/relay.conf.example` and the unit in step 5 with what the server has: an update can add keys or folders. A relay
set up before reports (#833 phase C) needs, before the restart, the reports folder (step 4), `report_dir` in `relay.conf`, the
folder in the unit's `ReadWritePaths` (with `ProtectSystem=strict` the relay cannot write anywhere else, and every report fails
with `store_failed`) and `sudo systemctl daemon-reload`. Then check it (step 7).

A relay set up with an older unit: replace the unit with the one in step 5 (keep a copy of the old one to go back), run
`daemon-reload` and restart. `UMask` applies only to new files, so make the existing ones owner-only once and change logrotate's
`create` line (step 6):

```sh
sudo find /var/log/openprocyon-relay /var/lib/openprocyon-relay/reports -type f -exec chmod 600 {} +
sudo sed -i 's/create 640 relay relay/create 600 relay relay/' /etc/logrotate.d/openprocyon-relay
```

A relay that ran before addresses were shortened in the log has lines with whole addresses. To shorten them now rather than let
log rotation delete them (`docs/relay-data.md`), once per uncompressed log file:

```sh
sudo sed -i -E 's/\b(ip|host|joiner)=([0-9]+\.[0-9]+\.[0-9]+)\.[0-9]+/\1=\2.0/g' /var/log/openprocyon-relay/relay.log
```

**A restart drops every running match and every listed game.** This is accepted for now (#833). Restart rarely and at quiet
times, preferably when `status` shows `"splices":0` and `"games":0`. The same goes for reboots after updates: let
unattended-upgrades install security updates, and reboot by hand at a quiet time. A reboot is due when
`/var/run/reboot-required` exists (`/var/run/reboot-required.pkgs` says which packages want it); a monitor that polls `status`
can check that file too.

Later, the relay could be updated without dropping matches: a systemd socket unit (`openprocyon-relay.socket`) would hold the
port and hand it to the new process, while the old one finishes its running splices. That needs the relay to accept a socket
from systemd and to stop listing new games when told to. It is not built yet.

## Open questions

- **IPv6.** `listen = [::]:47625` serves IPv6, and on Linux usually IPv4 too, but a host and its joiners can then appear under
  two addresses in the per-IP limits.
- The limits in `relay.conf` are PROVISIONAL until real matches have been measured.
