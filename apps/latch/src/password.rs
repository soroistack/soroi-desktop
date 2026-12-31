/// The typed password. It lives in one fixed buffer that never grows, so no stray copies
/// stay behind in freed memory. Removed bytes and the whole buffer on drop are zeroed.
pub struct Password {
    buf: Box<[u8; CAP]>,
    len: usize,
}

const CAP: usize = 512;

impl Password {
    pub fn new() -> Password {
        Password { buf: Box::new([0; CAP]), len: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn chars(&self) -> usize {
        self.as_str().chars().count()
    }

    pub fn as_str(&self) -> &str {
        // Only whole UTF-8 strings go in, and pop removes whole characters.
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    /// Adds typed text. Control characters and text that does not fit are dropped.
    pub fn push(&mut self, text: &str) -> bool {
        let mut added = false;
        let mut tmp = [0u8; 4];
        for c in text.chars().filter(|c| !c.is_control()) {
            let n = c.encode_utf8(&mut tmp).len();
            if self.len + n > CAP {
                break;
            }
            self.buf[self.len..self.len + n].copy_from_slice(&tmp[..n]);
            self.len += n;
            added = true;
        }
        wipe(&mut tmp);
        added
    }

    pub fn pop(&mut self) -> bool {
        let Some(c) = self.as_str().chars().next_back() else { return false };
        let start = self.len - c.len_utf8();
        wipe(&mut self.buf[start..self.len]);
        self.len = start;
        true
    }

    pub fn clear(&mut self) {
        wipe(&mut self.buf[..self.len]);
        self.len = 0;
    }

    /// Moves the text out and leaves this one empty, without copying it.
    pub fn take(&mut self) -> Password {
        std::mem::take(self)
    }
}

impl Default for Password {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Password {
    fn drop(&mut self) {
        wipe(&mut self.buf[..]);
    }
}

/// Volatile writes, so the compiler cannot skip them as dead stores.
pub fn wipe(bytes: &mut [u8]) {
    for b in bytes.iter_mut() {
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_pop_and_clear() {
        let mut p = Password::new();
        assert!(p.push("hõbe"));
        assert_eq!(p.chars(), 4);
        assert!(p.pop());
        assert_eq!(p.as_str(), "hõb");
        assert!(!p.push("\u{8}\r"));
        p.clear();
        assert!(p.is_empty());
        assert!(!p.pop());
    }

    #[test]
    fn pop_wipes_removed_bytes() {
        let mut p = Password::new();
        p.push("ab");
        p.pop();
        assert_eq!(&p.buf[..2], b"a\0");
    }

    #[test]
    fn take_moves_text_and_empties() {
        let mut p = Password::new();
        p.push("secret");
        let q = p.take();
        assert!(p.is_empty());
        assert_eq!(q.as_str(), "secret");
    }

    #[test]
    fn stops_at_capacity() {
        let mut p = Password::new();
        p.push(&"x".repeat(CAP + 10));
        assert_eq!(p.chars(), CAP);
    }
}
