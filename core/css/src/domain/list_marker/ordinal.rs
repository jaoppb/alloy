//! The number of every list item (WHATWG HTML §4.4.5, "ordinal value"), in two
//! linear passes over the document: a `reversed` list must know how many items
//! it has before it numbers the first one (issue #167: no walk is repeated).

use html::TagName;

use crate::domain::dom_snapshot::NodeRef;

/// What numbering needs to know about one node, in document order.
#[derive(Clone, Copy)]
pub struct ItemFacts<'snapshot> {
    /// The parent's index; `None` at the root.
    pub parent: Option<usize>,
    /// The document node, or `None` for one the styled tree made up.
    pub node: Option<NodeRef<'snapshot>>,
    pub is_list_item: bool,
    /// Whether the node itself is `display: none`.
    pub is_hidden: bool,
}

impl ItemFacts<'_> {
    fn is(self, tag: &TagName) -> bool {
        self.node.and_then(NodeRef::tag) == Some(tag)
    }

    fn is_list(self) -> bool {
        self.is(&TagName::Ol) || self.is(&TagName::Ul) || self.is(&TagName::Menu)
    }

    /// A `<summary>` takes no number (`counter-increment: list-item 0`), and
    /// the built-in one is no document node.
    fn advances_the_count(self) -> bool {
        self.node.is_some() && !self.is(&TagName::Summary)
    }

    fn attribute_integer(self, name: &str) -> Option<i32> {
        self.node
            .and_then(|node| node.attribute(name))
            .and_then(parse_integer)
    }
}

/// What one list owner has counted so far.
#[derive(Clone, Copy, Debug, Default)]
struct Owner {
    items: i32,
    /// The number the next item takes; unset until the first one.
    next: Option<i32>,
    last: i32,
}

/// The `(index, number)` of every list item that generates a box.
pub fn number_items(facts: &[ItemFacts<'_>]) -> Vec<(usize, i32)> {
    let items = list_items(facts);
    let mut owners = vec![Owner::default(); facts.len()];
    for &(index, owner) in &items {
        count(facts.get(index), owners.get_mut(owner));
    }
    let mut numbers = Vec::with_capacity(items.len());
    for (index, owner) in items {
        let (Some(item), Some(list)) = (facts.get(index), facts.get(owner)) else {
            continue;
        };
        let Some(state) = owners.get_mut(owner) else {
            continue;
        };
        numbers.push((index, take_number(*item, *list, state)));
    }
    numbers
}

/// The `(item, list owner)` of every list item outside a `display: none`
/// subtree: the nearest `<ol>`, `<ul>` or `<menu>` above it, else its parent.
fn list_items(facts: &[ItemFacts<'_>]) -> Vec<(usize, usize)> {
    let mut is_hidden = vec![false; facts.len()];
    // The list a child of each node belongs to.
    let mut list_below: Vec<Option<usize>> = vec![None; facts.len()];
    let mut items = Vec::new();
    for (index, fact) in facts.iter().enumerate() {
        let parent = fact.parent;
        let above = parent.and_then(|parent| list_below.get(parent).copied().flatten());
        let hidden =
            fact.is_hidden || parent.is_some_and(|parent| is_hidden.get(parent) == Some(&true));
        if let Some(slot) = is_hidden.get_mut(index) {
            *slot = hidden;
        }
        if let Some(slot) = list_below.get_mut(index) {
            *slot = if fact.is_list() { Some(index) } else { above };
        }
        if fact.is_list_item && !hidden {
            items.push((index, above.or(parent).unwrap_or(index)));
        }
    }
    items
}

fn count(item: Option<&ItemFacts<'_>>, owner: Option<&mut Owner>) {
    let (Some(item), Some(owner)) = (item, owner) else {
        return;
    };
    if item.advances_the_count() {
        owner.items = owner.items.saturating_add(1);
    }
}

fn take_number(item: ItemFacts<'_>, list: ItemFacts<'_>, state: &mut Owner) -> i32 {
    if !item.advances_the_count() {
        return state.last;
    }
    let is_ordered = list.is(&TagName::Ol);
    let is_reversed = is_ordered
        && list
            .node
            .is_some_and(|node| node.attribute("reversed").is_some());
    let start = list.attribute_integer("start").filter(|_| is_ordered);
    let first = if is_reversed { state.items } else { 1 };
    let value = item
        .attribute_integer("value")
        .filter(|_| item.is(&TagName::Li));
    let number = value.or(state.next).or(start).unwrap_or(first);
    let step = if is_reversed { -1 } else { 1 };
    state.next = Some(number.saturating_add(step));
    state.last = number;
    number
}

/// The rules for parsing integers (WHATWG HTML §2.3.4.1): leading white space,
/// an optional sign, digits, and anything after them ignored. A number past
/// the range of `i32` stops at its end.
fn parse_integer(text: &str) -> Option<i32> {
    let text = text.trim_start_matches(|character: char| character.is_ascii_whitespace());
    let is_negative = text.starts_with('-');
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    let mut digits = unsigned
        .chars()
        .map_while(|character| character.to_digit(10))
        .peekable();
    digits.peek()?;
    let number = digits.fold(0_i32, |total, digit| {
        let digit = i32::try_from(digit).unwrap_or(0);
        let tens = total.saturating_mul(10);
        if is_negative {
            tens.saturating_sub(digit)
        } else {
            tens.saturating_add(digit)
        }
    });
    Some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_follow_the_html_rules() {
        assert_eq!(parse_integer(" +12px"), Some(12));
        assert_eq!(parse_integer("-3"), Some(-3));
        assert_eq!(parse_integer("x3"), None);
        assert_eq!(parse_integer("-"), None);
        assert_eq!(parse_integer("99999999999"), Some(i32::MAX));
        assert_eq!(parse_integer("-99999999999"), Some(i32::MIN));
    }
}
