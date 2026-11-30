use std::path::Path;

/// Local wall time, read with localtime_r so it follows TZ and /etc/localtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub hour: u32,
    pub minute: u32,
    /// Day of the year, from 1, like `date +%j`.
    pub yday: u32,
}

pub fn now() -> Now {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    Now { hour: tm.tm_hour as u32, minute: tm.tm_min as u32, yday: tm.tm_yday as u32 + 1 }
}

impl Now {
    pub fn text(self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
}

pub fn quote_of_day(path: &Path, yday: u32) -> Option<String> {
    pick(&std::fs::read_to_string(path).ok()?, yday)
}

/// The same line the old hyprlock script picked: line (day % lines) + 1, where lines is `wc -l`.
fn pick(text: &str, yday: u32) -> Option<String> {
    let lines = text.matches('\n').count();
    if lines == 0 {
        return text.lines().next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty());
    }
    let line = text.split('\n').nth(yday as usize % lines)?.trim();
    (!line.is_empty()).then(|| line.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_like_the_shell_script() {
        let text = "a\nb\nc\n";
        assert_eq!(pick(text, 1).as_deref(), Some("b"));
        assert_eq!(pick(text, 3).as_deref(), Some("a"));
        assert_eq!(pick(text, 335).as_deref(), Some("c"));
        assert_eq!(pick("only", 7).as_deref(), Some("only"));
        assert_eq!(pick("", 7), None);
    }

    #[test]
    fn formats_with_leading_zeros() {
        assert_eq!(Now { hour: 7, minute: 5, yday: 1 }.text(), "07:05");
    }
}
