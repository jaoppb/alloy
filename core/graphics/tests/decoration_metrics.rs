//! Where a face asks for its underline and strike-through (issue #57): the
//! `post` and `OS/2` tables, and what is drawn when they say nothing.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

mod support;

use graphics::{
    Au, DecorationMetrics, FontId, FontProvider, FontSize, LineMetrics, TtfParserProvider,
};
use support::Named;

const FACE: FontId = FontId::new(1);

const fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

const fn line(position: i32, thickness: i32) -> LineMetrics {
    LineMetrics::new(au(position), au(thickness))
}

/// At 100px, so that a font unit of 1000 is a tenth of a pixel.
fn of_a_face(lines: Option<[i16; 4]>) -> DecorationMetrics {
    let face = Named {
        lines,
        ..Named::new("Lined", 500)
    };
    let provider = TtfParserProvider::new()
        .with_face(FACE, face.font())
        .unwrap();
    provider
        .metrics(FACE, FontSize::new(au(100)))
        .unwrap()
        .decorations()
}

#[test]
fn the_face_s_tables_say_where_its_lines_are() {
    let metrics = of_a_face(Some([-150, 80, 250, 40]));

    assert_eq!(metrics.underline(), line(15, 8));
    assert_eq!(metrics.strikeout(), line(25, 4));
}

#[test]
fn a_face_saying_nothing_or_zero_gets_fractions_of_the_size() {
    for lines in [None, Some([0, 0, 0, 0])] {
        let metrics = of_a_face(lines);

        assert_eq!(metrics.underline(), line(10, 6), "{lines:?}");
        assert_eq!(metrics.strikeout(), line(30, 6), "{lines:?}");
    }
}

#[test]
fn lines_are_whole_pixels_at_least_one_thick_and_none_at_no_size() {
    let small = DecorationMetrics::new(FontSize::new(au(4)), None, None);
    let none = DecorationMetrics::new(FontSize::ZERO, None, None);

    assert_eq!(small.underline(), line(0, 1));
    assert_eq!(small.strikeout(), line(1, 1));
    assert_eq!(none, DecorationMetrics::default());
}

#[test]
fn a_value_out_of_all_proportion_is_held_to_the_size() {
    let metrics = of_a_face(Some([i16::MIN, i16::MAX, i16::MIN, -5]));

    assert_eq!(metrics.underline(), line(100, 100));
    assert_eq!(metrics.strikeout(), line(-100, 6));
}
