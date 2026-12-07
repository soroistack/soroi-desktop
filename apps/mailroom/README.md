# Mailroom

Catches the mail your local apps send over SMTP and keeps it, so you can read it instead of
sending it. Like [Mailpit](https://mailpit.axllent.org), as a desktop app.

![Mailroom with a caught order mail](docs/mail.png)

- **Same port as Mailpit**: SMTP on `127.0.0.1:1025`, so an app set up for Mailpit needs no
  change. Any user name and password work, and every sender and recipient is taken. Nothing is
  ever sent on.
- **See it as the reader does**: the Preview tab draws the HTML with its styles, tables and
  images, like a mail app. Mailroom has its own HTML engine ([Blitz](https://github.com/DioxusLabs/blitz)),
  so it needs no browser or web view. It loads remote images too. Click a link to open it in
  the browser.
- **Read it**: sender, recipients (Bcc too: envelope recipients that are not in To or Cc), the
  text, the HTML source, every header and the whole source. A mail with only HTML shows its
  text in the Text tab. When an app sends HTML code as the text part, the Text tab says so.
- **Open in browser**: the HTML as sent, with its inline `cid:` images, from a file. Click an
  attachment to open it, or the arrow to save it to Downloads.
- **Search**: words match the sender, recipients, subject and text. `from:`, `to:`, `subject:`
  look in one field, `is:read`, `is:unread` and `has:attachment` filter, `-word` excludes.
- **Mailpit API**: tests that read mail from Mailpit's API read it from Mailroom too (see below).
- **Keep catching when closed**: the switch in the top bar runs `mailroom --serve` as a systemd
  user service (a LaunchAgent on macOS). The window then shows the same mail.
- **Themes**: the same as the other Soroi Desktop apps. *System* follows your GTK theme.

Mail stays on this computer in `~/.local/share/mailroom/mail`: one `.eml` file per mail as it
came in, and a small `.json` file with the envelope and the read flag. Only the newest 500 mails
are kept.

## Point an app at it

Set the app's mail server to `smtp://127.0.0.1:1025`. Any user name and password work.
Mailroom has no TLS, so turn off STARTTLS and SSL in the app.

## Mailpit API

HTTP on `127.0.0.1:8025`, with Mailpit's paths and JSON field names:

| Request                                  | Answer                                           |
| ---------------------------------------- | ------------------------------------------------ |
| `GET /api/v1/messages?start=0&limit=50`  | Newest first: `total`, `unread`, `messages`      |
| `GET /api/v1/search?query=to:ann`        | The same, for mail that matches the search       |
| `GET /api/v1/message/<id>`               | One mail with `Text`, `HTML`, `Attachments`. Marks it read |
| `GET /api/v1/message/latest`             | The newest mail                                  |
| `GET /api/v1/message/<id>/raw`           | The source                                       |
| `GET /api/v1/message/<id>/headers`       | Every header, as lists                           |
| `GET /api/v1/message/<id>/part/<part>`   | An attachment or inline image                    |
| `PUT /api/v1/messages`                   | `{"IDs": [...], "Read": true}`. No IDs: all      |
| `DELETE /api/v1/messages`                | `{"IDs": [...]}`. No IDs: all                    |
| `DELETE /api/v1/search?query=...`        | Deletes the mail that matches                    |
| `GET /view/<id>.html`, `.txt`, `.raw`    | The mail for a browser                           |
| `GET /api/v1/info`                       | Version and counts                               |

Tags, the web UI, POP3, relay and chaos testing are not there.

## Settings

`~/.config/mailroom/settings`, one `key=value` per line:

| Key     | Default          | Meaning                                         |
| ------- | ---------------- | ----------------------------------------------- |
| `theme` | `system`         | The theme                                       |
| `smtp`  | `127.0.0.1:1025` | Where apps send mail                            |
| `http`  | `127.0.0.1:8025` | The Mailpit API. Empty turns it off             |
| `keep`  | `500`            | The newest mails to keep. `0` keeps all         |

When Mailpit or another program holds a port, the top bar says so. Stop it and click
**Try again**. When another Mailroom holds it (the service or a second window), the window just
shows the mail that one catches.

## In a terminal

```
mailroom --serve    # catch mail without a window
mailroom --list     # one line per mail
mailroom --json     # for scripts
mailroom --clear    # delete every mail
```

## Install

```
yay -S soroi-mailroom-bin    # prebuilt
yay -S soroi-mailroom        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh mailroom
```

## Develop

```
cargo run -p mailroom                 # your mail
cargo run -p mailroom -- --demo       # made-up mail, for screenshots. Does not listen
cargo test -p mailroom
```

The tests run a real SMTP session and the API against a temp folder.

## Keys

| Key                     | Action                         |
| ----------------------- | ------------------------------ |
| `/` or `Ctrl F`         | Search                         |
| `↑` `↓` or `J` `K`      | Select a mail                  |
| `Enter` or `O`          | Open in browser                |
| `1` to `5`, `←` `→`     | Preview, Text, HTML, Headers, Source |
| `U`                     | Mark read or unread            |
| `D` or `Delete`         | Delete                         |
| `Esc`                   | Clear the search               |
