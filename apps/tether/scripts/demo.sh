#!/usr/bin/env bash
# Output for screenshots: colors, styles, ligatures, box drawing and emoji. Waits so the shot catches it.
e=$'\e'
printf '%s[38;5;246m~/code/tether%s[0m on %s[35mmain%s[0m\n' "$e" "$e" "$e" "$e"
printf '%s[32m❯%s[0m cargo test\n' "$e" "$e"
printf '   Compiling %s[1mtether%s[0m v0.1.0\n' "$e" "$e"
printf '    %s[1;32mFinished%s[0m test profile in 3.21s\n' "$e" "$e"
printf 'test keys::dead_tilde_twice_types_tilde_in_every_mode ... %s[32mok%s[0m\n' "$e" "$e"
printf 'test result: %s[32mok%s[0m. 31 passed; 0 failed\n\n' "$e" "$e"
for i in 0 1 2 3 4 5 6 7; do printf '%s[4%sm   %s[0m' "$e" "$i" "$e"; done; echo
for i in 0 1 2 3 4 5 6 7; do printf '%s[10%sm   %s[0m' "$e" "$i" "$e"; done; echo
for i in $(seq 0 4 255); do printf '%s[48;2;%d;%d;%dm %s[0m' "$e" "$i" "$((255-i))" 160 "$e"; done; echo
printf '%s[1mbold%s[0m %s[3mitalic%s[0m %s[4munderline%s[0m %s[4:3m%s[58;2;235;111;146mundercurl%s[0m %s[9mstrike%s[0m %s[2mdim%s[0m %s[7mreverse%s[0m\n' "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e"
echo 'ligatures: => -> != === <= >= :: |> www ~ ~~'
echo 'unicode: õäöü šž ✓ λ → ★ 日本語 🦀 🚀'
echo '╭──────────┬──────────╮'
echo '│ box      │ drawing  │'
echo '├──────────┼──────────┤'
echo '│ ▁▂▃▄▅▆▇█ │ ░▒▓ ⣿⡇⠄  │'
echo '╰──────────┴──────────╯'
printf 'link: %s]8;;https://soroi.dev%s\\soroi.dev%s]8;;%s\\\n' "$e" "$e" "$e" "$e"
printf '%s[32m❯%s[0m ' "$e" "$e"
sleep 60
