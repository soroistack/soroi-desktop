# soroi-mcp

An MCP server that gives your AI app the Soroi Desktop apps on this computer. Any app that speaks
MCP works: Claude, Codex, Cursor, Gemini CLI and others. Ask in a chat:

- "find my tax pdf in Downloads" (Burrow)
- "check what's using my space and what we could clear" (Headroom, then Burrow's trash)
- "update my apps" (Upkeep checks, then opens its Updates page for you to start)
- "add a Dispatch task: fix the login page in ~/Code/site" (Dispatch)
- "find the scene in this movie where ..." (subtitles and frames of a video, then Matinee plays it)
- "which dev servers run?", "what did the signup mail say?", "start a timer for Website"

Each tool runs the app's own command line, like `burrow --find` or `headroom --print`. Apps that
are not installed add no tools. Tools that open a window show it on your screen; nothing is
installed or deleted without you.

## Add it to your AI app

Claude Code:

```
claude mcp add --scope user soroi-desktop -- soroi-mcp
```

Claude Desktop, in `claude_desktop_config.json`:

```json
{ "mcpServers": { "soroi-desktop": { "command": "soroi-mcp" } } }
```

Codex:

```
codex mcp add soroi-desktop -- soroi-mcp
```

Other apps: add a stdio server with the command `soroi-mcp`.

The video tools need `ffmpeg`.

## From the Claude app on your phone or the web

The Claude app reaches this computer through your Soroi account. This computer only calls out to
Soroi over HTTPS. It opens no port.

- It is off until you turn it on, in Tailor on the Claude page or with `soroi-mcp remote on`. Your
  browser opens: compare the code and connect. After a restart it is off again.
- Nothing works until you allow it, tool by tool. Tools that read are apart from tools that change.
- Tools that take a path work only in the folders you share, and never on hidden files. A search
  looks through the whole computer first, and only results in those folders go out.
- In Soroi Account, MCP, you pick which agent may use the computer: off, read, or read and change.
- `tether_open` and `dispatch_add_task` can run any command, so nobody can allow them here.
- Every request that arrives is in the log on the Claude page, also a refused one.
- `soroi-mcp remote off`, or the switch in Tailor, cuts it at once and deletes the key. "Cut access"
  in Soroi Account does the same from another device.

This computer checks every request itself, so Soroi can pass requests on but cannot allow more.
`soroi-mcp remote` lists the commands. Settings are in `~/.config/soroi-mcp/remote.json`, the log is
in `~/.local/state/soroi-mcp`.

## A new app

Add its tools to `TOOLS` in `src/tools.rs` and a branch to `call`. A tool that needs a flag the
app got in a later version sets `since`, so older installs do not list it. `remote` says what the
tool may do for an agent on another device, and `changes` keeps reading apart from changing.
