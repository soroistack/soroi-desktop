use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum W {
    Regular,
    Medium,
    SemiBold,
    Bold,
    Mono,
    MonoMedium,
}

impl W {
    fn family_name(self) -> &'static str {
        match self {
            W::Regular => "ui",
            W::Medium => "ui-medium",
            W::SemiBold => "ui-semibold",
            W::Bold => "ui-bold",
            W::Mono => "mono",
            W::MonoMedium => "mono-medium",
        }
    }
}

pub fn font(w: W, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(w.family_name().into()))
}

const FILES: [(&str, &[u8]); 6] = [
    ("geist-regular", include_bytes!("../assets/fonts/Geist-Regular.ttf")),
    ("geist-medium", include_bytes!("../assets/fonts/Geist-Medium.ttf")),
    ("geist-semibold", include_bytes!("../assets/fonts/Geist-SemiBold.ttf")),
    ("geist-bold", include_bytes!("../assets/fonts/Geist-Bold.ttf")),
    ("geist-mono-regular", include_bytes!("../assets/fonts/GeistMono-Regular.ttf")),
    ("geist-mono-medium", include_bytes!("../assets/fonts/GeistMono-Medium.ttf")),
];

pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    for (name, bytes) in FILES {
        defs.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    // egui's own fonts stay as fallbacks for glyphs that Geist and Geist Mono lack.
    let fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let family = |first: &str| {
        let mut v = vec![first.to_string()];
        v.extend(fallback.iter().cloned());
        v
    };
    defs.families.insert(FontFamily::Proportional, family("geist-regular"));
    defs.families.insert(FontFamily::Monospace, family("geist-mono-regular"));
    for (w, file) in [
        (W::Regular, "geist-regular"),
        (W::Medium, "geist-medium"),
        (W::SemiBold, "geist-semibold"),
        (W::Bold, "geist-bold"),
        (W::Mono, "geist-mono-regular"),
        (W::MonoMedium, "geist-mono-medium"),
    ] {
        defs.families.insert(FontFamily::Name(w.family_name().into()), family(file));
    }
    ctx.set_fonts(defs);
}

/// The raw font file for one weight. Apps that draw text without egui use it.
pub fn bytes(w: W) -> &'static [u8] {
    let i = match w {
        W::Regular => 0,
        W::Medium => 1,
        W::SemiBold => 2,
        W::Bold => 3,
        W::Mono => 4,
        W::MonoMedium => 5,
    };
    FILES[i].1
}
