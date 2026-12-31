# Posts

The companion of [Soroi Posts](https://posts.soroi.dev). Your own Claude Code looks for threads where one of your brands helps
and drafts replies. You go through them here, and each one goes out from that brand's account in the [Rove](../rove) browser
when you press Enter.

![The queue](docs/queue.png)

- **Queue**: one thread at a time, the reason it fits and a draft you can edit. The account and the button have the color of
  the brand, so you always see who answers. The icons above are the other threads.
  `Enter` opens the page in Rove and Claude fills it in. You look at it there, and a second `Enter` posts it. Nothing goes
  out without that second Enter.
- **One Rove per brand**: every brand has its own Rove window with its own logins. Posts never uses your own Rove, where your
  personal accounts are. Before it reads a network, fills a page in or posts, it opens your account page there and compares
  the name with the brand's account. When they differ, or it cannot tell, it does nothing and says so.
- **Activity**: every run with its steps, live while it works, and what was sent or skipped.
- **Every day**: pick a time in Settings, or click "Look now". It works from the tray, also with the window closed.
- **Brands** live in Soroi Posts on the web: the accounts of each one, what to look for and how it writes.

## Keys

| Key                | Does                                                      |
| ------------------ | --------------------------------------------------------- |
| `←` `→`, `K` `J`   | Moves between the suggestions, like `↑` `↓`               |
| `Enter`            | Opens the thread and fills the text in, then posts it     |
| `E`                | Edits the text. `Esc` leaves it, `Ctrl Enter` is `Enter` |
| `S`                | Skips it                                                  |
| `O`                | Opens the thread                                          |

## What you need

- Claude Code, signed in. Posts uses that login and never an API key.
- Rove, with Claude Code connected in `rove://settings`.
- Each brand signed in once: Settings, Brands, "Sign in" opens its Rove window.

Networks have their own rules for text written by AI and for software that works in your browser, and can close an account
for it. Hacker News asks for no generated or AI-edited text, so write there yourself with `E`. Posts does not hide what it
does. It does not like, follow or send messages, and it stops when a site shows a CAPTCHA or asks to sign in.

## Use

```
soroi-posts              # the window
soroi-posts --tray       # works in the background, with an icon in the tray
soroi-posts --demo       # made-up threads, for screenshots
soroi-posts --hyprland   # prints the Hyprland window rule that floats the window at the top right
```

## What Claude can do

Claude reads pages that strangers wrote, and they can hold instructions for it. So it gets no files, no shell and no other
MCP servers, only the tools of `soroi-posts --mcp`, and the limits are in those tools:

- While it looks for threads, it can search the web and read pages of X, Reddit, Hacker News, Bluesky,
  Instagram and Facebook. It cannot click or type.
- While it fills one in, it can only type the text you picked, on that page. Once text is on the page it can click nothing, so
  it cannot post. It stops when the page goes to another site.
- The server says only that work is due. The prompts are in the app (`src/prompts.rs`).

Your Enter clicks the send button once, and only when the page is still the one with the text and the brand's account is
still signed in. When Posts cannot tell if it was
sent, it asks you to look.

## Files

| File                                       | Holds                                                     |
| ------------------------------------------ | --------------------------------------------------------- |
| `~/.config/soroi-posts/settings`           | Theme, server, Claude Code login, and if it works         |
| `~/.config/soroi-posts/account`            | The Soroi server, API token, workspace and e-mail (0600)  |
| `~/.cache/soroi-posts/texts.json`          | Texts you changed and did not pick yet                    |
| `$XDG_RUNTIME_DIR/soroi-posts-status.json` | What it works on now, for the window                      |
