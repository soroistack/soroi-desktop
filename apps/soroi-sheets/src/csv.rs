//! CSV and tab-separated text, as other spreadsheets read and write it: quotes around fields that hold
//! the separator, a quote or a line break, and "" for a quote inside. Same rules as the web app.

pub fn parse(text: &str, sep: char) -> Vec<Vec<String>> {
    let body = text.strip_suffix('\n').map_or(text, |t| t.strip_suffix('\r').unwrap_or(t));
    if body.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = body.chars().collect();
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if quoted {
            if c == '"' && chars.get(at + 1) == Some(&'"') {
                field.push('"');
                at += 2;
                continue;
            }
            if c == '"' {
                quoted = false;
            } else {
                field.push(c);
            }
            at += 1;
            continue;
        }
        if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == sep {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
            if c == '\r' && chars.get(at + 1) == Some(&'\n') {
                at += 1;
            }
        } else {
            field.push(c);
        }
        at += 1;
    }
    row.push(field);
    rows.push(row);
    rows
}

/// The likely separator of a CSV file: the one that splits its first line most often.
pub fn guess_separator(text: &str) -> char {
    let first = text.lines().next().unwrap_or("");
    let mut best = (',', first.split(',').count());
    for sep in [';', '\t'] {
        let n = first.split(sep).count();
        if n > best.1 {
            best = (sep, n);
        }
    }
    best.0
}

pub fn write(rows: &[Vec<String>], sep: char) -> String {
    let quote = |f: &String| {
        if f.contains(sep) || f.contains(['"', '\r', '\n']) { format!("\"{}\"", f.replace('"', "\"\"")) } else { f.clone() }
    };
    rows.iter().map(|r| r.iter().map(quote).collect::<Vec<_>>().join(&sep.to_string())).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_quotes_separators_and_line_breaks() {
        let rows = vec![vec!["a,b".to_string(), "say \"hi\"".into(), "two\nlines".into()], vec!["".into(), "x".into(), "".into()]];
        let text = write(&rows, ',');
        assert_eq!(parse(&text, ','), rows);
        assert_eq!(parse("a;b\r\nc;d\r\n", ';'), vec![vec!["a", "b"], vec!["c", "d"]]);
        assert_eq!(guess_separator("a;b;c\n1,2"), ';');
        assert!(parse("", ',').is_empty());
    }
}
