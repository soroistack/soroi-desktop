//! Shell integration: bash, zsh and fish report prompts (OSC 133) and the working folder (OSC 7).
//! It loads without changes to the user's files, like Kitty's: bash gets an rc file that sources
//! `~/.bashrc` first, zsh a `ZDOTDIR` that loads the real one, fish a `vendor_conf.d` script.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

const BASH: &str = r#"# Tether shell integration for bash. Loaded by `bash --rcfile`; your own ~/.bashrc runs first.
if [ -n "$TETHER_BASH_LOGIN" ]; then
    unset TETHER_BASH_LOGIN
    for f in ~/.bash_profile ~/.bash_login ~/.profile; do [ -r "$f" ] && { . "$f"; break; }; done
else
    [ -r ~/.bashrc ] && . ~/.bashrc
fi
if [[ $- == *i* ]] && [ -z "$_TETHER_DONE" ]; then
    _TETHER_DONE=1
    _tether_ran=""
    _tether_prompt() {
        local code=$?
        [ -n "$_tether_ran" ] && printf '\e]133;D;%s\a' "$code"
        _tether_ran=1
        printf '\e]7;file://%s%s\a' "${HOSTNAME:-localhost}" "$PWD"
        case "$PS1" in *'133;A'*) ;; *) PS1='\[\e]133;A\a\]'"$PS1"'\[\e]133;B\a\]' ;; esac
        return $code
    }
    PS0='\[\e]133;C\a\]'"$PS0"
    if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
        PROMPT_COMMAND+=('_tether_prompt')
    else
        PROMPT_COMMAND="${PROMPT_COMMAND:+$PROMPT_COMMAND; }_tether_prompt"
    fi
fi
"#;

const ZSHENV: &str = r#"# Tether shell integration for zsh. Puts ZDOTDIR back and loads your own .zshenv.
if [ -n "$TETHER_ORIG_ZDOTDIR" ]; then ZDOTDIR="$TETHER_ORIG_ZDOTDIR"; else unset ZDOTDIR; fi
unset TETHER_ORIG_ZDOTDIR
_tether_zdot="${ZDOTDIR:-$HOME}"
[ -r "$_tether_zdot/.zshenv" ] && . "$_tether_zdot/.zshenv"
unset _tether_zdot
if [[ -o interactive ]]; then
    autoload -Uz add-zsh-hook
    _tether_ran=""
    _tether_precmd() {
        local code=$?
        [ -n "$_tether_ran" ] && printf '\e]133;D;%s\a' "$code"
        _tether_ran=""
        printf '\e]7;file://%s%s\a' "${HOST:-localhost}" "$PWD"
        [[ "$PS1" == *'133;A'* ]] || PS1=$'%{\e]133;A\a%}'"$PS1"$'%{\e]133;B\a%}'
    }
    _tether_preexec() { _tether_ran=1; printf '\e]133;C\a'; }
    add-zsh-hook precmd _tether_precmd
    add-zsh-hook preexec _tether_preexec
fi
"#;

const FISH: &str = r#"# Tether shell integration for fish.
status is-interactive; or exit
function _tether_prompt --on-event fish_prompt
    set -l code $status
    if set -q _tether_ran; printf '\e]133;D;%s\a' $code; set -e _tether_ran; end
    printf '\e]7;file://%s%s\a' (hostname) "$PWD"
    printf '\e]133;A\a'
end
function _tether_preexec --on-event fish_preexec
    set -g _tether_ran 1
    printf '\e]133;C\a'
end
functions -q fish_prompt; and functions -c fish_prompt _tether_orig_prompt; and function fish_prompt
    _tether_orig_prompt
    printf '\e]133;B\a'
end
"#;

fn dir() -> Option<PathBuf> {
    let base = dirs::runtime_dir().or_else(dirs::cache_dir)?;
    let d = base.join("tether").join("shell-integration");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

fn write(path: &Path, text: &str) -> Option<()> {
    if std::fs::read_to_string(path).ok().as_deref() != Some(text) {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).ok()?;
        }
        std::fs::write(path, text).ok()?;
    }
    Some(())
}

/// Adds the integration to a shell's arguments and environment. False when the shell is unknown.
pub fn inject(program: &str, args: &mut Vec<String>, env: &mut HashMap<String, String>) -> bool {
    let name = Path::new(program)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .trim_start_matches('-');
    let Some(d) = dir() else { return false };
    match name {
        "bash" => {
            let rc = d.join("bashrc");
            if write(&rc, BASH).is_none() {
                return false;
            }
            args.extend([
                "--rcfile".into(),
                rc.to_string_lossy().into_owned(),
                "-i".into(),
            ]);
            true
        }
        "zsh" => {
            let zd = d.join("zsh");
            if write(&zd.join(".zshenv"), ZSHENV).is_none() {
                return false;
            }
            if let Ok(orig) = std::env::var("ZDOTDIR") {
                env.insert("TETHER_ORIG_ZDOTDIR".into(), orig);
            }
            env.insert("ZDOTDIR".into(), zd.to_string_lossy().into_owned());
            true
        }
        "fish" => {
            let fd = d.join("fish");
            if write(
                &fd.join("fish").join("vendor_conf.d").join("tether.fish"),
                FISH,
            )
            .is_none()
            {
                return false;
            }
            let old = std::env::var("XDG_DATA_DIRS")
                .unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
            env.insert(
                "XDG_DATA_DIRS".into(),
                format!("{}:{old}", fd.to_string_lossy()),
            );
            true
        }
        _ => false,
    }
}
