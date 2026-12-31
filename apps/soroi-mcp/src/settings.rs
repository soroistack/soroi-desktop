pub fn crash_reports() -> bool {
    let path = dirs::config_dir().map(|d| d.join("soroi-mcp").join("settings"));
    is_on(&path.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default())
}

fn is_on(text: &str) -> bool {
    !text.lines().filter_map(|l| l.split_once('=')).any(|(k, v)| k.trim() == "crash_reports" && v.trim() == "false")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_reports_are_on_unless_turned_off() {
        assert!(is_on(""));
        assert!(is_on("crash_reports = true"));
        assert!(!is_on("crash_reports = false"));
    }
}
