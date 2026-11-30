//! Draws the marks into the picture for saving. Pixelation changes the pixels first,
//! then resvg draws the other marks from SVG with the same font and sizes as the screen.

use std::fmt::Write;

use eframe::egui::{Color32, Pos2, Rect};
use resvg::{tiny_skia, usvg};

use super::marks::{ASCENT, LINE, Mark, Shape};
use super::prims::{self, Prim};
use crate::image::{Image, PxRect};
use crate::theme::{W, font_bytes};

pub fn px_rect(r: Rect) -> PxRect {
    let r = Rect::from_min_max(r.min.round(), r.max.round());
    PxRect {
        x: r.left().max(0.0) as u32,
        y: r.top().max(0.0) as u32,
        w: r.width().max(1.0) as u32,
        h: r.height().max(1.0) as u32,
    }
}

/// The picture with every pixelated area applied. The editor shows this under the marks.
pub fn pixelated(base: &Image, marks: &[Mark]) -> Image {
    let mut img = base.clone();
    for m in marks {
        if let Shape::Pixelate(r) = &m.shape {
            img.pixelate(px_rect(*r), m.size.block() as u32);
        }
    }
    img
}

pub fn render(
    base: &Image,
    marks: &[Mark],
    crop: Option<Rect>,
    measure: &dyn Fn(&str, f32) -> f32,
) -> Result<Image, String> {
    let mut img = pixelated(base, marks);
    let svg = svg(img.w, img.h, marks, measure);
    if marks.iter().any(|m| !matches!(m.shape, Shape::Pixelate(_))) {
        draw_svg(&mut img, &svg)?;
    }
    Ok(match crop {
        Some(c) => img.crop(px_rect(c)),
        None => img,
    })
}

fn draw_svg(img: &mut Image, svg: &str) -> Result<(), String> {
    let mut opt = usvg::Options::default();
    for w in [W::SemiBold, W::Bold] {
        opt.fontdb_mut().load_font_data(font_bytes(w).to_vec());
    }
    let tree = usvg::Tree::from_str(svg, &opt).map_err(|e| format!("svg: {e}"))?;
    // tiny-skia works on premultiplied pixels.
    let mut data = img.rgba.clone();
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3] as u16;
        for c in &mut px[..3] {
            *c = ((*c as u16 * a + 127) / 255) as u8;
        }
    }
    let size = tiny_skia::IntSize::from_wh(img.w, img.h).ok_or("empty picture")?;
    let mut pixmap =
        tiny_skia::Pixmap::from_vec(data, size).ok_or("picture size does not match")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    for (out, px) in img
        .rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(pixmap.pixels())
    {
        let c = px.demultiply();
        out.copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Ok(())
}

/// The value for a `fill="…"` or `stroke="…"` attribute. A translucent color closes the
/// attribute and adds fill and stroke opacity, because SVG keeps alpha apart from the color.
fn paint(c: Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!(
            "#{r:02x}{g:02x}{b:02x}\" fill-opacity=\"{0:.3}\" stroke-opacity=\"{0:.3}",
            a as f32 / 255.0
        )
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn points(pts: &[Pos2]) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        let _ = write!(
            d,
            "{}{:.2},{:.2} ",
            if i == 0 { "M" } else { "L" },
            p.x,
            p.y
        );
    }
    d
}

pub fn svg(w: u32, h: u32, marks: &[Mark], measure: &dyn Fn(&str, f32) -> f32) -> String {
    let mut s = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
    );
    for m in marks {
        for p in prims::of(m, measure) {
            prim(&mut s, &p);
        }
    }
    s.push_str("</svg>");
    s
}

fn prim(s: &mut String, p: &Prim) {
    match p {
        Prim::Line {
            pts,
            width,
            color,
            round,
        } => {
            let cap = if *round { "round" } else { "butt" };
            let _ = write!(
                s,
                r#"<path d="{}" fill="none" stroke="{}" stroke-width="{width:.2}" stroke-linecap="{cap}" stroke-linejoin="round"/>"#,
                points(pts),
                paint(*color)
            );
        }
        Prim::Fill { pts, color } => {
            let _ = write!(
                s,
                r#"<path d="{}Z" fill="{}"/>"#,
                points(pts),
                paint(*color)
            );
        }
        Prim::Rect {
            rect,
            radius,
            color,
        } => {
            let _ = write!(
                s,
                r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{radius:.2}" fill="{}"/>"#,
                rect.left(),
                rect.top(),
                rect.width(),
                rect.height(),
                paint(*color)
            );
        }
        Prim::RectStroke {
            rect,
            radius,
            width,
            color,
        } => {
            let _ = write!(
                s,
                r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{radius:.2}" fill="none" stroke="{}" stroke-width="{width:.2}"/>"#,
                rect.left(),
                rect.top(),
                rect.width(),
                rect.height(),
                paint(*color)
            );
        }
        Prim::Ellipse {
            center,
            radius,
            width,
            color,
        } => {
            let _ = write!(
                s,
                r#"<ellipse cx="{:.2}" cy="{:.2}" rx="{:.2}" ry="{:.2}" fill="none" stroke="{}" stroke-width="{width:.2}"/>"#,
                center.x,
                center.y,
                radius.x,
                radius.y,
                paint(*color)
            );
        }
        Prim::Circle { center, r, color } => {
            let _ = write!(
                s,
                r#"<circle cx="{:.2}" cy="{:.2}" r="{r:.2}" fill="{}"/>"#,
                center.x,
                center.y,
                paint(*color)
            );
        }
        Prim::Text {
            at,
            text,
            size,
            weight,
            color,
            centered,
        } => {
            let weight = if *weight == W::Bold { 700 } else { 600 };
            // egui puts the baseline `ASCENT` below the line top. A centered line box has its
            // middle at `at`, so its baseline sits (ASCENT - LINE / 2) below that.
            let (x, y, anchor) = if *centered {
                (at.x, at.y + size * (ASCENT - LINE / 2.0), "middle")
            } else {
                (at.x, at.y + size * ASCENT, "start")
            };
            let _ = write!(
                s,
                r#"<text x="{x:.2}" y="{y:.2}" text-anchor="{anchor}" font-family="Montserrat" font-weight="{weight}" font-size="{size:.2}" fill="{}" xml:space="preserve">{}</text>"#,
                paint(*color),
                esc(text)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::edit::marks::Size;
    use eframe::egui::pos2;

    fn measure(s: &str, font: f32) -> f32 {
        s.len() as f32 * font * 0.6
    }

    #[test]
    fn draws_a_red_box_into_the_picture() {
        let base = Image {
            w: 40,
            h: 40,
            rgba: [255u8, 255, 255, 255].repeat(1600),
        };
        let m = Mark {
            shape: Shape::Box(Rect::from_min_max(pos2(5.0, 5.0), pos2(35.0, 35.0))),
            color: Color32::from_rgb(255, 0, 0),
            size: Size::M,
        };
        let out = render(&base, &[m], None, &measure).unwrap();
        let px = |x: u32, y: u32| {
            &out.rgba[((y * 40 + x) * 4) as usize..((y * 40 + x) * 4 + 4) as usize]
        };
        assert_eq!(px(20, 5), &[255, 0, 0, 255], "the edge is red");
        assert_eq!(px(20, 20), &[255, 255, 255, 255], "the inside stays white");
    }

    #[test]
    fn text_is_escaped_and_drawn() {
        let base = Image {
            w: 200,
            h: 80,
            rgba: [255u8, 255, 255, 255].repeat(16000),
        };
        let m = Mark {
            shape: Shape::Text {
                at: pos2(4.0, 4.0),
                text: "a<b".into(),
            },
            color: Color32::BLACK,
            size: Size::M,
        };
        assert!(svg(200, 80, std::slice::from_ref(&m), &measure).contains("a&lt;b"));
        let out = render(&base, &[m], None, &measure).unwrap();
        let white_text = out
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 200)
            .count();
        let black_box = out
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] < 40)
            .count();
        assert!(
            black_box > 1000 && white_text > 20,
            "label box {black_box}, text {white_text}"
        );
    }

    #[test]
    fn crop_applies_last() {
        let base = Image {
            w: 10,
            h: 10,
            rgba: vec![255; 400],
        };
        let out = render(
            &base,
            &[],
            Some(Rect::from_min_max(pos2(2.0, 2.0), pos2(6.0, 5.0))),
            &measure,
        )
        .unwrap();
        assert_eq!((out.w, out.h), (4, 3));
    }
}
