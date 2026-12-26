//! A document's external style sheets, each in the place the document gave it.

use css::StyleSheetSet;

use crate::domain::{Retention, StylesheetRequest};

#[derive(Clone, Debug)]
struct Slot {
    request: StylesheetRequest,
    answer: Option<Answer>,
}

#[derive(Clone, Debug)]
struct Answer {
    sheet: StyleSheetSet,
    bytes: usize,
    retention: Retention,
}

/// The sheets asked for, in document order. A sheet fetched again takes its old
/// place, so the cascade does not depend on the order the answers arrive in.
#[derive(Clone, Debug, Default)]
pub struct StylesheetSlots(Vec<Slot>);

impl StylesheetSlots {
    pub(crate) fn await_answer(&mut self, request: StylesheetRequest) {
        self.0.push(Slot {
            request,
            answer: None,
        });
    }

    /// Records the `sheet` of `bytes` of source that answered `request`.
    pub(crate) fn answer(
        &mut self,
        request: &StylesheetRequest,
        sheet: StyleSheetSet,
        bytes: usize,
        retention: Retention,
    ) {
        let answer = Some(Answer {
            sheet,
            bytes,
            retention,
        });
        let waiting = self
            .0
            .iter_mut()
            .find(|slot| slot.answer.is_none() && slot.request == *request);
        match waiting {
            Some(slot) => slot.answer = answer,
            None => self.0.push(Slot {
                request: request.clone(),
                answer,
            }),
        }
    }

    /// Every sheet that arrived, in document order.
    pub(crate) fn composed(&self) -> StyleSheetSet {
        let mut composed = StyleSheetSet::new();
        for answer in self.0.iter().filter_map(|slot| slot.answer.as_ref()) {
            composed.absorb(answer.sheet.clone());
        }
        composed
    }

    /// Forgets the answers that are not to be kept.
    pub(crate) fn discard_unkept(&mut self) {
        for slot in &mut self.0 {
            let unkept = slot
                .answer
                .as_ref()
                .is_some_and(|answer| answer.retention == Retention::Discard);
            if unkept {
                slot.answer = None;
            }
        }
    }

    /// The requests with no answer.
    pub(crate) fn unanswered(&self) -> impl Iterator<Item = &StylesheetRequest> {
        self.0
            .iter()
            .filter(|slot| slot.answer.is_none())
            .map(|slot| &slot.request)
    }

    pub(crate) fn source_bytes(&self) -> usize {
        self.0
            .iter()
            .filter_map(|slot| slot.answer.as_ref())
            .fold(0, |sum, answer| sum.saturating_add(answer.bytes))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use css::{MediaQuery, Origin, parse_stylesheet};
    use network::Url;

    use super::StylesheetSlots;
    use crate::domain::{Retention, StylesheetRequest};

    fn request(path: &str) -> StylesheetRequest {
        let url = Url::parse(&format!("http://example.com/{path}")).unwrap();
        StylesheetRequest::new(url, MediaQuery::always())
    }

    #[test]
    fn sheets_cascade_in_document_order_whatever_order_they_arrive_in() {
        let mut slots = StylesheetSlots::default();
        slots.await_answer(request("one"));
        slots.await_answer(request("two"));
        let first = parse_stylesheet("p { color: red }", Origin::Author);
        let second = parse_stylesheet("p { color: blue }", Origin::Author);

        slots.answer(&request("two"), second.clone(), 1, Retention::Keep);
        slots.answer(&request("one"), first.clone(), 1, Retention::Discard);

        let mut expected = first.clone();
        expected.absorb(second.clone());
        assert_eq!(slots.composed(), expected);

        slots.discard_unkept();
        assert_eq!(slots.composed(), second);
        assert_eq!(slots.source_bytes(), 1);

        slots.answer(&request("one"), first, 1, Retention::Keep);
        assert_eq!(slots.composed(), expected);
    }
}
