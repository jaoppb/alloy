use graphics::{Au, Point, Size};
use region::ScrollAxis::{Horizontal, Vertical};
use region::{AxisScroll, ContentScroll};

use super::{BarAction, ScrollbarPart, ScrollbarPress, ScrollbarTheme, Scrollbars};

fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).expect("fits")
}

fn at(x: i32, y: i32) -> Point {
    Point::new(au(x), au(y))
}

/// A 200×130 area with a vertical bar: track 100 px, from 15 to 115.
fn vertical(offset: i32, page: i32) -> Scrollbars {
    let scroll = ContentScroll::NONE.with(Vertical, AxisScroll::new(au(offset), au(130), au(page)));
    Scrollbars::new(
        Size::new(au(200), au(130)).expect("size"),
        scroll,
        ScrollbarTheme::DEFAULT,
    )
}

fn handle(bars: &Scrollbars) -> (Au, Au) {
    let span = bars
        .bar(Vertical)
        .and_then(|bar| bar.handle())
        .expect("handle");
    (span.start(), span.length())
}

#[test]
fn the_handle_is_the_visible_share_of_the_page_at_its_offset() {
    assert_eq!(handle(&vertical(0, 260)), (au(15), au(50)));
    assert_eq!(handle(&vertical(130, 260)), (au(65), au(50)));
    assert_eq!(handle(&vertical(65, 260)), (au(40), au(50)));
}

#[test]
fn a_very_long_page_keeps_a_handle_that_can_be_grabbed_and_reaches_both_ends() {
    let top = vertical(0, 1_000_000);
    let bottom = vertical(1_000_000 - 130, 1_000_000);

    assert_eq!(handle(&top), (au(15), au(30)));
    assert_eq!(handle(&bottom), (au(85), au(30)));
}

#[test]
fn a_page_that_fits_has_arrows_and_no_handle() {
    let bars = vertical(0, 130);

    assert!(bars.bar(Vertical).and_then(|bar| bar.handle()).is_none());
    let (_, action) = ScrollbarPress::begin(&bars, at(190, 60)).expect("on the bar");
    assert_eq!(action, None);
}

#[test]
fn a_press_left_of_the_strip_is_on_the_page() {
    let bars = vertical(0, 260);

    assert!(ScrollbarPress::begin(&bars, at(184, 60)).is_none());
    assert!(!bars.covers(at(184, 60)));
    assert!(bars.covers(at(185, 60)));
}

#[test]
fn a_dragged_handle_keeps_its_grab_and_follows_outside_the_strip() {
    let bars = vertical(0, 260);
    let (mut press, action) = ScrollbarPress::begin(&bars, at(190, 20)).expect("on the handle");
    assert_eq!(action, None);

    let moved = press.dragged(&bars, at(-500, 45));
    let past = press.dragged(&bars, at(900, 4_000));

    let to = |offset| {
        Some(BarAction::ScrollTo {
            axis: Vertical,
            offset,
        })
    };
    assert_eq!(moved, to(au(65)));
    assert_eq!(past, to(au(130)));
}

#[test]
fn a_press_on_the_track_centres_the_handle_there_and_goes_on_as_a_drag() {
    let bars = vertical(0, 260);

    let (mut press, action) = ScrollbarPress::begin(&bars, at(190, 90)).expect("on the track");

    let to = |offset| {
        Some(BarAction::ScrollTo {
            axis: Vertical,
            offset,
        })
    };
    assert_eq!(action, to(au(130)));
    assert_eq!(press.spot().part, ScrollbarPart::Handle);
    assert_eq!(press.dragged(&bars, at(190, 65)), to(au(65)));
}

#[test]
fn a_held_arrow_repeats_after_a_delay_and_pauses_off_the_button() {
    let bars = vertical(0, 260);
    let (mut press, action) = ScrollbarPress::begin(&bars, at(190, 120)).expect("on the arrow");
    let step = Some(BarAction::ScrollBy {
        axis: Vertical,
        distance: au(40),
    });
    assert_eq!(action, step);

    let waiting: Vec<_> = (0..5).map(|_| press.ticked(&bars, at(190, 120))).collect();

    assert!(waiting.iter().all(Option::is_none));
    assert_eq!(press.ticked(&bars, at(190, 120)), step);
    assert_eq!(press.ticked(&bars, at(190, 60)), None);
    assert_eq!(press.ticked(&bars, at(190, 120)), step);
}

#[test]
fn with_both_bars_each_strip_stops_at_the_corner() {
    let axis = AxisScroll::new(au(0), au(100), au(300));
    let scroll = ContentScroll::NONE
        .with(Vertical, axis)
        .with(Horizontal, axis);
    let area = Size::new(au(200), au(130)).expect("size");

    let bars = Scrollbars::new(area, scroll, ScrollbarTheme::DEFAULT);

    let strips = [bars.strip(Vertical), bars.strip(Horizontal)];
    let ends = strips.map(|strip| strip.map(|strip| (strip.max_x(), strip.max_y())));
    assert_eq!(ends, [Some((au(200), au(115))), Some((au(185), au(130)))]);
    assert!(bars.covers(at(190, 120)));
    assert_eq!(bars.spot_at(at(190, 120)), None);
}

#[test]
fn moving_across_a_bar_leaves_a_long_page_where_it_is() {
    let bars = vertical(123_456, 1_000_000);
    let (mut press, _) = ScrollbarPress::begin(&bars, at(190, 30)).expect("on the handle");

    assert_eq!(press.dragged(&bars, at(100, 30)), None);
}
