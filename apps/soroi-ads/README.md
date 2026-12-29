# Ads

The companion of [Soroi Ads](https://campaigns.soroi.dev) for social media. Your own Claude Code looks for threads
where your product helps and drafts the replies. You approve them here, and they go out from your own accounts in the
[Rove](../rove) browser.

![What waits for approval](docs/queue.png)

- **To approve**: each thread with the reason it fits and a draft you can edit. `Ctrl Enter` approves it. A text you
  did not approve is never posted.
- **Activity**: every run with its steps, live while it works, and what was sent or skipped.
- **Every day**: pick a time in Settings, or click "Look now". It works from the tray, also with the window closed.
- **Accounts and the brief** live in Soroi Ads on the web: which accounts you have, what to look for and how you write.

## What you need

- Claude Code, signed in. Ads uses that login and never an API key.
- Rove, with Claude Code connected in `rove://settings`, and signed in to your accounts there.

Many networks do not allow automated posting and can close an account for it. Ads does not hide what it does. It does not
like, follow or send messages, and it stops when a site shows a CAPTCHA or asks to sign in. Hacker News does not allow text
written by AI, so its threads only open for you to answer.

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
- While it posts, it can only type the text you approved, on the page of that thread. It stops when the page goes to
  another site.
- The server says only that work is due. The prompts are in the app (`src/prompts.rs`).

Each approved text goes out once. When Ads cannot tell if it was sent, it asks you to look, and posts nothing more on that
network until you did.

## Files

| File                                     | Holds                                                     |
| ---------------------------------------- | --------------------------------------------------------- |
| `~/.config/soroi-ads/settings`           | Theme, server, Claude Code login, and if it works         |
| `~/.config/soroi-ads/account`            | The Soroi server, API token, workspace and e-mail (0600)  |
| `~/.cache/soroi-ads/texts.json`          | Texts you changed and did not approve yet                 |
| `$XDG_RUNTIME_DIR/soroi-ads-status.json` | What it works on now, for the window                      |
