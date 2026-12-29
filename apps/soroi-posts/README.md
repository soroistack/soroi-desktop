# Posts

The companion of [Soroi Posts](https://posts.soroi.dev). It sends the posts you made there to your own profiles, and your own
Claude Code looks for threads where your product helps and drafts replies. You go through all of it here, and each one goes
out from your own account in the [Rove](../rove) browser when you press Enter.

![The queue](docs/queue.png)

- **Queue**: your posts with their pictures, and each thread with the reason it fits and a draft. You can edit every text.
  `Enter` opens the page in Rove and Claude fills it in. You look at it there, and a second `Enter` posts it. Nothing goes
  out without that second Enter.
- **Your own posts**: on the web, open "Publish" on a post and pick your Instagram, Facebook, X, Bluesky and LinkedIn
  accounts. Nothing has to be connected: each one goes out from the account you are signed in to in Rove.
- **Activity**: every run with its steps, live while it works, and what was sent or skipped.
- **Every day**: pick a time in Settings, or click "Look now". It works from the tray, also with the window closed.
- **Accounts and the brief** live in Soroi Posts on the web: which accounts you have, what to look for and how you write.

## Keys

| Key                | Does                                                      |
| ------------------ | --------------------------------------------------------- |
| `↑` `↓`, `K` `J`   | Moves between the suggestions                             |
| `Enter`            | Opens the thread and fills the text in, then posts it     |
| `E`                | Edits the text. `Esc` leaves it, `Ctrl Enter` is `Enter` |
| `S`                | Skips it                                                  |
| `O`                | Opens the thread                                          |

## What you need

- Claude Code, signed in. Posts uses that login and never an API key.
- Rove, with Claude Code connected in `rove://settings`, and signed in to your accounts there. For posts with a picture, also
  turn on "Add pictures to pages" under Claude Code.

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

- While it looks for threads, it can search the web and read pages of X, Reddit, Hacker News, LinkedIn, Bluesky,
  Instagram and Facebook. It cannot click or type.
- While it fills one in, it can only type the text you picked and add the picture of that post, on that page. Once text is on
  the page it can click nothing but a "Next" button, so it cannot post. It stops when the page goes to another site.
- The server says only that work is due. The prompts are in the app (`src/prompts.rs`).

Your Enter clicks the send button once, and only when the page is still the one with the text. When Posts cannot tell if it was
sent, it asks you to look.

## Files

| File                                       | Holds                                                     |
| ------------------------------------------ | --------------------------------------------------------- |
| `~/.config/soroi-posts/settings`           | Theme, server, Claude Code login, and if it works         |
| `~/.config/soroi-posts/account`            | The Soroi server, API token, workspace and e-mail (0600)  |
| `~/.cache/soroi-posts/texts.json`          | Texts you changed and did not pick yet                    |
| `$XDG_RUNTIME_DIR/soroi-posts-status.json` | What it works on now, for the window                      |
