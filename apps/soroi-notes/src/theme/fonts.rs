use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum W {
    Regular,
    Medium,
    SemiBold,
    Bold,
    Italic,
    SemiBoldItalic,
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
            W::Italic => "ui-italic",
            W::SemiBoldItalic => "ui-semibold-italic",
            W::Mono => "mono",
            W::MonoMedium => "mono-medium",
        }
    }

    fn file(self) -> &'static str {
        match self {
            W::Regular => "geist-regular",
            W::Medium => "geist-medium",
            W::SemiBold => "geist-semibold",
            W::Bold => "geist-bold",
            W::Italic => "geist-italic",
            W::SemiBoldItalic => "geist-semibold-italic",
            W::Mono => "geist-mono-regular",
            W::MonoMedium => "geist-mono-medium",
        }
    }
}

pub fn font(w: W, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(w.family_name().into()))
}

const FILES: [(&str, &[u8]); 8] = [
    ("geist-regular", include_bytes!("../../assets/fonts/Geist-Regular.ttf")),
    ("geist-medium", include_bytes!("../../assets/fonts/Geist-Medium.ttf")),
    ("geist-semibold", include_bytes!("../../assets/fonts/Geist-SemiBold.ttf")),
    ("geist-bold", include_bytes!("../../assets/fonts/Geist-Bold.ttf")),
    ("geist-italic", include_bytes!("../../assets/fonts/Geist-Italic.ttf")),
    (
        "geist-semibold-italic",
        include_bytes!("../../assets/fonts/Geist-SemiBoldItalic.ttf"),
    ),
    ("geist-mono-regular", include_bytes!("../../assets/fonts/GeistMono-Regular.ttf")),
    ("geist-mono-medium", include_bytes!("../../assets/fonts/GeistMono-Medium.ttf")),
];

const ALL: [W; 8] = [
    W::Regular,
    W::Medium,
    W::SemiBold,
    W::Bold,
    W::Italic,
    W::SemiBoldItalic,
    W::Mono,
    W::MonoMedium,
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
    for w in ALL {
        defs.families.insert(FontFamily::Name(w.family_name().into()), family(w.file()));
    }
    ctx.set_fonts(defs);
}
