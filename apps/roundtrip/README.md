# Roundtrip

See your project's HTTP API and try it. Your AI agent reads the code, writes down every endpoint and
keeps the page up to date. You send calls, try odd inputs and watch whole flows run.

![Roundtrip shows a flow through the API of a café](docs/flow.png)

- **Endpoints** by group, with their params, body fields, answers and the line in the code.
- **Cases**: inputs worth a try, each with the status it should give. One key sends them all.
- **Flows**: what happens when somebody buys a coffee, call by call, and what the API does inside.
  Run one, and each step keeps what the next one needs.
- **Up to date**: when a route file changes, the page says so until your agent looked at it.
- **Signs in by itself**: when a call lacks its token, Roundtrip calls your login endpoint first.
- **Asks first** before a call changes data on a live server. Agents cannot send those at all.
- **On this computer**: values and answers stay here. Secret values never go into the kept calls.

![An endpoint with its cases, body and answer](docs/endpoint.png)

## Install

```
yay -S soroi-roundtrip-bin
```

Debian and Ubuntu: `sudo apt install soroi-roundtrip` from the Soroi apt repository. macOS:
`brew install soroistack/soroi-desktop/roundtrip`.

`roundtrip --demo` opens a made-up café with a server that really answers.

## Describe a project

Paste this into Claude Code, or another agent, in the project folder:

```
Describe this project's API in Roundtrip. Run `roundtrip --guide` and follow it: every endpoint with
its inputs, cases and answers, and flows for the main things people do with the API.
```

A project with an OpenAPI 3 file in JSON can start with `roundtrip --import openapi.json`.

To keep it up to date without asking, add a Stop hook that runs `roundtrip --hook` to your Claude Code
settings. When the agent changed route files, the hook asks it to update Roundtrip before it ends.

## Keys

? or F1 shows them in the app.

| Key            | Does                                 |
| -------------- | ------------------------------------ |
| Ctrl Enter     | Sends the call, or runs the flow     |
| A              | Sends every case                     |
| Up, Down, J, K | Next or previous in the list         |
| Left, Right    | Case of an endpoint, step of a flow  |
| 1, 2, 3        | Answer, headers, description         |
| C              | Copies the call as curl              |
| /, Ctrl F      | Search                               |
| Ctrl O         | Projects                             |
| Ctrl E         | Servers                              |
| Esc            | Stops                                |

## Command line

`roundtrip --help` lists the commands for agents: `--save`, `--show`, `--check`, `--cases`, `--run`
and others. `--cases` and `--run` end with code 1 when an answer is not the expected one.

## Files

- `~/.config/roundtrip/settings`: one `key=value` per line.

  | Key             | Default  | Meaning                                      |
  | --------------- | -------- | -------------------------------------------- |
  | `theme`         | `system` | Color theme                                  |
  | `crash_reports` | `true`   | Sends a report to Soroi Monitor after a crash |
  | `project`       |          | The project that was open last               |

- `~/.local/share/roundtrip/<project>`: `api.json` is the description, `local.json` your values,
  servers and own cases, `calls.json` the last calls.

## Develop

```
cargo run -p roundtrip -- --demo
cargo test -p roundtrip
```
