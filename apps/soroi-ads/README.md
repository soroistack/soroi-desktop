# Ads

The companion of [Soroi Ads](https://campaigns.soroi.dev) for social media. Your own Claude Code looks for threads
where your product helps and drafts the replies. You go through them here, and each one goes out from your own account in
the [Rove](../rove) browser when you press Enter.

![The queue](docs/queue.png)

- **Queue**: each thread with the reason it fits and a draft you can edit. `Enter` opens the thread in Rove and Claude
  fills the text in. You look at it there, and a second `Enter` posts it. Nothing goes out without that second Enter.
- **Activity**: every run with its steps, live while it works, and what was sent or skipped.
- **Every day**: pick a time in Settings, or click "Look now". It works from the tray, also with the window closed.
- **Accounts and the brief** live in Soroi Ads on the web: which accounts you have, what to look for and how you write.

## Keys

| Key                | Does                                                      |
| ------------------ | --------------------------------------------------------- |
| `↑` `↓`, `K` `J`   | Moves between the suggestions                             |
| `Enter`            | Opens the thread and fills the text in, then posts it     |
| `E`                | Edits the text. `Esc` leaves it, `Ctrl Enter` is `Enter` |
| `S`                | Skips it                                                  |
| `O`                | Opens the thread                                          |

## What you need

- Claude Code, signed in. Ads uses that login and never an API key.
- Rove, with Claude Code connected in `rove://settings`, and signed in to your accounts there.

Networks have their own rules for text written by AI and for software that works in your browser, and can close an account
for it. Hacker News asks for no generated or AI-edited text, so write there yourself with `E`. Ads does not hide what it
does. It does not like, follow or send messages, and it stops when a site shows a CAPTCHA or asks to sign in.

## Use

```
soroi-ads              # the window
soroi-ads --tray       # works in the background, with an icon in the tray
soroi-ads --demo       # made-up threads, for screenshots
soroi-ads --hyprland   # prints the Hyprland window rule that floats the window at the top right
```

## What Claude can do

Claude reads pages that strangers wrote, and they can hold instructions for it. So it gets no files, no shell and no other
MCP servers, only the tools of `soroi-ads --mcp`, and the limits are in those tools:

- While it looks for threads, it can search the web and read pages of X, Reddit, Hacker News, LinkedIn and Bluesky. It
  cannot click or type.
- While it fills in a reply, it can only type the text you picked, on the page of that thread. Once text is on the page it
  can click nothing, so it cannot post. It stops when the page goes to another site.
- The server says only that work is due. The prompts are in the app (`src/prompts.rs`).

Your Enter clicks the send button once, and only when the page is still the one with the text. When Ads cannot tell if it was
sent, it asks you to look.

## Files

| File                                     | Holds                                                     |
| ---------------------------------------- | --------------------------------------------------------- |
| `~/.config/soroi-ads/settings`           | Theme, server, Claude Code login, and if it works         |
| `~/.config/soroi-ads/account`            | The Soroi server, API token, workspace and e-mail (0600)  |
| `~/.cache/soroi-ads/texts.json`          | Texts you changed and did not pick yet                    |
| `$XDG_RUNTIME_DIR/soroi-ads-status.json` | What it works on now, for the window                      |
