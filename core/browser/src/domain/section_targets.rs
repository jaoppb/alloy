//! [`SectionTargets`] — where a section link may scroll to (#371).

use std::collections::HashMap;

use graphics::Point;
use network::Fragment;

/// The places of one laid-out document that a fragment can name, in document
/// coordinates. A place with no box is `None`: it is found, and goes nowhere.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SectionTargets {
    ids: HashMap<String, Option<Point>>,
    anchors: HashMap<String, Option<Point>>,
}

impl SectionTargets {
    /// Records an element's `id`; the first of a repeated one wins.
    pub fn add_id(&mut self, id: &str, at: Option<Point>) {
        self.ids.entry(id.to_owned()).or_insert(at);
    }

    /// Records an `<a name>`; the first of a repeated one wins.
    pub fn add_anchor_name(&mut self, name: &str, at: Option<Point>) {
        self.anchors.entry(name.to_owned()).or_insert(at);
    }

    /// Where `fragment` points: an `id` as written, then percent-decoded, then
    /// an `<a name>` the same way. An empty fragment, or `top` naming nothing,
    /// is the top of the page. `None` when it points nowhere.
    #[must_use]
    pub fn find(&self, fragment: &Fragment) -> Option<Point> {
        let written = fragment.as_str();
        if written.is_empty() {
            return Some(Point::ORIGIN);
        }
        let decoded = fragment.decoded();
        let named = [&self.ids, &self.anchors]
            .into_iter()
            .find_map(|places| places.get(written).or_else(|| places.get(&decoded)));
        named.map_or_else(
            || written.eq_ignore_ascii_case("top").then_some(Point::ORIGIN),
            |at| *at,
        )
    }
}
