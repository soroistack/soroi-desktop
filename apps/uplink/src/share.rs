//! The Wi-Fi QR code that a phone camera reads to join a network.
//! The text follows the `WIFI:` format that Android and iOS cameras read.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auth {
    Wpa,
    Wep,
    Open,
}

impl Auth {
    /// The sign-in a saved profile uses. `None` means a phone cannot join from a QR code (802.1X).
    pub fn of(key_mgmt: Option<&str>) -> Option<Auth> {
        match key_mgmt {
            None | Some("owe") => Some(Auth::Open),
            Some("none") => Some(Auth::Wep),
            Some("wpa-psk" | "sae") => Some(Auth::Wpa),
            Some(_) => None,
        }
    }

    pub fn needs_password(self) -> bool {
        self != Auth::Open
    }
}

pub fn payload(ssid: &str, auth: Auth, password: &str, hidden: bool) -> String {
    let t = match auth {
        Auth::Wpa => "WPA",
        Auth::Wep => "WEP",
        Auth::Open => "nopass",
    };
    let mut s = format!("WIFI:T:{t};S:{};", escape(ssid));
    if auth.needs_password() {
        s.push_str(&format!("P:{};", escape(password)));
    }
    if hidden {
        s.push_str("H:true;");
    }
    s.push(';');
    s
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The dark modules, row by row, and the side length. `None` when the text is too long for a QR code.
pub fn modules(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let n = code.width();
    let dark = code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect();
    Some((n, dark))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_the_wifi_text() {
        assert_eq!(payload("Home", Auth::Wpa, "secret12", false), "WIFI:T:WPA;S:Home;P:secret12;;");
        assert_eq!(payload("Cafe", Auth::Open, "", false), "WIFI:T:nopass;S:Cafe;;");
        assert_eq!(payload("Lab", Auth::Wep, "abcde", true), "WIFI:T:WEP;S:Lab;P:abcde;H:true;;");
    }

    #[test]
    fn escapes_special_characters() {
        assert_eq!(payload(r#"a;b,c:d"e\f"#, Auth::Wpa, "p;w", false), r#"WIFI:T:WPA;S:a\;b\,c\:d\"e\\f;P:p\;w;;"#);
    }

    #[test]
    fn reads_key_management() {
        assert_eq!(Auth::of(Some("wpa-psk")), Some(Auth::Wpa));
        assert_eq!(Auth::of(Some("sae")), Some(Auth::Wpa));
        assert_eq!(Auth::of(Some("none")), Some(Auth::Wep));
        assert_eq!(Auth::of(None), Some(Auth::Open));
        assert_eq!(Auth::of(Some("wpa-eap")), None);
    }

    #[test]
    fn makes_a_square_code() {
        let (n, dark) = modules("WIFI:T:WPA;S:Home;P:secret12;;").unwrap();
        assert_eq!(dark.len(), n * n);
        assert!(n >= 21);
    }

    #[test]
    fn a_camera_reads_the_code() {
        let text = payload("Kodu 2.4", Auth::Wpa, "p;w:\"x", true);
        let (n, dark) = modules(&text).unwrap();
        let (scale, quiet) = (4, 4);
        let side = (n + 2 * quiet) * scale;
        let mut img = rqrr::PreparedImage::prepare_from_greyscale(side, side, |x, y| {
            let (mx, my) = ((x / scale).wrapping_sub(quiet), (y / scale).wrapping_sub(quiet));
            if mx < n && my < n && dark[my * n + mx] { 0 } else { 255 }
        });
        let grids = img.detect_grids();
        assert_eq!(grids.len(), 1);
        assert_eq!(grids[0].decode().unwrap().1, text);
    }
}
