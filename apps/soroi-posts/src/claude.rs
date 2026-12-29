//! The person's Claude Code: its logins, the Rove connection of a login, and how a run starts.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    /// "claude", or the folder's name like "claude-personal".
    pub name: String,
    /// `CLAUDE_CONFIG_DIR`. None: plain `claude`.
    pub dir: Option<PathBuf>,
    pub email: String,
    /// The command of the `rove` MCP server, as Rove's settings added it to this login.
    pub rove: Option<Vec<String>>,
}

impl Login {
    fn read(name: &str, dir: Option<PathBuf>, home: &Path) -> Option<Login> {
        let file = dir.clone().unwrap_or_else(|| home.to_path_buf()).join(".claude.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
        let email = v["oauthAccount"]["emailAddress"].as_str()?.to_string();
        Some(Login { name: name.to_string(), dir, email, rove: rove_command(&v) })
    }
}

fn rove_command(config: &Value) -> Option<Vec<String>> {
    let server = &config["mcpServers"]["rove"];
    let program = server["command"].as_str()?.to_string();
    let args = server["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(str::to_string));
    Some(std::iter::once(program).chain(args).collect())
}

/// Plain `claude` and every `~/.claude-*` folder with a login.
pub fn logins() -> Vec<Login> {
    let Some(home) = dirs::home_dir() else { return Vec::new() };
    let mut out: Vec<Login> = Login::read("claude", None, &home).into_iter().collect();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&home)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".claude-")))
        .collect();
    dirs.sort();
    out.extend(dirs.into_iter().filter_map(|d| {
        let name = d.file_name()?.to_string_lossy().trim_start_matches('.').to_string();
        Login::read(&name, Some(d), &home)
    }));
    out
}

/// The login picked in Settings, else the first one that Rove is connected to.
pub fn pick(name: &str) -> Result<Login, String> {
    let all = logins();
    let login = all.iter().find(|l| l.name == name).or_else(|| all.iter().find(|l| l.rove.is_some()));
    match login {
        Some(l) if l.rove.is_some() => Ok(l.clone()),
        _ if all.is_empty() => Err("Sign in to Claude Code first".into()),
        _ => Err("Connect Claude Code in Rove's settings first".into()),
    }
}

fn program() -> PathBuf {
    let local = dirs::home_dir().map(|h| h.join(".local/bin/claude")).filter(|p| p.is_file());
    // A tray that starts at login may have a PATH without ~/.local/bin.
    local.unwrap_or_else(|| "claude".into())
}

/// What Claude may use besides this app's own tools.
pub enum Tools {
    WebSearch,
    None,
}

/// Starts Claude Code on the person's own login. It gets only the tools of `soroi-posts --mcp` and maybe
/// web search: no files, no shell and no other MCP servers, because it reads pages that strangers wrote.
pub fn start(login: &Login, prompt: &str, mcp: &Value, tools: Tools, out: &Path) -> Result<Child, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let server = json!({ "mcpServers": { "posts": { "command": exe, "args": ["--mcp", mcp.to_string()] } } });
    let built_in = match tools {
        Tools::WebSearch => "WebSearch",
        Tools::None => "",
    };
    let dir = dirs::cache_dir().ok_or("No cache folder.")?.join("soroi-posts").join("claude");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let errors = file.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(program());
    match &login.dir {
        Some(d) => cmd.env("CLAUDE_CONFIG_DIR", d),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    };
    cmd.args(["-p", prompt, "--output-format", "json", "--no-session-persistence", "--restricted"])
        .args(["--disable-slash-commands", "--strict-mcp-config", "--mcp-config", &server.to_string()])
        .args(["--tools", built_in, "--permission-mode", "dontAsk", "--allowedTools", "mcp__posts"])
        .args(Some(built_in).filter(|t| !t.is_empty()))
        // Claude Code prefers an API key over the login, and it does not start inside another session.
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        // The person's own coding rules have nothing to do with this work.
        .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")
        .env("MCP_CONNECTION_NONBLOCKING", "0")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(errors);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group, so Stop also ends the MCP servers.
        cmd.process_group(0);
        // SAFETY: prctl only sets a flag of the new child before exec.
        #[cfg(target_os = "linux")]
        unsafe {
            cmd.pre_exec(|| {
                // A tray that ends must not leave a Claude behind that nobody can see or stop.
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
    }
    cmd.spawn().map_err(|e| format!("Cannot start Claude Code: {e}"))
}

/// Why a run ended without a result, from Claude Code's own output.
pub fn reason(output: &str) -> String {
    let line = output.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
    let text = match serde_json::from_str::<Value>(line) {
        Ok(v) if v["is_error"] == true => v["result"].as_str().unwrap_or_default().to_string(),
        Ok(_) => String::new(),
        Err(_) => line.to_string(),
    };
    let text: String = text.trim().chars().take(300).collect();
    if text.is_empty() { "Claude stopped before it was done.".into() } else { format!("Claude stopped: {text}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_why_claude_stopped() {
        let limit = r#"{"type":"result","is_error":true,"result":"You've hit your limit · resets 3pm"}"#;
        assert_eq!(reason(limit), "Claude stopped: You've hit your limit · resets 3pm");
        assert_eq!(reason(r#"{"type":"result","is_error":false,"result":"Ok"}"#), "Claude stopped before it was done.");
        assert_eq!(reason("Invalid flag\n"), "Claude stopped: Invalid flag");
    }

    #[test]
    fn reads_the_rove_command_of_a_login() {
        let config = json!({ "mcpServers": { "rove": { "command": "/usr/bin/rove", "args": ["mcp", "--key", "k"] } } });
        assert_eq!(rove_command(&config).unwrap().join(" "), "/usr/bin/rove mcp --key k");
        assert_eq!(rove_command(&json!({})), None);
    }
}
