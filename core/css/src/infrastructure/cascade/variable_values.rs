//! CSS Custom Properties and `var()` cascade resolution (`PRD-007`).
//!
//! Implements custom property parsing (`--*`), `var()` substitution with cycle detection,
//! fallback resolution, memoization and an expansion cap, inheritance, and
//! [`cascade_custom_properties`] — the per-element step the cascade
//! (`author_rules.rs`) runs before any ordinary declaration is applied.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::rc::Rc;

use crate::domain::computed::variables::{
    CustomPropertiesMap, VariableError, VariableName, VariableValue,
};
use crate::domain::declaration::{Declaration, DeclarationBlock, DeclarationValue};
use crate::infrastructure::cascade::variable_substitution::{Substitution, SubstitutionBudget};

/// The most text one `var()` substitution may produce: 64 KiB.
///
/// Far beyond any real stylesheet value, yet small enough that a hostile chain of doubling
/// references (`--a: var(--b) var(--b)`, thirty deep) fails in microseconds
/// instead of allocating `2^30` copies. CSS Variables L1 §3 lets a user agent
/// treat such a value as invalid at computed-value time.
pub const MAX_SUBSTITUTED_BYTES: usize = 65_536;

/// The most substituted custom-property text one element may keep: 4 MiB.
///
/// [`MAX_SUBSTITUTED_BYTES`] bounds each value, not their number: a hundred
/// thousand properties aliasing one large value would still hold gigabytes.
/// Literal and inherited values are not counted, as they copy no expansion.
const MAX_ELEMENT_SUBSTITUTED_BYTES: usize = 4 * 1024 * 1024;

/// The text that opens a `var()` reference in a declaration value, rebuilt
/// from its tokens (`Token::Function("var")` prints as `var(`).
const VAR_FUNCTION_OPENING: &str = "var(";

/// Parses a single custom property name and value pair.
///
/// # Errors
///
/// Returns [`VariableError::InvalidName`] if `property_name` is not a valid custom property name.
pub fn parse_custom_property(
    property_name: &str,
    raw_value: &str,
) -> Result<(VariableName, VariableValue), VariableError> {
    let variable_name = VariableName::parse(property_name)?;
    let variable_value = VariableValue::new(raw_value);
    Ok((variable_name, variable_value))
}

/// Parses a CSS declaration block string into a [`CustomPropertiesMap`].
///
/// Only declarations whose property names start with `--` are parsed into the map;
/// standard CSS properties are skipped.
///
/// # Errors
///
/// Returns [`VariableError::InvalidName`] if a custom property name fails validation.
pub fn parse_custom_properties_block(
    css_declarations: &str,
) -> Result<CustomPropertiesMap, VariableError> {
    let mut map = CustomPropertiesMap::new();
    let mut scanner = DeclarationScanner::new(css_declarations);
    while let Some(declaration_text) = scanner.next_declaration() {
        parse_single_declaration_entry(declaration_text, &mut map)?;
    }
    Ok(map)
}

fn parse_single_declaration_entry(
    declaration_text: &str,
    map: &mut CustomPropertiesMap,
) -> Result<(), VariableError> {
    let trimmed = declaration_text.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let Some(colon_position) = trimmed.find(':') else {
        return Ok(());
    };
    let name_part = trimmed.get(..colon_position).map_or("", str::trim);
    let value_part = trimmed
        .get(colon_position.saturating_add(1)..)
        .map_or("", str::trim);
    if !name_part.starts_with("--") {
        return Ok(());
    }
    let (name, value) = parse_custom_property(name_part, value_part)?;
    map.set(name, value);
    Ok(())
}

/// Extracts all custom properties from an existing [`DeclarationBlock`].
#[must_use]
pub fn extract_custom_properties(block: &DeclarationBlock) -> CustomPropertiesMap {
    let mut map = CustomPropertiesMap::new();
    for declaration in block.iter() {
        process_block_declaration(declaration, &mut map);
    }
    map
}

fn process_block_declaration(declaration: &Declaration, map: &mut CustomPropertiesMap) {
    let property_name = declaration.property().as_str();
    let Ok(variable_name) = VariableName::parse(property_name) else {
        return;
    };
    let value = VariableValue::new(declaration.value().as_str());
    map.set(variable_name, value);
}

/// Inherits custom properties from parent to child, returning a merged map.
#[must_use]
pub fn inherit_custom_properties(
    parent: &CustomPropertiesMap,
    child: &CustomPropertiesMap,
) -> CustomPropertiesMap {
    CustomPropertiesMap::inherited(parent, child)
}

/// Resolves a single variable name in a [`CustomPropertiesMap`], detecting reference cycles.
///
/// # Errors
///
/// Returns [`VariableError::UndefinedVariable`] if `name` is not defined,
/// [`VariableError::CycleDetected`] if resolving `name` enters a reference cycle, or
/// [`VariableError::ExpansionLimit`] if the substituted text outgrows
/// [`MAX_SUBSTITUTED_BYTES`].
pub fn resolve_variable(
    name: &VariableName,
    map: &CustomPropertiesMap,
) -> Result<String, VariableError> {
    let mut substitution = Substitution::new(map, [name]);
    substitution.settle(name)?;
    substitution
        .lookup(name)
        .map(Cow::into_owned)
        .map_err(|failure| substitution.error(failure))
}

/// Checks whether a variable participates in a reference cycle.
#[must_use]
pub fn detect_cycle(name: &VariableName, map: &CustomPropertiesMap) -> Option<Vec<String>> {
    match resolve_variable(name, map) {
        Err(VariableError::CycleDetected(cycle)) => Some(cycle),
        _ => None,
    }
}

/// Substitutes all `var(...)` occurrences in `declaration_value` using `map`.
///
/// # Errors
///
/// Returns [`VariableError::UndefinedVariable`] if an unresolvable variable has no fallback,
/// [`VariableError::CycleDetected`] if a cyclic reference is unhandled,
/// [`VariableError::MalformedVarFunction`] if a `var()` function call has invalid syntax, or
/// [`VariableError::ExpansionLimit`] if the result outgrows [`MAX_SUBSTITUTED_BYTES`].
pub fn substitute_variables(
    declaration_value: &str,
    map: &CustomPropertiesMap,
) -> Result<String, VariableError> {
    let roots: Vec<VariableName> = referenced_variables(declaration_value).collect();
    let mut substitution = Substitution::new(map, &roots);
    for root in &roots {
        substitution.settle(root)?;
    }
    substitution
        .expand(declaration_value)
        .map(Cow::into_owned)
        .map_err(|failure| substitution.error(failure))
}

/// Substitutes `var(...)` references in a [`DeclarationValue`].
///
/// # Errors
///
/// Returns a [`VariableError`] if variable substitution fails.
pub fn resolve_declaration_value(
    value: &DeclarationValue,
    map: &CustomPropertiesMap,
) -> Result<DeclarationValue, VariableError> {
    let substituted = substitute_variables(value.as_str(), map)?;
    Ok(DeclarationValue::new(&substituted))
}

/// Whether `value` carries a `var()` reference and so can only be read once
/// the element's custom properties are known (CSS Variables L1 §3).
#[must_use]
pub(crate) fn references_variables(value: &DeclarationValue) -> bool {
    value.as_str().contains(VAR_FUNCTION_OPENING)
}

/// A CSS-wide keyword as a custom property's whole value (CSS Cascade L4
/// §7.3). A custom property inherits, so `unset` reads exactly as `inherit`.
#[derive(Clone, Copy)]
enum CustomPropertyKeyword {
    /// The guaranteed-invalid value (CSS Variables L1 §2.2): the property is
    /// treated as never declared on this element.
    Initial,
    /// The parent's computed value, or the guaranteed-invalid value when the
    /// parent has none.
    Inherit,
}

impl CustomPropertyKeyword {
    fn of(value: &DeclarationValue) -> Option<Self> {
        match value.as_str().trim().to_ascii_lowercase().as_str() {
            "initial" => Some(Self::Initial),
            "inherit" | "unset" => Some(Self::Inherit),
            _ => None,
        }
    }
}

/// The computed custom properties of one element (CSS Variables L1 §2):
/// `parent`'s map — custom properties always inherit — overlaid with every
/// `--*` declaration of `declarations` in cascade order, then each locally
/// declared value with its own `var()` references substituted, so a child
/// inherits the substituted text rather than re-resolving it against its own
/// variables.
///
/// A locally declared value whose substitution fails (undefined without a
/// fallback, a cycle, the expansion cap) is invalid at computed-value time and
/// computes to the guaranteed-invalid value — it is removed from the map
/// (CSS Variables L1 §2.3, §3). When the element's substituted values together
/// outgrow [`MAX_ELEMENT_SUBSTITUTED_BYTES`], every `var()`-bearing one it
/// declares is invalid, so which survive never depends on how the names sort. An element that declares no custom property
/// shares its parent's map rather than copying it; one that does copies only
/// the map's entries, whose names and values are shared, never their text.
#[must_use]
pub(crate) fn cascade_custom_properties(
    parent: &Rc<CustomPropertiesMap>,
    declarations: &[&Declaration],
) -> Rc<CustomPropertiesMap> {
    let declared: Vec<(VariableName, &DeclarationValue)> = declarations
        .iter()
        .filter_map(|declaration| custom_property_of(declaration))
        .collect();
    if declared.is_empty() {
        return Rc::clone(parent);
    }
    let mut specified = CustomPropertiesMap::clone(parent);
    let mut local_names = BTreeSet::new();
    for (name, value) in declared {
        specify_custom_property(&mut specified, parent, &name, value);
        local_names.insert(name);
    }
    Rc::new(computed_custom_properties(specified, &local_names))
}

fn custom_property_of(declaration: &Declaration) -> Option<(VariableName, &DeclarationValue)> {
    let name = VariableName::new(declaration.property().as_str())?;
    Some((name, declaration.value()))
}

/// Folds one `--*` declaration into the element's specified map.
fn specify_custom_property(
    specified: &mut CustomPropertiesMap,
    parent: &CustomPropertiesMap,
    name: &VariableName,
    value: &DeclarationValue,
) {
    match CustomPropertyKeyword::of(value) {
        Some(CustomPropertyKeyword::Initial) => {
            specified.remove(name);
        }
        Some(CustomPropertyKeyword::Inherit) => inherit_custom_property(specified, parent, name),
        None => specified.set(name.clone(), VariableValue::new(value.as_str())),
    }
}

fn inherit_custom_property(
    specified: &mut CustomPropertiesMap,
    parent: &CustomPropertiesMap,
    name: &VariableName,
) {
    let Some(inherited) = parent.get(name) else {
        specified.remove(name);
        return;
    };
    specified.set(name.clone(), inherited.clone());
}

/// `specified` with every locally declared `var()`-bearing value replaced by
/// its substitution, or removed when that substitution fails.
fn computed_custom_properties(
    mut specified: CustomPropertiesMap,
    local_names: &BTreeSet<VariableName>,
) -> CustomPropertiesMap {
    let referencing: Vec<VariableName> = local_names
        .iter()
        .filter(|name| specified.get(name).is_some_and(VariableValue::contains_var))
        .cloned()
        .collect();
    let computed = substituted_values(&specified, &referencing);
    for name in &referencing {
        specified.remove(name);
    }
    for (name, value) in computed {
        specified.set(name, value);
    }
    specified
}

/// The substituted value of each of `names` that has one — none at all when
/// together they outgrow the element's budget.
fn substituted_values(
    specified: &CustomPropertiesMap,
    names: &[VariableName],
) -> Vec<(VariableName, VariableValue)> {
    let budget = SubstitutionBudget::of(MAX_ELEMENT_SUBSTITUTED_BYTES);
    let mut substitution = Substitution::new(specified, names).within(budget);
    if let Err(error) = names.iter().try_for_each(|name| substitution.settle(name)) {
        tracing::debug!(%error, "the element's custom properties are invalid at computed-value time");
        return Vec::new();
    }
    names
        .iter()
        .filter_map(|name| substituted_value(&substitution, name))
        .collect()
}

fn substituted_value(
    substitution: &Substitution<'_>,
    name: &VariableName,
) -> Option<(VariableName, VariableValue)> {
    match substitution.lookup(name) {
        Ok(text) => Some((name.clone(), VariableValue::new(&text))),
        Err(failure) => {
            tracing::debug!(variable = %name, ?failure, "custom property is invalid at computed-value time");
            None
        }
    }
}

/// Every variable `value` names in a `var()`, fallbacks included and in
/// order — the edges of the reference graph (CSS Variables L1 §2.3). A
/// malformed call contributes nothing; substitution reports it.
pub(super) fn referenced_variables(value: &str) -> impl Iterator<Item = VariableName> + '_ {
    let mut scanner = VarCallScanner::new(value);
    let mut cursor = 0;
    core::iter::from_fn(move || {
        let var_start = scanner.find_next_from(cursor)?;
        let arguments_start = var_start.saturating_add(VAR_FUNCTION_OPENING.len());
        cursor = arguments_start;
        Some(variable_named_at(value, arguments_start))
    })
    .flatten()
}

/// The variable a `var(` call whose arguments start at `arguments_start`
/// names, if the call is well formed.
fn variable_named_at(value: &str, arguments_start: usize) -> Option<VariableName> {
    let after_var = value.get(arguments_start..)?;
    let arguments = after_var.get(..find_matching_close_paren(after_var)?)?;
    let (name_part, _) = split_var_arguments(arguments);
    VariableName::new(name_part)
}

fn split_var_arguments(arguments_text: &str) -> (&str, Option<&str>) {
    let Some(split_index) = find_argument_split(arguments_text) else {
        return (arguments_text.trim(), None);
    };
    let name_part = arguments_text.get(..split_index).map_or("", str::trim);
    let fallback_part = arguments_text
        .get(split_index.saturating_add(1)..)
        .map_or("", str::trim);
    (name_part, Some(fallback_part))
}

/// One `var()` call, and the text before it since the previous one.
pub(super) struct VarCall<'a> {
    pub(super) preceding: &'a str,
    pub(super) name: &'a str,
    pub(super) fallback: Option<&'a str>,
}

/// The `var()` calls of one value or fallback, outside its strings.
pub(super) struct VarCallScanner<'a> {
    slice: &'a str,
    /// Where the text not yet handed out starts.
    cursor: usize,
    in_single_quote: bool,
    in_double_quote: bool,
}

impl<'a> VarCallScanner<'a> {
    pub(super) const fn new(slice: &'a str) -> Self {
        Self {
            slice,
            cursor: 0,
            in_single_quote: false,
            in_double_quote: false,
        }
    }

    /// The next call, or `None` when only [`rest`](Self::rest) is left.
    pub(super) fn next_call(&mut self) -> Result<Option<VarCall<'a>>, VariableError> {
        let Some(var_start) = self.find_next_from(self.cursor) else {
            return Ok(None);
        };
        let arguments_start = var_start.saturating_add(VAR_FUNCTION_OPENING.len());
        let after_var = self
            .slice
            .get(arguments_start..)
            .ok_or_else(|| VariableError::MalformedVarFunction("truncated `var(`".to_owned()))?;
        let close = find_matching_close_paren(after_var)
            .ok_or_else(|| VariableError::MalformedVarFunction("unclosed `var()`".to_owned()))?;
        let (name, fallback) = split_var_arguments(after_var.get(..close).unwrap_or_default());
        let preceding = self.slice.get(self.cursor..var_start).unwrap_or_default();
        self.cursor = arguments_start.saturating_add(close).saturating_add(1);
        Ok(Some(VarCall {
            preceding,
            name,
            fallback,
        }))
    }

    /// The text after the last call handed out.
    pub(super) fn rest(&self) -> &'a str {
        self.slice.get(self.cursor..).unwrap_or_default()
    }

    fn find_next_from(&mut self, start_from: usize) -> Option<usize> {
        let mut cursor = start_from;
        while cursor < self.slice.len() {
            let remaining = self.slice.get(cursor..)?;
            let character = remaining.chars().next()?;
            if self.check_match(remaining) {
                return Some(cursor);
            }
            self.advance_cursor(&mut cursor, character);
        }
        None
    }

    fn check_match(&self, remaining: &str) -> bool {
        self.outside_quotes() && remaining.starts_with("var(")
    }

    const fn advance_cursor(&mut self, cursor: &mut usize, character: char) {
        match character {
            '\'' if !self.in_double_quote => self.in_single_quote = !self.in_single_quote,
            '"' if !self.in_single_quote => self.in_double_quote = !self.in_double_quote,
            _ => {}
        }
        *cursor = cursor.saturating_add(character.len_utf8());
    }

    const fn outside_quotes(&self) -> bool {
        !self.in_single_quote && !self.in_double_quote
    }
}

struct ParenScanner<'a> {
    chars: std::str::CharIndices<'a>,
    depth: usize,
    in_single_quote: bool,
    in_double_quote: bool,
}

impl<'a> ParenScanner<'a> {
    fn new(slice: &'a str) -> Self {
        Self {
            chars: slice.char_indices(),
            depth: 1,
            in_single_quote: false,
            in_double_quote: false,
        }
    }

    const fn step(&mut self, (index, character): (usize, char)) -> Option<usize> {
        let is_closing = self.process_char(character);
        if is_closing {
            return Some(index);
        }
        None
    }

    const fn process_char(&mut self, character: char) -> bool {
        match character {
            '\'' if !self.in_double_quote => self.toggle_single_quote(),
            '"' if !self.in_single_quote => self.toggle_double_quote(),
            '(' if self.outside_quotes() => self.depth = self.depth.saturating_add(1),
            ')' if self.outside_quotes() => {
                self.depth = self.depth.saturating_sub(1);
                return self.depth == 0;
            }
            _ => {}
        }
        false
    }

    const fn outside_quotes(&self) -> bool {
        !self.in_single_quote && !self.in_double_quote
    }

    const fn toggle_single_quote(&mut self) {
        self.in_single_quote = !self.in_single_quote;
    }

    const fn toggle_double_quote(&mut self) {
        self.in_double_quote = !self.in_double_quote;
    }
}

fn find_matching_close_paren(slice: &str) -> Option<usize> {
    let mut scanner = ParenScanner::new(slice);
    while let Some(item) = scanner.chars.next() {
        if let Some(index) = scanner.step(item) {
            return Some(index);
        }
    }
    None
}

struct ArgumentScanner<'a> {
    chars: std::str::CharIndices<'a>,
    depth: usize,
    in_single_quote: bool,
    in_double_quote: bool,
}

impl<'a> ArgumentScanner<'a> {
    fn new(slice: &'a str) -> Self {
        Self {
            chars: slice.char_indices(),
            depth: 0,
            in_single_quote: false,
            in_double_quote: false,
        }
    }

    const fn step(&mut self, (index, character): (usize, char)) -> Option<usize> {
        match character {
            '\'' if !self.in_double_quote => self.in_single_quote = !self.in_single_quote,
            '"' if !self.in_single_quote => self.in_double_quote = !self.in_double_quote,
            '(' if self.outside_quotes() => self.depth = self.depth.saturating_add(1),
            ')' if self.outside_quotes() => self.depth = self.depth.saturating_sub(1),
            ',' if self.depth == 0 && self.outside_quotes() => return Some(index),
            _ => {}
        }
        None
    }

    const fn outside_quotes(&self) -> bool {
        !self.in_single_quote && !self.in_double_quote
    }
}

fn find_argument_split(slice: &str) -> Option<usize> {
    let mut scanner = ArgumentScanner::new(slice);
    while let Some(item) = scanner.chars.next() {
        if let Some(index) = scanner.step(item) {
            return Some(index);
        }
    }
    None
}

struct DeclarationScanner<'a> {
    slice: &'a str,
    cursor: usize,
    start: usize,
    depth: usize,
    in_single_quote: bool,
    in_double_quote: bool,
}

impl<'a> DeclarationScanner<'a> {
    const fn new(slice: &'a str) -> Self {
        Self {
            slice,
            cursor: 0,
            start: 0,
            depth: 0,
            in_single_quote: false,
            in_double_quote: false,
        }
    }

    fn next_declaration(&mut self) -> Option<&'a str> {
        while self.cursor < self.slice.len() {
            let remaining = self.slice.get(self.cursor..)?;
            let character = remaining.chars().next()?;
            let character_length = character.len_utf8();
            if self.is_delimiter(character) {
                let declaration = self.slice.get(self.start..self.cursor);
                self.cursor = self.cursor.saturating_add(character_length);
                self.start = self.cursor;
                return declaration;
            }
            self.advance_state(character, character_length);
        }
        self.finish_remaining()
    }

    const fn is_delimiter(&self, character: char) -> bool {
        character == ';' && self.depth == 0 && self.outside_quotes()
    }

    const fn advance_state(&mut self, character: char, character_length: usize) {
        match character {
            '\'' if !self.in_double_quote => self.in_single_quote = !self.in_single_quote,
            '"' if !self.in_single_quote => self.in_double_quote = !self.in_double_quote,
            '(' if self.outside_quotes() => self.depth = self.depth.saturating_add(1),
            ')' if self.outside_quotes() => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
        self.cursor = self.cursor.saturating_add(character_length);
    }

    fn finish_remaining(&mut self) -> Option<&'a str> {
        if self.start < self.slice.len() {
            let remaining = self.slice.get(self.start..);
            self.start = self.slice.len();
            return remaining;
        }
        None
    }

    const fn outside_quotes(&self) -> bool {
        !self.in_single_quote && !self.in_double_quote
    }
}
