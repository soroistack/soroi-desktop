//! The Exec key: quoting and field codes, as the Desktop Entry spec says.

/// Splits an Exec value into arguments and expands its field codes.
/// A launcher passes no files or URLs, so `%f %F %u %U` and the old codes expand to nothing.
pub fn argv(exec: &str, name: &str, icon: &str, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    for arg in split(exec) {
        match arg.as_str() {
            "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            "%i" => {
                if !icon.is_empty() {
                    out.push("--icon".into());
                    out.push(icon.into());
                }
            }
            _ => out.push(expand(&arg, name, path)),
        }
    }
    out
}

fn expand(arg: &str, name: &str, path: &str) -> String {
    let mut out = String::with_capacity(arg.len());
    let mut it = arg.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('%') => out.push('%'),
            Some('c') => out.push_str(name),
            Some('k') => out.push_str(path),
            _ => {}
        }
    }
    out
}

/// Splits on spaces outside double quotes. Inside quotes a backslash escapes `"`, `` ` ``, `$` and `\`.
pub fn split(exec: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut it = exec.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => {
                if let Some(&n) = it.peek()
                    && matches!(n, '"' | '`' | '$' | '\\')
                {
                    cur.push(n);
                    it.next();
                    continue;
                }
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if started || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            c => cur.push(c),
        }
    }
    if started || !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_codes_expand() {
        assert_eq!(argv("firefox %u", "Firefox", "firefox", "/a.desktop"), ["firefox"]);
        assert_eq!(argv("app --name=%c %F", "My App", "", ""), ["app", "--name=My App"]);
        assert_eq!(argv("app %i", "A", "app-icon", ""), ["app", "--icon", "app-icon"]);
        assert_eq!(argv("app %i", "A", "", ""), ["app"]);
        assert_eq!(argv("printf 100%%", "", "", ""), ["printf", "100%"]);
    }

    #[test]
    fn quotes_group_arguments() {
        assert_eq!(argv(r#"sh -c "echo \"hi there\" \$HOME""#, "", "", ""), ["sh", "-c", r#"echo "hi there" $HOME"#]);
        assert_eq!(argv(r#""/opt/My App/run" --x"#, "", "", ""), ["/opt/My App/run", "--x"]);
        assert_eq!(argv(r#"app """#, "", "", ""), ["app", ""]);
    }
}
