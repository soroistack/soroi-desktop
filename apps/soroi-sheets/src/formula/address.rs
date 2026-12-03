//! Cell addresses. Rows and columns are 0-based inside the app and 1-based with letters for people (A1).

pub const MAX_ROWS: u32 = 1_048_576;
pub const MAX_COLS: u32 = 16_384;

pub fn col_name(col: u32) -> String {
    let mut name = Vec::new();
    let mut rest = col + 1;
    while rest > 0 {
        let digit = (rest - 1) % 26;
        name.push(b'A' + digit as u8);
        rest = (rest - 1) / 26;
    }
    name.reverse();
    String::from_utf8(name).unwrap_or_default()
}

/// The 0-based column of letters like "AB". None when they are not a column.
pub fn col_index(letters: &str) -> Option<u32> {
    if letters.is_empty() || letters.len() > 3 || !letters.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let col = letters.bytes().fold(0u32, |acc, b| acc * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1));
    (col <= MAX_COLS).then(|| col - 1)
}

pub fn cell_name(row: u32, col: u32) -> String {
    format!("{}{}", col_name(col), row + 1)
}

/// "B3" to (2, 1). Dollar signs are allowed.
pub fn parse_cell_name(text: &str) -> Option<(u32, u32)> {
    let t = text.trim();
    let t = t.strip_prefix('$').unwrap_or(t);
    let split = t.find(|c: char| !c.is_ascii_alphabetic())?;
    let (letters, rest) = t.split_at(split);
    let digits = rest.strip_prefix('$').unwrap_or(rest);
    if digits.is_empty() || digits.len() > 7 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let col = col_index(letters)?;
    let row: u32 = digits.parse().ok()?;
    (1..=MAX_ROWS).contains(&row).then(|| (row - 1, col))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
}

impl Area {
    #[cfg(test)]
    pub fn cell(row: u32, col: u32) -> Area {
        Area { top: row, left: col, bottom: row, right: col }
    }

    pub fn contains(&self, row: u32, col: u32) -> bool {
        row >= self.top && row <= self.bottom && col >= self.left && col <= self.right
    }

    pub fn name(&self) -> String {
        let start = cell_name(self.top, self.left);
        if self.top == self.bottom && self.left == self.right {
            return start;
        }
        format!("{start}:{}", cell_name(self.bottom, self.right))
    }
}

pub fn key(row: u32, col: u32) -> u64 {
    u64::from(row) * u64::from(MAX_COLS) + u64::from(col)
}

pub fn key_row(key: u64) -> u32 {
    (key / u64::from(MAX_COLS)) as u32
}

pub fn key_col(key: u64) -> u32 {
    (key % u64::from(MAX_COLS)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_indexes_round_trip() {
        for col in [0, 25, 26, 27, 701, 702, MAX_COLS - 1] {
            assert_eq!(col_index(&col_name(col)), Some(col));
        }
        assert_eq!(col_name(27), "AB");
        assert_eq!(col_index("XFE"), None);
        assert_eq!(parse_cell_name("$B$3"), Some((2, 1)));
        assert_eq!(parse_cell_name("B0"), None);
        assert_eq!(key_row(key(5, 9)), 5);
        assert_eq!(key_col(key(5, 9)), 9);
    }
}
