# Gangway

Your SSH hosts in one window: find one, see if it answers, and connect. Like
[Wishlist](https://github.com/charmbracelet/wishlist), as a desktop app.

![Gangway host list](docs/hosts.png)

- **Every host in `~/.ssh/config`**: Gangway reads it the way ssh does, with `Include`,
  wildcard blocks such as `Host *` and the first value winning. Each name after `Host` is a row,
  in file order. A comment right above the `Host` line becomes the host's note.
- **More hosts**: peers of your Tailscale network (`tailscale status`) and SSH servers that
  announce themselves on the local network (Avahi). Hosts the config already names show once.
- **Does it answer**: on start and on refresh, Gangway opens the SSH port of each host, reads
  the server's banner and closes again. It shows the time, the address that answered and the
  server software, such as "OpenSSH 9.6p1 on Ubuntu". It never logs in. Hosts behind a
  `ProxyJump` or `ProxyCommand` are not checked.
- **Details**: address, user, port, key files (a missing file shows in red), jump host, whether
  `~/.ssh/known_hosts` knows the host key, and every other option that applies. Click a value to
  copy it.
- **Connect**: `Enter` opens a terminal with `ssh <host>`. When OpenSSH is not installed,
  the built-in client connects instead (see below).
- **Pin, edit, add**: pin hosts to the top, open the config at a host's line in `$EDITOR`, or add
  a host with a form. Gangway adds a `Host` block at the end of the config and never rewrites
  lines that are already there.
- **Themes**: the same as the other Soroi Desktop apps. *System* follows your GTK theme.

## The built-in client

`gangway connect <host>` is an SSH client in Gangway itself, like Wishlist's. It reads the same
`~/.ssh/config` and `~/.ssh/known_hosts`, so you need no OpenSSH on the computer.

- Host keys: a new host asks first and is then saved to `known_hosts`, as ssh does. A changed key
  is refused. `StrictHostKeyChecking` and `UserKnownHostsFile` work.
- Login: keys from the ssh agent, then `IdentityFile`. Without `IdentityFile` it tries
  `id_ed25519`, `id_ecdsa`, `id_rsa` and then the other private keys in `~/.ssh`, at most five.
  It asks for a key's passphrase, then tries keyboard-interactive and password logins.
- `ProxyJump` (also chains), `ProxyCommand`, `RemoteCommand`, `RequestTTY`, `Port`, `User`,
  `ServerAliveInterval` and `ConnectTimeout` work. Window size changes reach the server.
- Type `~.` at the start of a line to drop a stuck connection.
- It skips port forwards (`LocalForward`, `RemoteForward`, `DynamicForward`), `ForwardAgent`,
  `ForwardX11` and `ControlMaster`, and says so before it connects. Install OpenSSH for those.

`client=openssh` or `client=built-in` in the settings picks one for good.

## Settings

`~/.config/gangway/settings`, one `key=value` per line:

| Key         | Default  | Meaning                                                              |
| ----------- | -------- | -------------------------------------------------------------------- |
| `theme`     | `system` | The theme                                                            |
| `client`    | `auto`   | `auto` uses OpenSSH when it is installed, else `built-in`. Or `openssh` |
| `check`     | `true`   | Check each host's SSH port on start and on refresh                   |
| `tailscale` | `true`   | List Tailscale peers                                                 |
| `lan`       | `true`   | List SSH servers on the local network                                |
| `terminal`  |          | The terminal to open, like `foot`. Empty: `$TERMINAL`, then the first one found |
| `pins`      |          | Pinned hosts. Gangway writes it                                      |

Gangway also writes `~/.local/state/gangway/history`: when you last connected to each host.

## In a terminal

```
gangway --list             # one line per host, with its state
gangway --json             # for scripts: address, options, check result
gangway --list --no-check  # without opening any port
gangway connect web-prod   # the built-in client
```

## Install

```
yay -S soroi-gangway-bin    # prebuilt
yay -S soroi-gangway        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh gangway
```

## Develop

```
cargo run -p gangway                 # your hosts
cargo run -p gangway -- --demo       # made-up hosts, for screenshots
cargo test -p gangway
```

The client tests log in to an SSH server that runs inside the test, so they need no network.
`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland headless output.

## Keys

| Key                   | Action                                  |
| --------------------- | --------------------------------------- |
| `/` or `Ctrl F`       | Filter by name, address or note         |
| `↑` `↓` `PgUp` `PgDn` | Select a host                           |
| `Enter`               | Connect (in the filter: the first host) |
| `Ctrl C`              | Copy the ssh command                    |
| `P`                   | Pin or unpin                            |
| `E`                   | Edit the host in the config             |
| `N`                   | Add a host                              |
| `R`                   | Read the config again and check again   |
| `Esc`                 | Clear the filter                        |
