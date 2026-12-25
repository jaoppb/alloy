//! HTML5 tree builder implementing the [`TokenSink`] port on top of a [`TreeSink`].

use crate::application::ports::{RawKind, TokenSink, TokenSinkResult, TreeSink};
use crate::domain::attribute::AttributeList;
use crate::domain::diagnostic::{ParseDiagnostic, ParseErrorCode};
use crate::domain::error::HtmlError;
use crate::domain::handle::NodeHandle;
use crate::domain::location::SourceLocation;
use crate::domain::namespace::Namespace;
use crate::domain::tag::TagName;
use crate::domain::text::Text;
use crate::domain::token::{DoctypeToken, TagToken, Token};

struct OpenElement {
    tag: TagName,
    namespace: Namespace,
    handle: NodeHandle,
    template_mode: TemplateMode,
}

impl OpenElement {
    const fn new(tag: TagName, namespace: Namespace, handle: NodeHandle) -> Self {
        Self {
            tag,
            namespace,
            handle,
            template_mode: TemplateMode::Undecided,
        }
    }

    fn is_html_template(&self) -> bool {
        self.tag == TagName::Template && !self.namespace.is_foreign()
    }
}

/// What an open `<template>` has seen (WHATWG §13.2.6.4.22 "in template"):
/// until a body start tag decides its mode, it ignores end tags such as `</p>`.
/// It means nothing on any other element.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TemplateMode {
    Undecided,
    Body,
}

/// Builds a tree structure by consuming tokens and applying HTML5 tree construction rules.
pub struct TreeBuilder<'a, S: TreeSink + ?Sized> {
    sink: &'a mut S,
    open_elements: Vec<OpenElement>,
    html_handle: Option<NodeHandle>,
    head_handle: Option<NodeHandle>,
    body_handle: Option<NodeHandle>,
    in_head: bool,
}

impl<'a, S: TreeSink + ?Sized> TreeBuilder<'a, S> {
    /// Create a new tree builder using the specified [`TreeSink`].
    #[must_use]
    pub const fn new(sink: &'a mut S) -> Self {
        Self {
            sink,
            open_elements: Vec::new(),
            html_handle: None,
            head_handle: None,
            body_handle: None,
            in_head: false,
        }
    }

    fn report(&mut self, code: ParseErrorCode, location: SourceLocation) {
        self.sink.parse_error(ParseDiagnostic::new(code, location));
    }

    fn current_namespace(&self) -> Namespace {
        self.open_elements
            .last()
            .map_or(Namespace::Html, |open| open.namespace)
    }

    fn current_parent(&self) -> NodeHandle {
        if let Some(open) = self.open_elements.last() {
            return open.handle;
        }
        if let Some(body) = self.body_handle {
            return body;
        }
        if let Some(html) = self.html_handle {
            return html;
        }
        self.sink.root_node()
    }

    fn ensure_html_element(&mut self) -> Result<NodeHandle, HtmlError> {
        if let Some(handle) = self.html_handle {
            return Ok(handle);
        }

        let empty_attributes = AttributeList::new();
        let tag = TagName::Html;
        let handle = self
            .sink
            .create_element(tag.clone(), Namespace::Html, &empty_attributes)?;
        let root = self.sink.root_node();
        self.sink.append_child(root, handle)?;
        self.html_handle = Some(handle);
        self.open_elements
            .push(OpenElement::new(tag, Namespace::Html, handle));
        Ok(handle)
    }

    fn ensure_body_element(&mut self) -> Result<NodeHandle, HtmlError> {
        if let Some(handle) = self.body_handle {
            return Ok(handle);
        }

        self.ensure_html_element()?;
        if self.in_head {
            self.pop_head();
        }

        let html = self.html_handle.unwrap_or_else(|| self.sink.root_node());
        let empty_attributes = AttributeList::new();
        let tag = TagName::Body;
        let handle = self
            .sink
            .create_element(tag.clone(), Namespace::Html, &empty_attributes)?;
        self.sink.append_child(html, handle)?;
        self.body_handle = Some(handle);
        self.open_elements
            .push(OpenElement::new(tag, Namespace::Html, handle));
        Ok(handle)
    }

    /// Whether a start tag may end the head: always, unless a `<template>` is
    /// open above `<head>` — its children belong to the template (#84).
    fn head_can_end(&self) -> bool {
        let mut above_head = self
            .open_elements
            .iter()
            .rev()
            .take_while(|open| open.tag != TagName::Head);
        self.in_head && !above_head.any(|open| open.tag == TagName::Template)
    }

    fn pop_head(&mut self) {
        while let Some(index) = self
            .open_elements
            .iter()
            .rposition(|e| e.tag == TagName::Head)
        {
            self.open_elements.truncate(index);
        }
        self.in_head = false;
    }

    fn pop_to_html_namespace(&mut self) {
        while let Some(open) = self.open_elements.last() {
            if !open.namespace.is_foreign() {
                break;
            }
            self.open_elements.pop();
        }
    }

    /// A start tag that is not head content puts the innermost open
    /// `<template>` in body mode.
    fn decide_template_mode(&mut self, tag_name: &TagName) {
        if tag_name.keeps_template_mode() {
            return;
        }
        let template = self
            .open_elements
            .iter_mut()
            .rev()
            .find(|open| open.is_html_template());
        if let Some(open) = template {
            open.template_mode = TemplateMode::Body;
        }
    }

    /// Whether the current node is a `<template>` no body start tag has reached.
    fn is_in_undecided_template(&self) -> bool {
        self.open_elements.last().is_some_and(|open| {
            open.is_html_template() && open.template_mode == TemplateMode::Undecided
        })
    }

    fn process_foreign_start_tag(
        &mut self,
        tag: &TagToken,
        namespace: Namespace,
    ) -> Result<TokenSinkResult, HtmlError> {
        let parent = self.current_parent();
        let handle =
            self.sink
                .create_element(tag.tag_name().clone(), namespace, tag.attributes())?;
        self.sink.append_child(parent, handle)?;

        if !tag.is_self_closing() {
            self.open_elements
                .push(OpenElement::new(tag.tag_name().clone(), namespace, handle));
        }
        Ok(TokenSinkResult::Continue)
    }

    fn handle_start_tag(&mut self, tag: &TagToken) -> Result<TokenSinkResult, HtmlError> {
        let current_ns = self.current_namespace();
        let breaks_out = tag
            .tag_name()
            .breaks_out_of_foreign_content(tag.attributes());
        if current_ns.is_foreign() && !breaks_out {
            return self.process_foreign_start_tag(tag, current_ns);
        }
        if current_ns.is_foreign() {
            self.pop_to_html_namespace();
        }
        self.decide_template_mode(tag.tag_name());

        match tag.tag_name() {
            TagName::Html => return self.process_html_start_tag(tag),
            TagName::Head => return self.process_head_start_tag(tag),
            TagName::Body => return self.process_body_start_tag(tag),
            _ => {}
        }

        // Body content ends the head, also from inside a head `<noscript>`
        // (§13.2.6.4.5); a `<template>`'s children stay in the template (#84).
        if self.head_can_end() && !tag.tag_name().is_head_content() {
            self.pop_head();
        }

        if !self.in_head && self.body_handle.is_none() {
            self.ensure_body_element()?;
        }

        if matches!(tag.tag_name(), TagName::Select | TagName::Input) {
            let closed = self.close_open_select(tag.location());
            // A `<select>` inside a `<select>` only closes it (§13.2.6.4.7).
            if closed && *tag.tag_name() == TagName::Select {
                return Ok(TokenSinkResult::Continue);
            }
        }

        self.apply_omission_rules(tag.tag_name(), tag.location());

        let namespace = namespace_for_tag(tag.name());
        let parent = self.current_parent();
        let handle =
            self.sink
                .create_element(tag.tag_name().clone(), namespace, tag.attributes())?;
        self.sink.append_child(parent, handle)?;

        let is_void = tag.tag_name().is_void() || tag.is_self_closing();
        if !is_void {
            self.open_elements
                .push(OpenElement::new(tag.tag_name().clone(), namespace, handle));
        }

        match tag.tag_name() {
            TagName::Script => return Ok(TokenSinkResult::SwitchToRawText(RawKind::Script)),
            TagName::Style => return Ok(TokenSinkResult::SwitchToRawText(RawKind::Style)),
            TagName::Textarea => return Ok(TokenSinkResult::SwitchToRawText(RawKind::Textarea)),
            TagName::Title => return Ok(TokenSinkResult::SwitchToRawText(RawKind::Title)),
            _ => {}
        }

        Ok(TokenSinkResult::Continue)
    }

    fn process_html_start_tag(&mut self, tag: &TagToken) -> Result<TokenSinkResult, HtmlError> {
        if let Some(existing) = self.html_handle {
            return self.merge_repeated_start_tag(
                existing,
                ParseErrorCode::UnexpectedHtmlStartTag,
                tag,
            );
        }
        let root = self.sink.root_node();
        let handle =
            self.sink
                .create_element(tag.tag_name().clone(), Namespace::Html, tag.attributes())?;
        self.sink.append_child(root, handle)?;
        self.html_handle = Some(handle);
        self.open_elements.push(OpenElement::new(
            tag.tag_name().clone(),
            Namespace::Html,
            handle,
        ));
        Ok(TokenSinkResult::Continue)
    }

    fn process_head_start_tag(&mut self, tag: &TagToken) -> Result<TokenSinkResult, HtmlError> {
        self.ensure_html_element()?;
        // Once the body has started, a late `<head>` would hide what follows it.
        if self.head_handle.is_some() || self.body_handle.is_some() {
            self.report(ParseErrorCode::UnexpectedHeadStartTag, tag.location());
            return Ok(TokenSinkResult::Continue);
        }
        let parent = self.current_parent();
        let handle =
            self.sink
                .create_element(tag.tag_name().clone(), Namespace::Html, tag.attributes())?;
        self.sink.append_child(parent, handle)?;
        self.head_handle = Some(handle);
        self.in_head = true;
        self.open_elements.push(OpenElement::new(
            tag.tag_name().clone(),
            Namespace::Html,
            handle,
        ));
        Ok(TokenSinkResult::Continue)
    }

    fn process_body_start_tag(&mut self, tag: &TagToken) -> Result<TokenSinkResult, HtmlError> {
        self.ensure_html_element()?;
        // Inside a head `<template>` a `<body>` tag is ignored (WHATWG "in body").
        if self.in_head && !self.head_can_end() {
            self.report(ParseErrorCode::UnexpectedBodyStartTag, tag.location());
            return Ok(TokenSinkResult::Continue);
        }
        if self.in_head {
            self.pop_head();
        }
        if let Some(existing) = self.body_handle {
            return self.merge_repeated_start_tag(
                existing,
                ParseErrorCode::UnexpectedBodyStartTag,
                tag,
            );
        }
        let parent = self.html_handle.unwrap_or_else(|| self.sink.root_node());
        let handle =
            self.sink
                .create_element(tag.tag_name().clone(), Namespace::Html, tag.attributes())?;
        self.sink.append_child(parent, handle)?;
        self.body_handle = Some(handle);
        self.open_elements.push(OpenElement::new(
            tag.tag_name().clone(),
            Namespace::Html,
            handle,
        ));
        Ok(TokenSinkResult::Continue)
    }

    /// A repeated `<html>`/`<body>`: reported, and its attributes are merged onto the existing
    /// element (WHATWG §13.2.6.4.7) instead of being dropped.
    fn merge_repeated_start_tag(
        &mut self,
        existing: NodeHandle,
        code: ParseErrorCode,
        tag: &TagToken,
    ) -> Result<TokenSinkResult, HtmlError> {
        self.report(code, tag.location());
        if !tag.attributes().is_empty() {
            self.sink
                .add_attributes_if_missing(existing, tag.attributes())?;
        }
        Ok(TokenSinkResult::Continue)
    }

    fn apply_omission_rules(&mut self, tag_name: &TagName, location: SourceLocation) {
        if tag_name.closes_paragraph() {
            self.close_paragraph(location);
        }
        if tag_name.closes_list_item() {
            self.close_list_item(location);
        }
        if tag_name.closes_definition_item() {
            self.close_definition_item(location);
        }
    }

    fn find_scoped_omission_target(&self, is_target: impl Fn(&TagName) -> bool) -> Option<usize> {
        for (index, element) in self.open_elements.iter().enumerate().rev() {
            if is_target(&element.tag) {
                return Some(index);
            }
            if element.tag.is_list_item_scope_boundary() {
                return None;
            }
        }
        None
    }

    fn close_list_item(&mut self, location: SourceLocation) {
        let target = self.find_scoped_omission_target(|tag| *tag == TagName::Li);
        if let Some(position) = target {
            self.close_through(position, ParseErrorCode::ElementClosedImplicitly, location);
        }
    }

    fn close_definition_item(&mut self, location: SourceLocation) {
        let target = self.find_scoped_omission_target(TagName::closes_definition_item);
        if let Some(position) = target {
            self.close_through(position, ParseErrorCode::ElementClosedImplicitly, location);
        }
    }

    /// Closes the `<select>` in element scope, if any, and says whether it did.
    fn close_open_select(&mut self, location: SourceLocation) -> bool {
        let Some(position) = self.select_in_scope() else {
            return false;
        };
        self.report(ParseErrorCode::ElementClosedImplicitly, location);
        self.open_elements.truncate(position);
        true
    }

    /// The position of the nearest open HTML `<select>` with no element scope
    /// boundary above it.
    fn select_in_scope(&self) -> Option<usize> {
        for (position, open) in self.open_elements.iter().enumerate().rev() {
            if open.tag == TagName::Select && !open.namespace.is_foreign() {
                return Some(position);
            }
            if open.tag.is_element_scope_boundary(open.namespace) {
                return None;
            }
        }
        None
    }

    /// WHATWG §13.2.4.2 "has a `p` element in button scope": the position of
    /// the nearest open `<p>` with no scope boundary above it.
    fn paragraph_in_button_scope(&self) -> Option<usize> {
        self.open_elements
            .iter()
            .enumerate()
            .rev()
            .take_while(|(_, open)| !open.tag.is_button_scope_boundary(open.namespace))
            .find(|(_, open)| open.tag == TagName::P)
            .map(|(position, _)| position)
    }

    fn close_paragraph(&mut self, location: SourceLocation) {
        if let Some(position) = self.paragraph_in_button_scope() {
            self.close_through(position, ParseErrorCode::ElementClosedImplicitly, location);
        }
    }

    /// `</p>` (§13.2.6.4.7). With no `<p>` in button scope, body content gets
    /// an empty paragraph; before the body, and directly in a `<template>` not
    /// yet in body mode, the tag is only reported.
    fn handle_paragraph_end_tag(&mut self, location: SourceLocation) -> Result<(), HtmlError> {
        if let Some(position) = self.paragraph_in_button_scope() {
            let code = ParseErrorCode::EndTagDoesNotMatchCurrentNode;
            self.close_through(position, code, location);
            return Ok(());
        }
        self.report(ParseErrorCode::StrayEndTag, location);
        let in_head_template = self.in_head && !self.head_can_end();
        let before_body = self.body_handle.is_none() && !in_head_template;
        if before_body || self.is_in_undecided_template() {
            return Ok(());
        }
        let parent = self.current_parent();
        let attributes = AttributeList::new();
        let handle = self
            .sink
            .create_element(TagName::P, Namespace::Html, &attributes)?;
        self.sink.append_child(parent, handle)
    }

    /// Closes the element at `position` and everything above it. Anything above it that the spec
    /// does not let an end tag imply-close is reported once (WHATWG "generate implied end tags").
    fn close_through(&mut self, position: usize, code: ParseErrorCode, location: SourceLocation) {
        let closes_non_implied = self
            .open_elements
            .iter()
            .skip(position.saturating_add(1))
            .any(|open| !open.tag.is_implied_end_tag());
        if closes_non_implied {
            self.report(code, location);
        }
        self.open_elements.truncate(position);
    }

    fn handle_end_tag(&mut self, tag: &TagToken) -> Result<(), HtmlError> {
        if *tag.tag_name() == TagName::P {
            return self.handle_paragraph_end_tag(tag.location());
        }
        let name = tag.name();
        let location = tag.location();
        if *tag.tag_name() == TagName::Head && self.in_head {
            self.close_head(location);
            return Ok(());
        }

        let matched = self.open_elements.iter().rposition(|e| e.tag == name);
        let Some(position) = matched else {
            self.report(ParseErrorCode::StrayEndTag, location);
            return Ok(());
        };
        self.close_through(
            position,
            ParseErrorCode::EndTagDoesNotMatchCurrentNode,
            location,
        );
        // An end tag such as `</html>` can close `<head>` with the rest of the
        // stack; the head is then over, as `pop_head` would have recorded.
        if !self
            .open_elements
            .iter()
            .any(|open| open.tag == TagName::Head)
        {
            self.in_head = false;
        }
        Ok(())
    }

    /// `</head>`: ends the head, except inside a head `<template>`, where it
    /// is a stray end tag (WHATWG "in template" → "in head").
    fn close_head(&mut self, location: SourceLocation) {
        if self.head_can_end() {
            self.pop_head();
            return;
        }
        self.report(ParseErrorCode::StrayEndTag, location);
    }

    /// The doctype is consumed by design: the DOM has no `DocumentType` node and no quirks mode
    /// (issue #36 non-goal). A quirks-forcing doctype is still made visible.
    fn handle_doctype(&mut self, doctype: &DoctypeToken) {
        if doctype.force_quirks() {
            self.report(ParseErrorCode::QuirksModeDoctype, doctype.location());
        }
    }

    /// Character data. In `<head>` or before `<body>`, leading HTML whitespace
    /// stays outside the body and anything else starts it (§13.2.6.4.3–.6).
    fn handle_character(&mut self, text: &Text) -> Result<(), HtmlError> {
        let head_level = self.is_at_head_level();
        // Text of `<title>`, `<style>`, `<script>` or `<template>` stays in it.
        if !head_level && (self.in_head || self.body_handle.is_some()) {
            return self.insert_text(text);
        }

        let (whitespace, rest) = text.split_leading_whitespace();
        if head_level {
            self.insert_text(&whitespace)?;
        }
        if rest.is_empty() {
            return Ok(());
        }
        self.ensure_body_element()?;
        self.insert_text(&rest)
    }

    /// Whether the current node is `<head>` itself or a `<noscript>` in it.
    fn is_at_head_level(&self) -> bool {
        let current = self.open_elements.last();
        self.head_can_end()
            && current.is_some_and(|open| matches!(open.tag, TagName::Head | TagName::Noscript))
    }

    fn insert_text(&mut self, text: &Text) -> Result<(), HtmlError> {
        if text.is_empty() {
            return Ok(());
        }
        let parent = self.current_parent();
        let handle = self.sink.create_text(text)?;
        self.sink.append_child(parent, handle)
    }

    fn handle_comment(&mut self, text: &Text) -> Result<(), HtmlError> {
        let parent = self.current_parent();
        let handle = self.sink.create_comment(text)?;
        self.sink.append_child(parent, handle)?;
        Ok(())
    }
}

impl<S: TreeSink + ?Sized> TokenSink for TreeBuilder<'_, S> {
    fn process_token(&mut self, token: Token) -> Result<TokenSinkResult, HtmlError> {
        match token {
            Token::StartTag(ref tag) => self.handle_start_tag(tag),
            Token::EndTag(ref tag) => {
                self.handle_end_tag(tag)?;
                Ok(TokenSinkResult::Continue)
            }
            Token::ParseError(diagnostic) => {
                self.sink.parse_error(diagnostic);
                Ok(TokenSinkResult::Continue)
            }
            Token::Doctype(ref doctype) => {
                self.handle_doctype(doctype);
                Ok(TokenSinkResult::Continue)
            }
            Token::Character(ref text) => {
                self.handle_character(text)?;
                Ok(TokenSinkResult::Continue)
            }
            Token::Comment(ref text) => {
                self.handle_comment(text)?;
                Ok(TokenSinkResult::Continue)
            }
            Token::EndOfFile => Ok(TokenSinkResult::Continue),
        }
    }

    fn finish(&mut self) -> Result<(), HtmlError> {
        self.open_elements.clear();
        Ok(())
    }
}

fn namespace_for_tag(name: &str) -> Namespace {
    match name {
        "svg" => Namespace::Svg,
        "math" => Namespace::MathMl,
        _ => Namespace::Html,
    }
}
