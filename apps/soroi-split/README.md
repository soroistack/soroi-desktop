# Split

Your [Soroi Split](https://split.soroi.dev) groups in one window: groups on the left, the
expenses and activity of one group in the middle, balances and settle-up on the right. Sign in
with Soroi on the first start. Split keeps a copy of your groups on this computer, so it opens
fast and works offline. Changes made offline go to the web app when the connection is back.

![A group](docs/group.png)

- **Quick add**: type what it was for and the amount in the top row, pick who paid and how to
  split it, press Enter.
- **Full form** (Ctrl+N): more than one payer, split equally, by exact amounts, by percent or by
  shares, among everyone or only some people, with a live preview of each part.
- **Payments** (Ctrl+P), and **settle up**: the fewest payments that clear all debts, each one
  recorded with a click.
- **Groups**: create, rename and delete groups, add and remove people, link a person to a
  workspace member.
- **Activity**: who added or changed what, from the web app and from this app.
- **CSV** (Ctrl+E): every expense and payment of a group, with each person's part.
- **Receipts** come when the web app stores them. It does not yet.

Split holds no data of its own: the web app at split.soroi.dev is the source. An edit made here
on an expense that someone changed in the meantime is refused, and Split tells you why.

![The expense form](docs/expense.png)

## Use

```
soroi-split                     # the group with the newest expense
soroi-split --group "Trip"      # open a group by its name or id
soroi-split --demo              # made-up groups kept in memory, nothing saved or synced
```

| Key           | Does                                         |
| ------------- | -------------------------------------------- |
| Enter         | Adds the expense typed in the top row        |
| Ctrl+N        | Full expense form                            |
| Ctrl+P        | Record a payment                             |
| Ctrl+L        | Back to the top row                          |
| Alt+Up/Down   | Previous or next group                       |
| Ctrl+E        | Download the group as CSV                    |
| F5            | Sync now                                     |
| Esc           | Closes a form                                |

## Files

- `~/.local/share/soroi-split/state.json`: the local copy (groups, people, expenses, activity),
  the sync cursor and the changes that wait for the server.
- `~/.config/soroi-split/settings`: `theme` and `server`.
- `~/.config/soroi-split/account`: the Soroi server and API token, readable only by you.

## Develop

```
cargo run -p soroi-split -- --demo
cargo test -p soroi-split
# Against a Split dev server, with a desktop token from its /desktop sign-in:
SOROI_SPLIT_TEST_URL=http://split.soroi.localhost:3161 SOROI_SPLIT_TEST_TOKEN=sp_... \
  cargo test -p soroi-split -- --ignored
```
