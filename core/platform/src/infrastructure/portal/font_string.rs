//! The two ways a Linux desktop writes a font as text: a Pango description
//! (`Adwaita Sans Bold 11`, GNOME) and a `QFont` string
//! (`Noto Sans,10,-1,5,400,0,...`, KDE).

use crate::domain::ui_font::{UiFont, UiFontFamily, UiFontSize, UiFontSlant, UiFontWeight};

/// CSS pixels in a point, at 96 pixels per inch.
const PIXELS_PER_POINT: f64 = 96.0 / 72.0;

/// Pango's style words, with the weight each names. Words that name no weight
/// and no slant (widths, variants) are dropped too.
const STYLE_WORDS: [(&str, Option<u16>); 27] = [
    ("thin", Some(100)),
    ("ultra-light", Some(200)),
    ("extra-light", Some(200)),
    ("light", Some(300)),
    ("semi-light", Some(350)),
    ("book", Some(380)),
    ("regular", Some(400)),
    ("medium", Some(500)),
    ("semi-bold", Some(600)),
    ("semibold", Some(600)),
    ("demi-bold", Some(600)),
    ("bold", Some(700)),
    ("ultra-bold", Some(800)),
    ("extra-bold", Some(800)),
    ("heavy", Some(900)),
    ("black", Some(900)),
    ("normal", None),
    ("italic", None),
    ("oblique", None),
    ("roman", None),
    ("small-caps", None),
    ("condensed", None),
    ("semi-condensed", None),
    ("extra-condensed", None),
    ("expanded", None),
    ("semi-expanded", None),
    ("extra-expanded", None),
];

/// `Family [style words] size`, the size in points or, with `px`, pixels.
pub(super) fn from_pango(description: &str) -> Option<UiFont> {
    let (mut name, size) = description.trim().rsplit_once(' ')?;
    let size = match size.strip_suffix("px") {
        Some(pixels) => UiFontSize::from_pixels(pixels.parse().ok()?)?,
        None => points(size.parse().ok()?)?,
    };
    let mut weight = UiFontWeight::NORMAL;
    let mut slant = UiFontSlant::Upright;
    while let Some((rest, word)) = name.rsplit_once(' ') {
        let word = word.to_ascii_lowercase();
        let Some((_, named)) = STYLE_WORDS.iter().find(|(known, _)| *known == word) else {
            break;
        };
        weight = named.and_then(UiFontWeight::new).unwrap_or(weight);
        if word == "italic" || word == "oblique" {
            slant = UiFontSlant::Italic;
        }
        name = rest.trim_end();
    }
    // A trailing comma separates the family from the style words; a list of
    // families is taken by its first.
    let family = UiFontFamily::new(name.split(',').next()?)?;
    Some(
        UiFont::new(family, size)
            .with_weight(weight)
            .with_slant(slant),
    )
}

/// `family,pointSize,pixelSize,styleHint,weight,italic,...`
pub(super) fn from_qt(description: &str) -> Option<UiFont> {
    let mut fields = description.split(',').map(str::trim);
    let family = UiFontFamily::new(fields.next()?)?;
    let point_size: f64 = fields.next()?.parse().ok()?;
    let pixel_size: f64 = fields.next()?.parse().ok()?;
    let size = points(point_size).or_else(|| UiFontSize::from_pixels(pixel_size))?;
    let weight = fields.nth(1).and_then(qt_weight);
    let slant = match fields.next() {
        Some("1" | "2") => UiFontSlant::Italic,
        _ => UiFontSlant::Upright,
    };
    let font = UiFont::new(family, size).with_slant(slant);
    Some(font.with_weight(weight.unwrap_or(UiFontWeight::NORMAL)))
}

fn points(points: f64) -> Option<UiFontSize> {
    UiFontSize::from_pixels(points * PIXELS_PER_POINT)
}

/// Qt 6 writes CSS weights; Qt 5 wrote its own scale of 0 to 99.
fn qt_weight(field: &str) -> Option<UiFontWeight> {
    let weight: u16 = field.parse().ok()?;
    let css = match weight {
        100.. => weight,
        0..=11 => 100,
        12..=24 => 200,
        25..=49 => 300,
        50..=56 => 400,
        57..=62 => 500,
        63..=74 => 600,
        75..=80 => 700,
        81..=86 => 800,
        87..=99 => 900,
    };
    UiFontWeight::new(css)
}
