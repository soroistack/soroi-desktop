//! How a cell looks. The web app (soroi apps/sheets, features/workbooks/format.ts) has the same fields
//! and number formats. Change both together.

macro_rules! keyed {
    ($name:ident { $($v:ident = $k:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($v),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),+];

            /// The name in the web app's API and in the saved files.
            pub fn key(self) -> &'static str {
                match self {
                    $($name::$v => $k),+
                }
            }

            pub fn from_key(s: &str) -> Option<$name> {
                match s {
                    $($k => Some($name::$v),)+
                    _ => None,
                }
            }
        }
    };
}

keyed!(Align { Left = "left", Center = "center", Right = "right" });
keyed!(NumberFormat { Number = "number", Percent = "percent", Euro = "euro" });
keyed!(Fill { Yellow = "yellow", Green = "green", Blue = "blue", Red = "red", Purple = "purple", Gray = "gray" });

impl NumberFormat {
    pub fn label(self) -> &'static str {
        match self {
            NumberFormat::Number => "Number  1 234.50",
            NumberFormat::Percent => "Percent  12.50%",
            NumberFormat::Euro => "Euro  1 234.50 €",
        }
    }
}

fn grouped(digits: &str) -> String {
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// Two decimals and thousands split by spaces: "1 234.50". Rounds an exact half up, like JavaScript's
/// `toFixed`, so both apps show the same text.
fn fixed2(value: f64) -> String {
    let abs = value.abs();
    if abs >= 1e21 {
        return format!("{value}");
    }
    // Every double under 1e21 that can round to a cent has an exact expansion within 80 decimals.
    let exact = format!("{abs:.80}");
    let (whole, frac) = exact.split_once('.').unwrap_or((&exact, "000"));
    let digit = |i: usize| u128::from(frac.as_bytes().get(i).map_or(0, |b| b - b'0'));
    let mut cents = whole.parse::<u128>().unwrap_or(0) * 100 + digit(0) * 10 + digit(1);
    if digit(2) >= 5 {
        cents += 1;
    }
    let sign = if value < 0.0 && cents != 0 { "-" } else { "" };
    format!("{sign}{}.{:02}", grouped(&(cents / 100).to_string()), cents % 100)
}

pub fn format_number_as(value: f64, format: NumberFormat) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    match format {
        NumberFormat::Percent => format!("{}%", fixed2(value * 100.0)),
        NumberFormat::Euro => format!("{} €", fixed2(value)),
        NumberFormat::Number => fixed2(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_the_web_app() {
        assert_eq!(format_number_as(1234.5, NumberFormat::Number), "1 234.50");
        assert_eq!(format_number_as(1234567.891, NumberFormat::Euro), "1 234 567.89 €");
        assert_eq!(format_number_as(0.125, NumberFormat::Percent), "12.50%");
        assert_eq!(format_number_as(0.125, NumberFormat::Number), "0.13");
        assert_eq!(format_number_as(1.005, NumberFormat::Number), "1.00");
        assert_eq!(format_number_as(-0.001, NumberFormat::Euro), "0.00 €");
        assert_eq!(format_number_as(-42.0, NumberFormat::Number), "-42.00");
        assert_eq!(format_number_as(999.999, NumberFormat::Number), "1 000.00");
    }

    #[test]
    fn keys_round_trip() {
        for f in Fill::ALL {
            assert_eq!(Fill::from_key(f.key()), Some(*f));
        }
        assert_eq!(Align::from_key("middle"), None);
    }
}
