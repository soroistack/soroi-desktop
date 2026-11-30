# Moorings

Which dev servers run on this computer, and what each port shows. For the moments when five
projects are up and you no longer know which one is on 3001.

![Moorings server list](docs/servers.png)

- **Every server you started**: Node, Bun, Deno, PHP, Python, Ruby, Java, Rust, Go and others, and
  the published ports of Docker containers. A server with several ports is one row.
- **What it is**: the repository, the folder in a monorepo, the Git worktree and branch, and the tool
  (Vite, Next.js, TanStack Start, Laravel, Django and more).
- **What it shows**: the page title, favicon and HTTP status of each port. A server that redirects
  to a virtual host, like `shop.test:3000`, shows under that address.
- **State**: a colored dot for each server. Teal answers, gold is a 4xx, red is a 5xx or no answer.
- **Details**: every port, whether the network can reach it, the process tree, CPU, memory, uptime
  and folder. Click a value to copy it.
- **Actions**: open the page, copy the URL, open the folder or a terminal in it, stop the server.
  Stop asks for a second press and ends the whole process tree with SIGTERM. A server that ignores
  it can be stopped by force.
- **All ports**: one switch adds databases, system services and desktop apps.
- **Themes**: the same as Lookout. *System* follows your GTK theme.

Moorings reads `/proc`, so it needs no root and no daemon. It looks for servers every two seconds.
It asks your dev servers and containers for `/` and the favicon when they appear, again every few
seconds while a page does not answer, and once a minute while the window has the focus. It follows
redirects on the same port only, and never sends anything to system services.

## In a terminal

```
moorings --list            # one line per server
moorings --list --all      # with system services
moorings --json            # for scripts: URL, state, title, worktree, PIDs
```

## Install

```
yay -S soroi-moorings-bin    # prebuilt
yay -S soroi-moorings        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh moorings
```

## Develop

```
cargo run -p moorings                 # this computer
cargo run -p moorings -- --demo       # made-up servers, for screenshots
cargo test -p moorings
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland headless output.

## Keys

| Key                   | Action                                        |
| --------------------- | --------------------------------------------- |
| `/` or `Ctrl F`       | Filter by project, port, title or branch      |
| `↑` `↓` `PgUp` `PgDn` | Select a server                               |
| `Enter`               | Open its page                                 |
| `Ctrl C`              | Copy its URL                                  |
| `F`, `T`              | Open its folder, or a terminal there          |
| `Delete`, twice       | Stop it                                       |
| `A`                   | Show all ports, or dev servers only           |
| `R`                   | Ask every page again                          |
| `Esc`                 | Clear the filter                              |
