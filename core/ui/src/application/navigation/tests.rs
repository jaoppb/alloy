//! The buttons through the chrome controller: where they are, what a click
//! does and how they are drawn.

use core::time::Duration;

use graphics::{Au, Color, DisplayCommand, DisplayListBuilder, SyntheticFontProvider};
use platform::HostOs;
use window::{Modifiers, PhysicalPosition, SurfaceSize};

use super::paint_navigation;
use crate::application::input::UiController;
use crate::application::omnibox::BarLayout;
use crate::domain::input::{FocusTarget, Keymap, UiEffect};
use crate::domain::navigation::{ButtonHighlight, NavigationButton, NavigationFacts};
use crate::domain::render_tree::{UiHitTarget, UiRenderTree};
use crate::domain::theme::OmniboxTheme;

const BACK: PhysicalPosition = PhysicalPosition::new(22.0, 21.0);
const FORWARD: PhysicalPosition = PhysicalPosition::new(52.0, 21.0);
const RELOAD: PhysicalPosition = PhysicalPosition::new(82.0, 21.0);
const BAR: PhysicalPosition = PhysicalPosition::new(300.0, 21.0);

fn tree(width: u32) -> UiRenderTree {
    let viewport = SurfaceSize::new(width, 600).unwrap();
    UiRenderTree::build(viewport, &OmniboxTheme::DEFAULT, []).unwrap()
}

fn everything() -> NavigationFacts {
    NavigationFacts::default()
        .with_back()
        .with_forward()
        .with_reload()
}

fn controller(facts: NavigationFacts) -> UiController {
    let mut controller = UiController::new(Keymap::for_host(HostOs::Other), HostOs::Other);
    controller.set_navigation(facts);
    controller
}

/// Presses at `from`, releases at `to` and answers with what was asked for.
fn click(
    controller: &mut UiController,
    from: PhysicalPosition,
    to: PhysicalPosition,
) -> Vec<UiEffect> {
    let tree = tree(800);
    let font = SyntheticFontProvider::new();
    let width = Au::from_whole_px(800).unwrap();
    let layout = BarLayout::new(&OmniboxTheme::DEFAULT, width, &font);
    let pressed = controller.handle_press(&tree, from, Modifiers::NONE, Duration::ZERO, &layout);
    let asked = pressed
        .into_iter()
        .any(|effect| effect != UiEffect::ChromeDamaged);
    assert!(!asked, "nothing is asked for on press");
    let released = controller.pointer_released(&tree, to, &layout);
    released.into_iter().collect()
}

#[test]
fn a_click_on_each_button_asks_for_what_it_shows() {
    let mut chrome = controller(everything());
    assert_eq!(click(&mut chrome, BACK, BACK), [UiEffect::GoBack]);
    assert_eq!(click(&mut chrome, FORWARD, FORWARD), [UiEffect::GoForward]);
    assert_eq!(click(&mut chrome, RELOAD, RELOAD), [UiEffect::Reload]);

    let mut loading = controller(everything().with_loading());
    assert_eq!(click(&mut loading, RELOAD, RELOAD), [UiEffect::Stop]);
}

#[test]
fn a_disabled_button_does_nothing() {
    let mut chrome = controller(NavigationFacts::default());

    for button in [BACK, FORWARD, RELOAD] {
        assert!(click(&mut chrome, button, button).is_empty());
    }
    assert_eq!(chrome.focus(), FocusTarget::Content);
}

#[test]
fn a_release_off_the_button_does_nothing() {
    let mut chrome = controller(everything());

    assert!(click(&mut chrome, BACK, FORWARD).is_empty());
    assert!(click(&mut chrome, BACK, BAR).is_empty());
    assert!(click(&mut chrome, BACK, PhysicalPosition::new(-5.0, 21.0)).is_empty());
}

#[test]
fn a_press_on_a_button_leaves_the_focus_where_it_is() {
    let mut chrome = controller(everything());
    click(&mut chrome, BAR, BAR);
    assert_eq!(chrome.focus(), FocusTarget::Omnibox);

    click(&mut chrome, BACK, BACK);

    assert_eq!(chrome.focus(), FocusTarget::Omnibox);
}

#[test]
fn a_stop_held_while_the_page_finishes_does_not_reload_it() {
    let tree = tree(800);
    let font = SyntheticFontProvider::new();
    let width = Au::from_whole_px(800).unwrap();
    let layout = BarLayout::new(&OmniboxTheme::DEFAULT, width, &font);
    let mut chrome = controller(everything().with_loading());
    let _ = chrome.handle_press(&tree, RELOAD, Modifiers::NONE, Duration::ZERO, &layout);

    let _ = chrome.set_navigation(everything());
    let released = chrome.pointer_released(&tree, RELOAD, &layout);

    assert!(released.into_iter().next().is_none());
}

#[test]
fn the_pointer_hovers_and_holds_one_button_and_sliding_back_holds_it_again() {
    let tree = tree(800);
    let font = SyntheticFontProvider::new();
    let width = Au::from_whole_px(800).unwrap();
    let layout = BarLayout::new(&OmniboxTheme::DEFAULT, width, &font);
    let mut chrome = controller(everything());
    let back = Some(NavigationButton::Back);
    let highlight = |chrome: &UiController, at| chrome.button_highlight(&tree, Some(at));
    assert_eq!(highlight(&chrome, BACK), ButtonHighlight::new(back, None));

    let _ = chrome.handle_press(&tree, BACK, Modifiers::NONE, Duration::ZERO, &layout);
    assert_eq!(highlight(&chrome, BACK), ButtonHighlight::new(back, back));
    assert_eq!(highlight(&chrome, FORWARD), ButtonHighlight::default());
    assert_eq!(highlight(&chrome, BACK), ButtonHighlight::new(back, back));
}

#[test]
fn a_narrow_window_has_no_buttons_and_gives_the_bar_their_room() {
    let at_back = |width| tree(width).hit_test(BACK);
    let theme = OmniboxTheme::DEFAULT;
    let box_left = |width: i32| {
        let bounds = theme.input_box_bounds(Au::from_whole_px(width).unwrap());
        bounds.map(graphics::Rect::min_x)
    };

    assert_eq!(
        at_back(320),
        Some(UiHitTarget::Button(NavigationButton::Back))
    );
    assert_eq!(
        at_back(236),
        Some(UiHitTarget::Button(NavigationButton::Back))
    );
    assert_eq!(at_back(235), Some(UiHitTarget::Omnibox));
    assert_eq!(box_left(236), Au::from_whole_px(104));
    assert_eq!(box_left(235), Au::from_whole_px(12));
}

fn painted(width: i32, facts: NavigationFacts, highlight: ButtonHighlight) -> Vec<Color> {
    let mut builder = DisplayListBuilder::new();
    let width = Au::from_whole_px(width).unwrap();
    paint_navigation(
        &OmniboxTheme::DEFAULT,
        width,
        facts,
        highlight,
        &mut builder,
    )
    .unwrap();
    let list = builder.build().unwrap();
    list.iter()
        .filter_map(|command| match command {
            DisplayCommand::DrawRect { color, .. } => Some(*color),
            _ => None,
        })
        .collect()
}

#[test]
fn a_disabled_button_is_faded_and_never_highlighted() {
    let theme = *OmniboxTheme::DEFAULT.navigation();
    let back = Some(NavigationButton::Back);
    let held = ButtonHighlight::new(back, back);

    let disabled = painted(800, NavigationFacts::default(), held);
    let enabled = painted(800, everything(), held);

    assert!(disabled.iter().all(|&color| color == theme.icon_disabled()));
    assert_eq!(enabled.first(), Some(&theme.pressed()));
    assert!(enabled.iter().skip(1).all(|&color| color == theme.icon()));
    assert!(painted(200, everything(), held).is_empty());
}
