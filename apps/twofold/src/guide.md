# Twofold: how to show a person what you changed

Twofold puts the old and the new version next to each other, marks the part that changed, and takes the person from one
change to the next. You write the list of changes as a JSON file. Each side is a web page, a picture, or a program or
game that runs in the pane.

## Steps

1. List what a person can see of your change. One item for each thing to look at, never one for each file. The text of a
   task or a checklist makes good titles.
2. Get both versions to run. For the old one, a second worktree at the merge base is best:
   `git worktree add --detach <folder> $(git merge-base HEAD origin/main)`. Start its server on another port, or build it.
3. Write the review outside the repository, for example `~/.cache/twofold/<task>.json`.
4. Run `twofold --check <file> <folder>`. It opens every change without a window, says what is wrong, and saves a picture
   of each one. **Look at the pictures.** Both sides must show the change with real data, not a spinner or a login form.
5. Give the person the command `twofold <file>`, with one line for each change.
   They tell you in the chat what to change.

## A review

```json
{
  "title": "Checkout with a voucher",
  "before": "http://localhost:3000",
  "after": "http://localhost:3001",
  "items": [
    { "title": "The pay button shows the total", "path": "/checkout?order=1184", "selector": "#pay" },
    {
      "title": "The menu opens on a phone",
      "description": "It stayed closed under 400 pixels.",
      "path": "/",
      "width": 390,
      "actions": [{ "click": ".menu-button" }],
      "selector": [{ "css": "nav", "label": "Now it opens" }]
    },
    { "title": "New voucher page", "before": false, "after": "/vouchers", "selector": "main form" },
    { "title": "Receipt", "before": "old/receipt.png", "after": "new/receipt.png" },
    {
      "title": "The player jumps higher",
      "description": "Press Space.",
      "before": { "run": "../game-old/target/release/game --level 3" },
      "after": { "run": "target/release/game --level 3", "dir": "/home/mari/game" },
      "size": [1280, 720]
    }
  ]
}
```

A path starts at the folder of the review, or at `~`.

| Field of an item | What it is |
| --- | --- |
| `title` | What changed, in the words of the person |
| `description` | What to look at or try, one or two sentences |
| `checks` | A list of things to check here, instead of a description |
| `before`, `after` | An address, a path of the site, a picture, or an object with the fields below. `false`: it does not exist on this side |
| `path`, `url` | The page. It is the same for both sides unless a side has its own |
| `image` | A picture: PNG, JPEG, WebP, GIF or BMP |
| `run`, `dir`, `env` | A shell command, its folder and its variables |
| `size` | `[width, height]` of the window of a program |
| `selector` | The part that changed on a page: a CSS selector, `{ "css", "label" }`, or a list of them. Take the smallest part |
| `region` | The part that changed in a picture or a program: `[x, y, width, height]` in its pixels, an object with these names and a `label`, or a list |
| `actions` | Steps after the page loads: `{ "click": css, "text": "only with this text" }`, `{ "fill": css, "value": "..." }`, `{ "blur": css }`, `{ "waitFor": css }`, `{ "wait": ms }`, `{ "back": true }` for the Back button of a browser. `"optional": true` skips a step that finds nothing. The steps go on in the next page when a click opens one: put a `waitFor` for something on that page after the click |
| `width` | Lays the page out this wide. 390 is a phone |
| `storage` | Local storage of the page. A key that starts with `session:` goes to session storage |
| `colorScheme` | `light` or `dark` |
| `design` | A picture of the design. D shows it in place of the old version |
| `note` | Only inside `before` or `after`: words on that pane |

A side can hold any of these fields itself, and then it wins over the item. Without a selector or a region, Twofold marks
the differences between two pictures by itself. On a page or in a program nothing is marked then.

## Servers

`"serve": "./start.sh"` next to `items` starts what the pages need. It is a shell command that runs in the folder of the
review. Twofold runs it when the review opens, waits up to 60 seconds until the pages answer, and stops it when the
review closes. Use it when the servers may be gone by the time the person looks.

- The command stays in the foreground. For two servers: `"serve": "./old.sh & ./new.sh & wait"`.
- A port that is in use already is fine: the pages then come from the server that has it.
- Give the person `twofold <file>` and never a script around it.

## Pages behind a login

Each side has its own browser with its own cookies. Two ways in:

- `"login": { "user": "...", "password": "..." }` next to `items`. The person logs in once on each side: the two values are
  above the panes, one click copies them. Use a test user, never the account of a person.
- `"auth": { "cookies": "jar.txt", "refresh": "./login.sh" }` logs in by itself. The jar is a cookie file of curl. When a
  page ends on an address that matches `loggedOut` (a pattern, `login` if you leave it out), `refresh` runs with the path of
  the jar in `BA_JAR` and the page opens again.

In both, `{ "before": ..., "after": ... }` gives each side its own value.

## Programs and games

- They get a Wayland display of their own in the pane. A program that only knows X11 does not work.
- Both must start in the same state, or the person compares two different things. Give them the same level, seed and save
  file, and a data folder each: `"env": { "XDG_DATA_HOME": "/tmp/old-data" }`.
- Build first. `run` starts the finished program, so the pane does not wait for a compiler.
- The person plays both at once: with "Act on both", every key and click goes to both sides.
