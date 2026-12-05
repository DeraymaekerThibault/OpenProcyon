# Running a relay server (DRAFT)

How to run `openprocyon-relay` (`relay/`, protocol in `relay/README.md`) on a rented Linux VPS, so players can join internet
matches without opening ports (#833). This is a draft written before the first real server: check each step on the server
and fix this page. Commands are for Debian or Ubuntu. `relay.example.org` stands for your server's name.

## What the server needs

- Any small VPS: one core, 512 MB of memory and a few GB of disk are plenty. A match moves a few KB/s per player.
- Pick a region close to most players: every turn crosses the VPS.
- One TCP port for the relay (default 47625) and SSH. Nothing else is open.

## 1. Base system

```sh
apt update && apt upgrade
apt install unattended-upgrades ufw build-essential curl git
dpkg-reconfigure -plow unattended-upgrades       # automatic security updates
```

SSH: log in with keys only. In `/etc/ssh/sshd_config` set `PasswordAuthentication no` and `PermitRootLogin prohibit-password`
(or `no` once you have a sudo user), then run `systemctl reload ssh`.

## 2. Build the relay

The relay is std-only Rust and builds in seconds without the game or Bevy. Build it as your own user, not as the relay's user:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh     # rustup, Rust >= 1.97.1
git clone https://github.com/DeraymaekerThibault/OpenProcyon.git && cd OpenProcyon
git checkout <release tag>
cargo test --manifest-path relay/Cargo.toml
cargo build --release --manifest-path relay/Cargo.toml
sudo install -m 755 relay/target/release/openprocyon-relay /usr/local/bin/
```

## 3. An unprivileged user, its config and its log folder

```sh
sudo useradd --system --no-create-home --shell /usr/sbin/nologin relay
sudo install -d -o root -g root -m 755 /etc/openprocyon-relay
sudo install -m 644 relay/relay.conf.example /etc/openprocyon-relay/relay.conf
sudo install -d -o relay -g relay -m 750 /var/log/openprocyon-relay
```

In `/etc/openprocyon-relay/relay.conf`, set at least `log_dir = /var/log/openprocyon-relay`. The other keys keep their
defaults unless real matches show they need to change.

## 4. systemd unit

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
# The relay needs only its port and its log folder.
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_INET AF_INET6
ReadWritePaths=/var/log/openprocyon-relay
LimitNOFILE=4096
# One thread per connection, two per splice: room for conns_total.
TasksMax=4096

[Install]
WantedBy=multi-user.target
```

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now openprocyon-relay
systemctl status openprocyon-relay
```

The default port is above 1024, so the relay needs no privilege to bind it.

## 5. Firewall

```sh
sudo ufw default deny incoming
sudo ufw default allow outgoing
sudo ufw allow OpenSSH
sudo ufw allow 47625/tcp
sudo ufw enable
```

Also check the hosting provider's own firewall, if it has one: it must allow the same two ports.

## 6. Log rotation

The relay opens `relay.log` again for each line, so logrotate can move the file without `copytruncate` or a signal.
`/etc/logrotate.d/openprocyon-relay`:

```
/var/log/openprocyon-relay/relay.log {
    daily
    rotate 30
    maxage 30
    compress
    delaycompress
    missingok
    notifempty
    create 640 relay relay
}
```

The log holds players' IP addresses. It is kept 30 days (PROVISIONAL, #833 phase C) and then deleted. Phase C adds a document
on what is kept, and a timer that deletes reports.

## 7. Check it

From your own machine (`nc` is netcat):

```sh
echo '{"relay":1,"op":"status"}' | nc relay.example.org 47625
echo '{"relay":1,"op":"list"}'   | nc relay.example.org 47625
```

On the server, `tail -f /var/log/openprocyon-relay/relay.log` shows each event.
A monitor can poll `status` every minute and alert when it fails.

## 8. Updating

```sh
git pull && git checkout <new tag>
cargo build --release --manifest-path relay/Cargo.toml
sudo install -m 755 relay/target/release/openprocyon-relay /usr/local/bin/
sudo systemctl restart openprocyon-relay
```

A restart drops the running matches and the listed games. Until the relay can drain (open question below), update when no match
is running: `status` shows `splices: 0`.

## Open questions

- **Updating without dropping matches.** #833 asks for the old process to drain while a new one takes new connections. With
  std only, the relay cannot share its port with a second process (`SO_REUSEPORT`) or catch a signal. Options: a systemd socket
  unit that hands the listening socket over, a second port during the switch, or one small dependency. Decide before the first
  release.
- **IPv6.** `listen = [::]:47625` serves IPv6, and on Linux usually IPv4 too, but a host and its joiners can then appear under
  two addresses in the per-IP limits.
- The limits in `relay.conf` are PROVISIONAL until real matches have been measured.
