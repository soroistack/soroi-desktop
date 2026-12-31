# soroi-mcp

An MCP server that gives your AI app the Soroi Desktop apps on this computer. Any app that speaks
MCP works: Claude, Codex, Cursor, Gemini CLI and others. Ask in a chat:

- "find my tax pdf in Downloads" (Burrow)
- "check what's using my space and what we could clear" (Headroom, then Burrow's trash)
- "update my apps" (Upkeep checks, then opens its Updates page for you to start)
- "add a Dispatch task: fix the login page in ~/Code/site", "archive the finished chats" (Dispatch)
- "find the scene in this movie where ..." (subtitles and frames of a video, then Matinee plays it)
- "describe this project's API", "run the checkout flow and find out why it fails" (Roundtrip)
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

After a crash, the next start sends a report to the Soroi team. `crash_reports = false` in
`~/.config/soroi-mcp/settings` turns that off.

## A new app

Add its tools to `TOOLS` in `src/tools.rs` and a branch to `call`. A tool that needs a flag the
app got in a later version sets `since`, so older installs do not list it.
