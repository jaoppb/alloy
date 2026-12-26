//! The stack of open elements, answering every scope question without walking it.
//!
//! Each element carries the answers for the stack that ends at it, computed once from the element
//! below, so truncating the stack keeps them right. A per-tag index finds end-tag targets. Without
//! both, deeply nested input costs quadratic time (#166).

use std::collections::BTreeMap;

use crate::domain::handle::NodeHandle;
use crate::domain::namespace::Namespace;
use crate::domain::tag::TagName;

/// What an open `<template>` has seen (WHATWG §13.2.6.4.22 "in template"):
/// until a body start tag decides its mode, it ignores end tags such as `</p>`.
/// It means nothing on any other element.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TemplateMode {
    Undecided,
    Body,
}

pub struct OpenElement {
    tag: TagName,
    namespace: Namespace,
    handle: NodeHandle,
    template_mode: TemplateMode,
}

impl OpenElement {
    pub const fn new(tag: TagName, namespace: Namespace, handle: NodeHandle) -> Self {
        Self {
            tag,
            namespace,
            handle,
            template_mode: TemplateMode::Undecided,
        }
    }

    pub const fn tag(&self) -> &TagName {
        &self.tag
    }

    pub const fn namespace(&self) -> Namespace {
        self.namespace
    }

    pub const fn handle(&self) -> NodeHandle {
        self.handle
    }

    fn is_html_template(&self) -> bool {
        self.tag == TagName::Template && !self.namespace.is_foreign()
    }

    pub fn is_undecided_template(&self) -> bool {
        self.is_html_template() && self.template_mode == TemplateMode::Undecided
    }
}

/// Positions of the elements an omission rule would act on, as seen from one stack entry.
#[derive(Clone, Copy, Default)]
struct Scopes {
    template: Option<usize>,
    paragraph: Option<usize>,
    list_item: Option<usize>,
    definition_item: Option<usize>,
    select: Option<usize>,
}

impl Scopes {
    /// The scopes once `open` sits at `position` on top of these.
    fn with(self, open: &OpenElement, position: usize) -> Self {
        let here = Some(position);
        let html_select = open.tag == TagName::Select && !open.namespace.is_foreign();
        let ends_button_scope = open.tag.is_button_scope_boundary(open.namespace);
        let ends_element_scope = open.tag.is_element_scope_boundary(open.namespace);
        let ends_list_scope = open.tag.is_list_item_scope_boundary();
        Self {
            template: if open.is_html_template() {
                here
            } else {
                self.template
            },
            // A boundary hides what is below it, even when it is looked for itself.
            paragraph: scoped(
                !ends_button_scope && open.tag == TagName::P,
                ends_button_scope,
                here,
                self.paragraph,
            ),
            list_item: scoped(
                open.tag == TagName::Li,
                ends_list_scope,
                here,
                self.list_item,
            ),
            definition_item: scoped(
                open.tag.closes_definition_item(),
                ends_list_scope,
                here,
                self.definition_item,
            ),
            select: scoped(html_select, ends_element_scope, here, self.select),
        }
    }
}

const fn scoped(
    is_target: bool,
    is_boundary: bool,
    here: Option<usize>,
    below: Option<usize>,
) -> Option<usize> {
    if is_target {
        return here;
    }
    if is_boundary {
        return None;
    }
    below
}

struct Entry {
    element: OpenElement,
    scopes: Scopes,
}

#[derive(Default)]
pub struct OpenElements {
    entries: Vec<Entry>,
    positions: BTreeMap<TagName, Vec<usize>>,
}

impl OpenElements {
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            positions: BTreeMap::new(),
        }
    }

    pub fn push(&mut self, element: OpenElement) {
        let position = self.entries.len();
        let scopes = self.scopes().with(&element, position);
        self.positions
            .entry(element.tag.clone())
            .or_default()
            .push(position);
        self.entries.push(Entry { element, scopes });
    }

    pub fn pop(&mut self) {
        let Some(entry) = self.entries.pop() else {
            return;
        };
        if let Some(positions) = self.positions.get_mut(&entry.element.tag) {
            positions.pop();
        }
    }

    /// Closes the element at `length` and everything above it.
    pub fn truncate(&mut self, length: usize) {
        while self.entries.len() > length {
            self.pop();
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.positions.clear();
    }

    pub fn current(&self) -> Option<&OpenElement> {
        self.entries.last().map(|entry| &entry.element)
    }

    /// The elements from `position` to the current one.
    pub fn from(&self, position: usize) -> impl Iterator<Item = &OpenElement> {
        self.entries
            .iter()
            .skip(position)
            .map(|entry| &entry.element)
    }

    /// The nearest open element named `tag`, in any namespace.
    pub fn last_position(&self, tag: &TagName) -> Option<usize> {
        self.positions.get(tag)?.last().copied()
    }

    /// WHATWG §13.2.4.2 "has a `p` element in button scope": the position of
    /// the nearest open `<p>` with no scope boundary above it.
    pub fn paragraph_in_button_scope(&self) -> Option<usize> {
        self.scopes().paragraph
    }

    pub fn list_item_in_scope(&self) -> Option<usize> {
        self.scopes().list_item
    }

    pub fn definition_item_in_scope(&self) -> Option<usize> {
        self.scopes().definition_item
    }

    /// The nearest open HTML `<select>` with no element scope boundary above it.
    pub fn select_in_scope(&self) -> Option<usize> {
        self.scopes().select
    }

    /// A start tag reached the innermost open HTML `<template>`, if there is one.
    pub fn put_template_in_body_mode(&mut self) {
        let template = self.scopes().template;
        if let Some(entry) = template.and_then(|position| self.entries.get_mut(position)) {
            entry.element.template_mode = TemplateMode::Body;
        }
    }

    fn scopes(&self) -> Scopes {
        self.entries
            .last()
            .map_or_else(Scopes::default, |entry| entry.scopes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The walk down the stack that the cached answers replace.
    fn walk(
        stack: &OpenElements,
        is_target: impl Fn(&OpenElement) -> bool,
        is_boundary: impl Fn(&OpenElement) -> bool,
    ) -> Option<usize> {
        for (position, entry) in stack.entries.iter().enumerate().rev() {
            if is_target(&entry.element) {
                return Some(position);
            }
            if is_boundary(&entry.element) {
                return None;
            }
        }
        None
    }

    fn assert_matches_walks(stack: &OpenElements) {
        let button = |open: &OpenElement| open.tag.is_button_scope_boundary(open.namespace);
        let list = |open: &OpenElement| open.tag.is_list_item_scope_boundary();
        let paragraph = |open: &OpenElement| open.tag == TagName::P && !button(open);
        assert_eq!(
            stack.paragraph_in_button_scope(),
            walk(stack, paragraph, button)
        );
        assert_eq!(
            stack.list_item_in_scope(),
            walk(stack, |open| open.tag == TagName::Li, list)
        );
        assert_eq!(
            stack.definition_item_in_scope(),
            walk(stack, |open| open.tag.closes_definition_item(), list)
        );
        assert_eq!(
            stack.select_in_scope(),
            walk(
                stack,
                |open| open.tag == TagName::Select && !open.namespace.is_foreign(),
                |open| open.tag.is_element_scope_boundary(open.namespace),
            )
        );
        assert_eq!(
            stack.scopes().template,
            walk(stack, OpenElement::is_html_template, |_| false)
        );
        for tag in [TagName::Head, TagName::Template, TagName::P, TagName::Div] {
            assert_eq!(
                stack.last_position(&tag),
                walk(stack, |open| open.tag == tag, |_| false)
            );
        }
    }

    #[test]
    fn cached_scopes_agree_with_walking_the_stack_after_any_push_and_truncate() {
        let names = [
            "div", "span", "p", "li", "ul", "dd", "dt", "select", "template", "button", "table",
            "head", "title", "mi",
        ];
        let namespaces = [Namespace::Html, Namespace::Svg, Namespace::MathMl];
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            usize::try_from(seed % u64::try_from(below).unwrap_or(1)).unwrap_or(0)
        };
        let mut stack = OpenElements::default();
        for _ in 0..20_000 {
            if next(8) == 0 {
                stack.truncate(next(stack.entries.len().saturating_add(1)));
            } else {
                let tag = TagName::new(names[next(names.len())]).expect("valid tag name");
                let namespace = namespaces[next(namespaces.len())];
                stack.push(OpenElement::new(tag, namespace, NodeHandle::root()));
            }
            assert_matches_walks(&stack);
        }
    }
}
