//! [`SystemFontProvider`] over directories of fonts built in memory (#57):
//! the index, CSS Fonts L4 §5.2 matching, the character search and the limits.
//! Faces are told apart by the advance of their one glyph.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use graphics::{
    Au, FaceSlant, FaceWeight, FontCatalog, FontId, FontProvider, FontRequest, FontSize,
    GenericFamily, GlyphId, GraphicsError, RequestedFamily, SystemFontProvider,
};
use support::{Named, collection};

const GLYPH: GlyphId = GlyphId::new(1);
/// At 100px an advance of `n` font units of 1000 is `n / 10` px.
const SIZE: FontSize = FontSize::new(Au::from_raw(100 * graphics::AU_PER_PX));

/// A fresh directory holding `files`, written in the order given.
fn directory(name: &str, files: &[(&str, Vec<u8>)]) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("fonts-{name}"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    for (file, data) in files {
        std::fs::write(path.join(file), data).unwrap();
    }
    path
}

fn provider(name: &str, files: &[(&str, Vec<u8>)]) -> SystemFontProvider {
    SystemFontProvider::with_directories(std::iter::once(directory(name, files)).collect())
}

fn named(family: &str) -> FontRequest {
    FontRequest::new([RequestedFamily::Named(Arc::from(family))])
}

/// The advance, in font units, of the face `id`.
fn units(fonts: &SystemFontProvider, id: FontId) -> i32 {
    fonts.advance(id, GLYPH, SIZE).unwrap().raw() * 10 / graphics::AU_PER_PX
}

fn chosen(fonts: &SystemFontProvider, request: &FontRequest) -> i32 {
    units(fonts, fonts.face(request).unwrap())
}

/// The first family name this host gives `generic`.
fn host_name(generic: GenericFamily) -> &'static str {
    FontCatalog::candidate_names(generic)
        .iter()
        .next()
        .expect("every supported host names one")
}

fn weighted(family: &'static str, weight: u16) -> (String, Vec<u8>) {
    let face = Named {
        weight,
        ..Named::new(family, weight)
    };
    (format!("w{weight}.ttf"), face.font())
}

#[test]
fn weight_slant_and_width_choose_among_the_faces_of_a_family() {
    let variant = |advance, weight, width, italic, oblique| {
        Named {
            weight,
            width,
            italic,
            oblique,
            ..Named::new("Test", advance)
        }
        .font()
    };
    let fonts = provider(
        "variants",
        &[
            ("condensed.ttf", variant(100, 400, 3, false, false)),
            ("regular.ttf", variant(200, 400, 5, false, false)),
            ("bold.ttf", variant(300, 700, 5, false, false)),
            ("italic.ttf", variant(400, 400, 5, true, false)),
            ("oblique.ttf", variant(500, 400, 5, false, true)),
        ],
    );
    let request = |weight, slant| {
        named("TEST")
            .with_weight(FaceWeight::new(weight))
            .with_slant(slant)
    };

    assert_eq!(chosen(&fonts, &request(400, FaceSlant::Normal)), 200);
    assert_eq!(chosen(&fonts, &request(900, FaceSlant::Normal)), 300);
    assert_eq!(chosen(&fonts, &request(100, FaceSlant::Normal)), 200);
    assert_eq!(chosen(&fonts, &request(400, FaceSlant::Italic)), 400);
    assert_eq!(chosen(&fonts, &request(400, FaceSlant::Oblique)), 500);
    // Slant is settled before weight: bold italic takes the italic face.
    assert_eq!(chosen(&fonts, &request(700, FaceSlant::Italic)), 400);
}

#[test]
fn a_family_without_the_wanted_slant_takes_the_other_slanted_face_first() {
    let face = |advance, italic, oblique| {
        Named {
            italic,
            oblique,
            ..Named::new("Test", advance)
        }
        .font()
    };
    let upright = ("upright.ttf", face(100, false, false));
    let italic = provider(
        "no-oblique",
        &[upright.clone(), ("z.ttf", face(200, true, false))],
    );
    let oblique = provider("no-italic", &[upright, ("z.ttf", face(300, false, true))]);
    let asked = |slant| named("Test").with_slant(slant);

    assert_eq!(chosen(&italic, &asked(FaceSlant::Oblique)), 200);
    assert_eq!(chosen(&oblique, &asked(FaceSlant::Italic)), 300);
}

#[test]
fn a_missing_weight_takes_the_next_one_in_css_order() {
    let files: Vec<(String, Vec<u8>)> = [300, 600]
        .into_iter()
        .map(|weight| weighted("Test", weight))
        .collect();
    let files: Vec<(&str, Vec<u8>)> = files
        .iter()
        .map(|(name, data)| (name.as_str(), data.clone()))
        .collect();
    let fonts = provider("weights", &files);
    let at = |weight| chosen(&fonts, &named("Test").with_weight(FaceWeight::new(weight)));

    assert_eq!(at(400), 300, "400 looks up to 500, then below");
    assert_eq!(at(350), 300);
    assert_eq!(at(700), 600);
}

#[test]
fn equal_faces_are_settled_by_path_whatever_order_they_were_written_in() {
    let first = ("a.ttf", Named::new("Test", 100).font());
    let second = ("b.ttf", Named::new("Test", 200).font());

    let forward = provider("forward", &[first.clone(), second.clone()]);
    let backward = provider("backward", &[second, first]);

    assert_eq!(chosen(&forward, &named("Test")), 100);
    assert_eq!(chosen(&backward, &named("Test")), 100);
}

#[test]
fn an_unknown_name_is_skipped_and_no_name_at_all_means_serif() {
    let serif = host_name(GenericFamily::Serif);
    let sans = host_name(GenericFamily::SansSerif);
    let fonts = provider(
        "generics",
        &[
            ("a.ttf", Named::new(sans, 100).font()),
            ("b.ttf", Named::new(serif, 200).font()),
        ],
    );
    let families = FontRequest::new([
        RequestedFamily::Named(Arc::from("no-such-family")),
        RequestedFamily::Generic(GenericFamily::SansSerif),
    ]);

    assert_eq!(chosen(&fonts, &families), 100);
    assert_eq!(chosen(&fonts, &FontRequest::default()), 200);
    assert_eq!(chosen(&fonts, &named("system-ui")), 200);
    // Monospace is not installed, so another generic's family serves.
    let monospace = FontRequest::generic(GenericFamily::Monospace);
    assert_eq!(chosen(&fonts, &monospace), 200);
}

#[test]
fn with_no_generic_installed_the_first_face_that_writes_serves() {
    let symbols = Named {
        characters: &['*'],
        ..Named::new("Symbols", 100)
    };
    let fonts = provider(
        "nameless",
        &[
            ("a.ttf", symbols.font()),
            ("b.ttf", Named::new("Other", 200).font()),
        ],
    );

    assert_eq!(chosen(&fonts, &FontRequest::default()), 200);
}

#[test]
fn every_face_of_a_collection_counts() {
    let bold = Named {
        weight: 700,
        ..Named::new("Test", 300)
    };
    let fonts = provider(
        "collection",
        &[("t.ttc", collection(&[Named::new("Test", 200), bold]))],
    );

    assert_eq!(chosen(&fonts, &named("Test")), 200);
    let heavy = named("Test").with_weight(FaceWeight::new(700));
    assert_eq!(chosen(&fonts, &heavy), 300);
}

#[test]
fn a_variable_face_has_one_id_per_hundred_of_its_axis() {
    let variable = Named {
        weight_axis: Some((300, 800)),
        ..Named::new("Test", 100)
    };
    let fonts = provider("variable", &[("v.ttf", variable.font())]);
    let id = |weight| {
        fonts
            .face(&named("Test").with_weight(FaceWeight::new(weight)))
            .unwrap()
    };

    assert_ne!(id(400), id(700));
    assert_eq!(id(650), id(700));
    assert_eq!(id(100), id(300), "held within the axis");
    assert_eq!(id(900), id(800));
}

#[test]
fn faces_without_outlines_and_broken_files_are_skipped() {
    let mut truncated = Named::new("Test", 100).font();
    truncated.truncate(40);
    let mut huge_collection = b"ttcf".to_vec();
    huge_collection.extend([0, 1, 0, 0]);
    huge_collection.extend(u32::MAX.to_be_bytes());
    let mut past_the_end = Named::new("Test", 100).font();
    // A table record is its tag, a checksum, an offset and a length.
    let record = past_the_end
        .windows(4)
        .position(|tag| tag == b"head")
        .unwrap();
    past_the_end[record + 8..record + 12].copy_from_slice(&u32::MAX.to_be_bytes());
    let fonts = provider(
        "broken",
        &[
            ("a.ttf", Named::new("Test", 100).without_outlines()),
            ("b.ttf", truncated),
            ("c.ttc", huge_collection),
            ("d.ttf", b"not a font at all".to_vec()),
            ("e.ttf", Vec::new()),
            ("f.ttf", past_the_end),
            ("g.ttf", Named::new("Test", 200).font()),
        ],
    );

    assert_eq!(chosen(&fonts, &named("Test")), 200);
}

#[test]
fn a_machine_with_no_font_answers_unavailable() {
    let fonts = provider("empty", &[]);

    assert!(matches!(
        fonts.face(&FontRequest::default()),
        Err(GraphicsError::FontUnavailable { .. })
    ));
}

#[test]
fn a_character_the_face_lacks_is_found_in_list_serif_then_any_family() {
    let with = |family, advance, characters| {
        Named {
            characters,
            ..Named::new(family, advance)
        }
        .font()
    };
    let serif = host_name(GenericFamily::Serif);
    // `Zed-Bold` sorts before `Zed-Regular`, as installed families do.
    let bold = Named {
        weight: 700,
        characters: &['a', 'z'],
        ..Named::new("Zed", 700)
    };
    let fonts = provider(
        "fallback",
        &[
            ("Listed.ttf", with("Listed", 100, &['a', 'l'])),
            ("Main.ttf", with("Main", 200, &['a'])),
            ("Serif.ttf", with(serif, 300, &['a', 'l', 's'])),
            ("Zed-Bold.ttf", bold.font()),
            ("Zed-Regular.ttf", with("Zed", 400, &['a', 'z'])),
        ],
    );
    let request = FontRequest::new([
        RequestedFamily::Named(Arc::from("Main")),
        RequestedFamily::Named(Arc::from("Listed")),
    ]);
    let found = |character| units(&fonts, fonts.face_for_char(&request, character).unwrap());

    assert_eq!(found('l'), 100, "the list comes first");
    assert_eq!(found('s'), 300, "then the default serif");
    assert_eq!(found('z'), 400, "then each family, at the wanted weight");
    assert_eq!(found('?'), 200, "none has it: the primary face");
    let heavy = request.clone().with_weight(FaceWeight::new(700));
    let id = fonts.face_for_char(&heavy, 'z').unwrap();
    assert_eq!(units(&fonts, id), 700);
}

#[test]
fn a_character_no_face_has_is_searched_for_once_whatever_asks() {
    let fonts = provider(
        "lacked",
        &[
            ("a.ttf", Named::new("One", 100).font()),
            ("b.ttf", Named::new("Two", 200).font()),
        ],
    );
    let found = |request: &FontRequest| units(&fonts, fonts.face_for_char(request, '?').unwrap());
    let heavy = named("Two").with_weight(FaceWeight::new(700));

    assert_eq!(found(&named("One")), 100);
    assert_eq!(found(&named("Two")), 200, "each keeps its own primary face");
    assert_eq!(found(&heavy), 200);

    assert_eq!(fonts.character_searches(), 1);
}

#[test]
fn a_dropped_face_is_read_again_under_the_same_id() {
    let fonts = provider(
        "dropped",
        &[
            ("a.ttf", Named::new("One", 100).font()),
            ("b.ttf", Named::new("Two", 200).font()),
        ],
    )
    .with_face_capacity(1);
    let one = fonts.face(&named("One")).unwrap();
    let before = fonts.rasterize(one, GLYPH, SIZE).unwrap();
    let two = fonts.face(&named("Two")).unwrap();
    assert_eq!(units(&fonts, two), 200);
    let reads = fonts.parsed_faces();

    assert_eq!(fonts.face(&named("One")).unwrap(), one);
    let small = FontSize::new(Au::from_raw(50 * graphics::AU_PER_PX));
    assert!(!fonts.rasterize(one, GLYPH, small).unwrap().is_empty());

    assert_eq!(fonts.parsed_faces(), reads + 1);
    assert_eq!(fonts.rasterize(one, GLYPH, SIZE).unwrap(), before);
}
