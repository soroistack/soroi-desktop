//! Money rules, ported from the web app's `features/money`. Its tests are the contract:
//! the desktop must split and round like the server, so an offline entry shows the same shares.
//! Amounts are integers in the currency's minor unit.

pub const MAX_AMOUNT: i64 = 100_000_000_000;

pub const CURRENCIES: [&str; 15] =
    ["EUR", "USD", "GBP", "SEK", "NOK", "DKK", "PLN", "CZK", "HUF", "CHF", "JPY", "CAD", "AUD", "TRY", "UAH"];

pub fn currency_digits(currency: &str) -> u32 {
    match currency {
        "JPY" => 0,
        _ => 2,
    }
}

/// The sign `Intl.NumberFormat("en")` puts before the number, with the space it adds after codes.
fn symbol(currency: &str) -> String {
    match currency {
        "EUR" => "€".into(),
        "USD" => "$".into(),
        "GBP" => "£".into(),
        "JPY" => "¥".into(),
        "CAD" => "CA$".into(),
        "AUD" => "A$".into(),
        other => format!("{other}\u{a0}"),
    }
}

fn grouped(whole: u64) -> String {
    let s = whole.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "€1,234.56", "¥1,500", "-€5.00", like the web app.
pub fn format_money(minor: i64, currency: &str) -> String {
    let digits = currency_digits(currency);
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let unit = 10u64.pow(digits);
    let whole = grouped(abs / unit);
    let body = if digits == 0 { whole } else { format!("{whole}.{:0width$}", abs % unit, width = digits as usize) };
    format!("{sign}{}{body}", symbol(currency))
}

/// For input fields: "12.50", no sign and no thousands separators.
pub fn amount_text(minor: i64, currency: &str) -> String {
    let digits = currency_digits(currency);
    let unit = 10i64.pow(digits);
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.abs();
    if digits == 0 { format!("{sign}{abs}") } else { format!("{sign}{}.{:0width$}", abs / unit, abs % unit, width = digits as usize) }
}

fn is_grouped(text: &str, group: char) -> bool {
    let mut parts = text.split(group);
    let first = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    !rest.is_empty()
        && (1..=3).contains(&first.len())
        && first.chars().all(|c| c.is_ascii_digit())
        && rest.iter().all(|p| p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))
}

fn parse_number(text: &str) -> Option<f64> {
    let mut value: String = text.chars().filter(|c| !matches!(c, ' ' | '\u{a0}' | '\'') && !c.is_whitespace()).collect();
    if value.is_empty() {
        return None;
    }
    let commas = value.matches(',').count();
    let dots = value.matches('.').count();
    if commas > 0 && dots > 0 {
        // "1,234.50" or "1.234,50": the last separator is the decimal point.
        let decimal = if value.rfind(',') > value.rfind('.') { ',' } else { '.' };
        let group = if decimal == ',' { '.' } else { ',' };
        let parts: Vec<&str> = value.split(decimal).collect();
        if parts.len() != 2 || !is_grouped(parts[0], group) {
            return None;
        }
        value = format!("{}.{}", parts[0].replace(group, ""), parts[1]);
    } else if commas == 1 {
        value = value.replace(',', ".");
    } else if commas > 1 || dots > 1 {
        let group = if commas > 0 { ',' } else { '.' };
        if !is_grouped(&value, group) {
            return None;
        }
        value = value.replace(group, "");
    }
    let ok = value != "." && value.chars().filter(|&c| c == '.').count() <= 1 && value.chars().all(|c| c.is_ascii_digit() || c == '.');
    if !ok {
        return None;
    }
    if value.ends_with('.') {
        value.push('0');
    }
    if value.starts_with('.') {
        value.insert(0, '0');
    }
    value.parse().ok()
}

/// Reads what a person typed, like "12,50" or "1 234.5". A "+" adds parts: "8.40+3.10".
/// None for text that is not an amount, or for zero or less.
pub fn parse_amount(text: &str, currency: &str) -> Option<i64> {
    let unit = 10f64.powi(currency_digits(currency) as i32);
    let mut sum = 0i64;
    for part in text.split('+') {
        sum += (parse_number(part)? * unit).round() as i64;
    }
    (sum > 0 && sum <= MAX_AMOUNT).then_some(sum)
}

/// Percent and share values: plain numbers with up to 4 decimals.
pub fn parse_weight(text: &str) -> Option<f64> {
    let v = parse_number(text)?;
    Some((v * 10_000.0).round() / 10_000.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Equal,
    Exact,
    Percent,
    Shares,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Equal, Mode::Exact, Mode::Percent, Mode::Shares];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Equal => "equal",
            Mode::Exact => "exact",
            Mode::Percent => "percent",
            Mode::Shares => "shares",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Equal => "Equally",
            Mode::Exact => "Amounts",
            Mode::Percent => "Percent",
            Mode::Shares => "Shares",
        }
    }

    pub fn from_key(s: &str) -> Mode {
        Mode::ALL.into_iter().find(|m| m.key() == s).unwrap_or(Mode::Equal)
    }
}

const SCALE: f64 = 10_000.0;

/// Largest remainder: everyone gets the rounded-down share, then the leftover minor units go one
/// each to the largest fractions. Ties go to the earlier person, so the result is stable.
pub fn divide(total: i64, weights: &[f64]) -> Vec<i64> {
    let scaled: Vec<i128> = weights.iter().map(|w| (w * SCALE).round() as i128).collect();
    let sum: i128 = scaled.iter().sum();
    if sum == 0 {
        return vec![0; weights.len()];
    }
    let big = total as i128;
    let floors: Vec<i128> = scaled.iter().map(|w| big * w / sum).collect();
    let mut rests: Vec<(usize, i128)> = scaled.iter().enumerate().map(|(i, w)| (i, big * w % sum)).collect();
    let mut left = big - floors.iter().sum::<i128>();
    rests.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut result: Vec<i64> = floors.iter().map(|&f| f as i64).collect();
    for (i, _) in rests {
        if left <= 0 {
            break;
        }
        result[i] += 1;
        left -= 1;
    }
    result
}

/// What each person owes. `values` holds, per person, nothing for "equal", minor units for
/// "exact", a percentage for "percent" and a weight for "shares".
pub fn split_owed(total: i64, mode: Mode, values: &[f64]) -> Result<Vec<i64>, String> {
    if total <= 0 {
        return Err("Give an amount above zero.".into());
    }
    if values.is_empty() {
        return Err("Pick at least one person.".into());
    }
    if values.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return Err("Amounts and shares cannot be negative.".into());
    }
    Ok(match mode {
        Mode::Equal => divide(total, &vec![1.0; values.len()]),
        Mode::Exact => {
            if values.iter().any(|v| v.fract() != 0.0) {
                return Err("Exact amounts must be whole minor units.".into());
            }
            if values.iter().map(|v| *v as i64).sum::<i64>() != total {
                return Err("The amounts do not add up to the total.".into());
            }
            values.iter().map(|v| *v as i64).collect()
        }
        Mode::Percent => {
            if values.iter().map(|v| (v * SCALE).round() as i64).sum::<i64>() != 100 * SCALE as i64 {
                return Err("The percentages must add up to 100.".into());
            }
            divide(total, values)
        }
        Mode::Shares => {
            if values.iter().all(|v| *v == 0.0) {
                return Err("Give at least one person a share.".into());
            }
            divide(total, values)
        }
    })
}

pub fn check_payers(total: i64, paid: &[i64]) -> Option<&'static str> {
    if paid.is_empty() {
        return Some("Pick who paid.");
    }
    if paid.iter().any(|p| *p <= 0) {
        return Some("Each payer must pay more than zero.");
    }
    if paid.iter().sum::<i64>() != total {
        return Some("The paid amounts do not add up to the total.");
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

/// Greedy plan: the one who owes most pays the one owed most, until all are even.
/// `balances` is in group order; ties go to the earlier person.
pub fn settle_plan(balances: &[(String, i64)]) -> Vec<Transfer> {
    let order = |id: &str| balances.iter().position(|(p, _)| p == id).unwrap_or(usize::MAX);
    let by = |a: &(String, i64), b: &(String, i64)| b.1.abs().cmp(&a.1.abs()).then(order(&a.0).cmp(&order(&b.0)));
    let mut debtors: Vec<(String, i64)> = balances.iter().filter(|b| b.1 < 0).cloned().collect();
    let mut creditors: Vec<(String, i64)> = balances.iter().filter(|b| b.1 > 0).cloned().collect();
    debtors.sort_by(by);
    creditors.sort_by(by);
    let mut plan = Vec::new();
    while !debtors.is_empty() && !creditors.is_empty() {
        let amount = (-debtors[0].1).min(creditors[0].1);
        plan.push(Transfer { from: debtors[0].0.clone(), to: creditors[0].0.clone(), amount });
        debtors[0].1 += amount;
        creditors[0].1 -= amount;
        if debtors[0].1 == 0 {
            debtors.remove(0);
        }
        if creditors[0].1 == 0 {
            creditors.remove(0);
        }
        debtors.sort_by(by);
        creditors.sort_by(by);
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_amounts_like_the_web() {
        for (text, minor) in [("12,50", 1250), ("1 234.5", 123450), ("8.40+3.10", 1150), ("1.234,50", 123450), ("1,234.50", 123450), ("5", 500), (".5", 50)] {
            assert_eq!(parse_amount(text, "EUR"), Some(minor), "{text}");
        }
        for text in ["", "0", "abc", "1,23,4", "-5", "1.2.3"] {
            assert_eq!(parse_amount(text, "EUR"), None, "{text}");
        }
        assert_eq!(parse_amount("1500", "JPY"), Some(1500));
        assert_eq!(parse_weight("33,3333"), Some(33.3333));
    }

    #[test]
    fn formats_like_intl() {
        assert_eq!(format_money(1500, "JPY"), "¥1,500");
        assert_eq!(format_money(123456, "EUR"), "€1,234.56");
        assert_eq!(format_money(-500, "EUR"), "-€5.00");
        assert_eq!(format_money(5, "SEK"), "SEK\u{a0}0.05");
        assert_eq!(amount_text(1250, "EUR"), "12.50");
    }

    #[test]
    fn divides_with_largest_remainder() {
        assert_eq!(divide(1000, &[1.0, 1.0, 1.0]), [334, 333, 333]);
        assert_eq!(divide(1001, &[1.0, 1.0, 1.0]), [334, 334, 333]);
        assert_eq!(divide(100, &[2.0, 1.0]), [67, 33]);
    }

    #[test]
    fn splits_four_ways() {
        assert!(split_owed(1000, Mode::Exact, &[500.0, 400.0]).is_err());
        assert_eq!(split_owed(1000, Mode::Exact, &[600.0, 400.0]).unwrap(), [600, 400]);
        assert!(split_owed(1000, Mode::Percent, &[50.0, 40.0]).is_err());
        assert_eq!(split_owed(1000, Mode::Percent, &[33.3333, 33.3333, 33.3334]).unwrap(), [333, 333, 334]);
        assert!(split_owed(900, Mode::Shares, &[0.0, 0.0]).is_err());
        assert!(split_owed(100, Mode::Equal, &[]).is_err());
    }

    #[test]
    fn settles_everyone() {
        let b = vec![("mari".to_string(), 6000), ("jaan".to_string(), -2000), ("liis".to_string(), -4000), ("toomas".to_string(), 0)];
        let plan = settle_plan(&b);
        assert_eq!(
            plan,
            [
                Transfer { from: "liis".into(), to: "mari".into(), amount: 4000 },
                Transfer { from: "jaan".into(), to: "mari".into(), amount: 2000 },
            ]
        );
    }
}
