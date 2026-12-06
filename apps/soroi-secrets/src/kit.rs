//! The recovery kit: one A4 PDF page with the secret key and the recovery code, to print or keep
//! offline. Written by hand with the PDF base fonts, so it needs no font files.

use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

pub struct Kit<'a> {
    pub secret_key: &'a str,
    pub recovery_code: &'a str,
    pub account_id: &'a str,
    pub created: &'a str,
}

fn esc(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control())
        .flat_map(|c| match c {
            '(' | ')' | '\\' => vec!['\\', c],
            c => vec![c],
        })
        .collect()
}

enum Op<'a> {
    Text {
        x: f32,
        y: f32,
        font: &'static str,
        size: f32,
        gray: f32,
        text: &'a str,
    },
    Box {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        gray: f32,
    },
}

fn content(ops: &[Op]) -> Zeroizing<String> {
    let mut s = Zeroizing::new(String::new());
    for op in ops {
        match op {
            Op::Text {
                x,
                y,
                font,
                size,
                gray,
                text,
            } => {
                s.push_str(&format!(
                    "BT /{font} {size} Tf {gray} g {x} {y} Td ({}) Tj ET\n",
                    esc(text)
                ));
            }
            Op::Box { x, y, w, h, gray } => s.push_str(&format!("{gray} g {x} {y} {w} {h} re f\n")),
        }
    }
    s
}

/// The PDF bytes. The codes are inside, so callers keep the bytes zeroed after use.
pub fn pdf(kit: &Kit) -> Zeroizing<Vec<u8>> {
    let (left, wide) = (56.0, 483.0);
    let mut ops = vec![
        Op::Text {
            x: left,
            y: 770.0,
            font: "F2",
            size: 22.0,
            gray: 0.1,
            text: "Secrets recovery kit",
        },
        Op::Text {
            x: left,
            y: 748.0,
            font: "F1",
            size: 10.0,
            gray: 0.4,
            text: "Soroi Secrets",
        },
        Op::Text {
            x: left,
            y: 734.0,
            font: "F1",
            size: 10.0,
            gray: 0.4,
            text: kit.created,
        },
        Op::Text {
            x: left,
            y: 700.0,
            font: "F2",
            size: 11.0,
            gray: 0.1,
            text: "Secret key",
        },
        Op::Box {
            x: left,
            y: 646.0,
            w: wide,
            h: 44.0,
            gray: 0.93,
        },
        Op::Text {
            x: left + 14.0,
            y: 662.0,
            font: "F3",
            size: 16.0,
            gray: 0.05,
            text: kit.secret_key,
        },
        Op::Text {
            x: left,
            y: 626.0,
            font: "F2",
            size: 11.0,
            gray: 0.1,
            text: "Recovery code",
        },
        Op::Box {
            x: left,
            y: 572.0,
            w: wide,
            h: 44.0,
            gray: 0.93,
        },
        Op::Text {
            x: left + 14.0,
            y: 588.0,
            font: "F3",
            size: 16.0,
            gray: 0.05,
            text: kit.recovery_code,
        },
        Op::Text {
            x: left,
            y: 552.0,
            font: "F2",
            size: 11.0,
            gray: 0.1,
            text: "Master password (write it here only if this paper stays safe)",
        },
        Op::Box {
            x: left,
            y: 506.0,
            w: wide,
            h: 36.0,
            gray: 0.96,
        },
    ];
    let lines = [
        "Keep this page offline: printed, in a drawer or a safe. Do not photograph it.",
        "",
        "You need it when:",
        "- you set up Secrets on a new computer or phone: master password + secret key.",
        "- you forget the master password: secret key + recovery code let you pick a new one.",
        "- you open a backup file without a server: master password + secret key.",
        "",
        "Soroi cannot read your vault and cannot reset these for you. Everything is",
        "encrypted on your devices before it is saved or synced.",
        "",
        "If you make a new recovery code in Settings, the old one stops working.",
        "Print the new kit and destroy this one.",
    ];
    let mut y = 470.0;
    for line in lines {
        ops.push(Op::Text {
            x: left,
            y,
            font: "F1",
            size: 11.0,
            gray: 0.15,
            text: line,
        });
        y -= 17.0;
    }
    let account = format!("Account {}", kit.account_id);
    ops.push(Op::Text {
        x: left,
        y: 60.0,
        font: "F1",
        size: 8.0,
        gray: 0.5,
        text: &account,
    });
    let stream = content(&ops);

    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R /F3 7 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{}endstream", stream.len(), *stream),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    let mut out = Zeroizing::new(b"%PDF-1.4\n".to_vec());
    let mut offsets = vec![];
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    // `objects[3]` held the codes as text too.
    drop(Zeroizing::new(objects));
    out
}

/// ~/Documents/Secrets recovery kit.pdf, or a numbered name when that exists.
pub fn default_path() -> PathBuf {
    let dir = dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut path = dir.join("Secrets recovery kit.pdf");
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("Secrets recovery kit {n}.pdf"));
        n += 1;
    }
    path
}

pub fn save(kit: &Kit, path: &Path) -> Result<(), String> {
    crate::store::write_private(path, &pdf(kit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_has_codes_and_valid_xref() {
        let bytes = pdf(&Kit {
            secret_key: "A1-AAAAAA-(B)",
            recovery_code: "R1-CCCCCC",
            account_id: "acc",
            created: "6 Dec 2026",
        });
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("(A1-AAAAAA-\\(B\\)) Tj"));
        let start: usize = text
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(text[start..].starts_with("xref"));
        let first_obj = text.find("1 0 obj").unwrap();
        assert!(text.contains(&format!("{first_obj:010} 00000 n")));
    }
}
