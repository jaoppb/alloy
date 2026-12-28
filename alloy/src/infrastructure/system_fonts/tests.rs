use std::sync::atomic::{AtomicUsize, Ordering};

use css::{CascadeResolver, UaCascade};
use platform::{UiFontFamily, UiFontSize, UiFontWeight};

use super::*;

/// A host that counts the questions and answers after `delay`.
#[derive(Debug, Default)]
struct Host {
    asked: Arc<AtomicUsize>,
    delay: Duration,
}

impl UiFontQuery for Host {
    fn ui_fonts(&self, _deadline: Instant) -> UiFonts {
        self.asked.fetch_add(1, Ordering::SeqCst);
        thread::sleep(self.delay);
        let family = UiFontFamily::new("Host Sans").unwrap();
        let size = UiFontSize::from_pixels(14.0).unwrap();
        let bold = UiFontWeight::new(700).unwrap();
        let font = UiFont::new(family, size)
            .with_weight(bold)
            .with_slant(UiFontSlant::Italic);
        UiFonts::uniform(&font)
    }
}

fn cascade(html: &str, fonts: Arc<dyn SystemFonts>) {
    let tree = crate::application::html_parse::parse_html(html).unwrap();
    let snapshot = css::snapshot(&tree, tree.document());
    let sheets = css::collect_style_sheets(&snapshot);
    UaCascade::new()
        .with_system_fonts(fonts)
        .resolve(&snapshot, &sheets)
        .unwrap();
}

fn name_of(style: &SystemFontStyle) -> String {
    style
        .family()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn a_page_without_a_system_keyword_asks_nothing() {
    let host = Host::default();
    let asked = Arc::clone(&host.asked);
    let page =
        "<style>p { font: bold 12px serif; font-family: menu }</style><p>a<button>b</button>";

    cascade(page, Arc::new(HostSystemFonts::new(host)));

    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

#[test]
fn the_host_is_asked_once_and_its_font_used() {
    let host = Host::default();
    let asked = Arc::clone(&host.asked);
    let fonts = HostSystemFonts::new(host);

    let style = fonts.system_font(SystemFont::Caption);
    let again = fonts.system_font(SystemFont::Menu);

    assert_eq!(name_of(&style), "Host Sans, sans-serif");
    assert_eq!(style.size(), Au::from_px(Px::new(14.0)).unwrap());
    assert_eq!(style.style(), FontStyle::Italic);
    assert_eq!(style.weight(), FontWeight::BOLD);
    assert_eq!(again, style);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[test]
fn a_slow_host_is_not_waited_for_and_the_default_stays() {
    let host = Host {
        delay: Duration::from_secs(30),
        ..Host::default()
    };
    let asked = Arc::clone(&host.asked);
    let fonts = HostSystemFonts::new(host);
    let started = Instant::now();

    let style = fonts.system_font(SystemFont::Caption);
    let again = fonts.system_font(SystemFont::Caption);

    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(style, DefaultSystemFonts.system_font(SystemFont::Caption));
    assert_eq!(again, style);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}
