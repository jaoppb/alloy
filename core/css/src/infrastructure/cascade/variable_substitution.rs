//! The `var()` substitution walk (CSS Variables L1 §3).
//!
//! Nothing here recurses: a page can chain as many custom properties, or nest
//! as many fallbacks, as it likes, and a native stack overflow would abort the
//! whole process. Referenced variables are resolved in dependency order from
//! an explicit stack, so that by the time a value is expanded everything it
//! names is already known, and the expansion keeps its own stack of fallbacks.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::domain::computed::token_boundary::separator_between;
use crate::domain::computed::var_template::{Segment, UnclosedCall, VarCall};
use crate::domain::computed::variables::{CustomPropertiesMap, VariableError, VariableName};
use crate::infrastructure::cascade::variable_cycles::CyclicVariables;
use crate::infrastructure::cascade::variable_values::{
    MAX_SUBSTITUTED_BYTES, referenced_variables, template_of,
};

/// Why a variable or a value has no substituted text.
#[derive(Clone, Debug)]
pub(super) enum SubstitutionFailure {
    /// A member of a reference cycle. Only the name is kept: spelling out the
    /// cycle for every member would be quadratic in its length.
    Cyclic(VariableName),
    /// Any other error, shared: every property that refers to a failed one
    /// keeps it, and it can carry a name as long as the page.
    Invalid(Rc<VariableError>),
}

impl From<UnclosedCall> for SubstitutionFailure {
    fn from(_: UnclosedCall) -> Self {
        VariableError::MalformedVarFunction("unclosed `var()`".to_owned()).into()
    }
}

impl From<VariableError> for SubstitutionFailure {
    fn from(error: VariableError) -> Self {
        Self::Invalid(Rc::new(error))
    }
}

/// The bytes of substituted text a run may still keep.
#[derive(Clone, Copy)]
pub(super) struct SubstitutionBudget {
    limit_bytes: usize,
    spent_bytes: usize,
}

impl SubstitutionBudget {
    pub(super) const fn of(limit_bytes: usize) -> Self {
        Self {
            limit_bytes,
            spent_bytes: 0,
        }
    }

    const fn unlimited() -> Self {
        Self::of(usize::MAX)
    }

    const fn charge(&mut self, bytes: usize) -> Result<(), VariableError> {
        self.spent_bytes = self.spent_bytes.saturating_add(bytes);
        if self.spent_bytes > self.limit_bytes {
            return Err(VariableError::ExpansionLimit {
                limit_bytes: self.limit_bytes,
            });
        }
        Ok(())
    }
}

type Resolution<'text> = Result<Cow<'text, str>, SubstitutionFailure>;

/// One variable waiting for the variables it names to be resolved.
struct Pending<'text> {
    name: VariableName,
    value: &'text str,
    dependencies: Vec<VariableName>,
}

/// One substitution run over one [`CustomPropertiesMap`].
///
/// `resolved` memoizes every variable this run has resolved, so a variable
/// referenced many times is expanded once; `cyclic` names every variable on a
/// cycle up front, so those are invalid without being expanded and the
/// remaining references cannot loop. Every append is checked against
/// [`MAX_SUBSTITUTED_BYTES`], so even a chain whose every link doubles its
/// predecessor fails after a bounded amount of work, and the text the run
/// keeps is bounded by its [`SubstitutionBudget`]. A failure is kept once
/// and shared, so it costs no more for being referred to often.
pub(super) struct Substitution<'map> {
    map: &'map CustomPropertiesMap,
    resolved: BTreeMap<VariableName, Resolution<'map>>,
    cyclic: CyclicVariables,
    budget: SubstitutionBudget,
}

impl<'map> Substitution<'map> {
    /// A run over `map` that will start from `roots` — the variables whose
    /// cycles it needs to know about.
    pub(super) fn new<'roots>(
        map: &'map CustomPropertiesMap,
        roots: impl IntoIterator<Item = &'roots VariableName>,
    ) -> Self {
        Self {
            map,
            resolved: BTreeMap::new(),
            cyclic: CyclicVariables::reachable_from(map, roots),
            budget: SubstitutionBudget::unlimited(),
        }
    }

    /// The same run, keeping no more substituted text than `budget` allows.
    pub(super) const fn within(mut self, budget: SubstitutionBudget) -> Self {
        self.budget = budget;
        self
    }

    /// Resolves `root` and every variable it depends on.
    ///
    /// # Errors
    ///
    /// Only the run's budget running out, which spoils the whole run; a
    /// variable that cannot be resolved is memoized as such.
    pub(super) fn settle(&mut self, root: &VariableName) -> Result<(), VariableError> {
        let mut pending: Vec<Pending<'map>> = self.open(root).into_iter().collect();
        while let Some(top) = pending.last_mut() {
            let Some(dependency) = top.dependencies.pop() else {
                self.finish(&mut pending)?;
                continue;
            };
            pending.extend(self.open(&dependency));
        }
        Ok(())
    }

    /// `name`'s resolution, once [`settle`](Self::settle) has run for it.
    pub(super) fn lookup(&self, name: &VariableName) -> Resolution<'map> {
        if self.cyclic.contains(name) {
            return Err(SubstitutionFailure::Cyclic(name.clone()));
        }
        self.resolved.get(name).cloned().unwrap_or_else(|| {
            Err(VariableError::UndefinedVariable(name.as_str().to_owned()).into())
        })
    }

    /// `input` with every `var()` replaced, each by its variable's value, else
    /// by its fallback expanded in turn. Borrows `input` when it has no call.
    ///
    /// The variables `input` names must be settled.
    pub(super) fn expand<'text>(&self, input: &'text str) -> Resolution<'text> {
        let template = template_of(input)?;
        let mut output = String::new();
        let mut segments = vec![template.whole()];
        let mut has_call = false;
        while let Some(mut segment) = segments.pop() {
            let Some(call) = template.next_call(&mut segment)? else {
                append_bounded(&mut output, template.rest(&segment))?;
                continue;
            };
            has_call = true;
            append_bounded(&mut output, call.preceding)?;
            segments.push(segment);
            segments.extend(self.expand_call(call, &mut output)?);
        }
        if !has_call {
            return Ok(Cow::Borrowed(input));
        }
        Ok(Cow::Owned(output))
    }

    /// Appends the variable `call` names to `output`, or answers the fallback
    /// still to be expanded in its place.
    fn expand_call(
        &self,
        call: VarCall<'_>,
        output: &mut String,
    ) -> Result<Option<Segment>, SubstitutionFailure> {
        let name = VariableName::parse(call.name)?;
        match (self.lookup(&name), call.fallback) {
            (Ok(value), _) => {
                append_bounded(output, &value)?;
                Ok(None)
            }
            (Err(_), Some(fallback)) => Ok(Some(fallback)),
            (Err(failure), None) => Err(failure),
        }
    }

    /// `failure` as the error callers see, the cycle spelled out.
    pub(super) fn error(&self, failure: SubstitutionFailure) -> VariableError {
        match failure {
            SubstitutionFailure::Invalid(error) => Rc::unwrap_or_clone(error),
            SubstitutionFailure::Cyclic(name) => {
                VariableError::CycleDetected(self.cyclic.cycle_through(self.map, &name))
            }
        }
    }

    /// The walk's next node, unless there is nothing to do for `name`: it is
    /// already resolved, on a cycle, or undefined.
    fn open(&self, name: &VariableName) -> Option<Pending<'map>> {
        if self.resolved.contains_key(name) || self.cyclic.contains(name) {
            return None;
        }
        let value = self.map.get(name)?.as_str();
        Some(Pending {
            name: name.clone(),
            value,
            dependencies: referenced_variables(value),
        })
    }

    /// Expands the top node, whose dependencies are all settled by now.
    fn finish(&mut self, pending: &mut Vec<Pending<'map>>) -> Result<(), VariableError> {
        let Some(node) = pending.pop() else {
            return Ok(());
        };
        let resolution = self.expand(node.value);
        if let Ok(Cow::Owned(text)) = &resolution {
            self.budget.charge(text.len())?;
        }
        self.resolved.insert(node.name, resolution);
        Ok(())
    }
}

/// Appends `text` to `output`, kept apart from what it would merge with,
/// unless that would push it past [`MAX_SUBSTITUTED_BYTES`].
fn append_bounded(output: &mut String, text: &str) -> Result<(), VariableError> {
    let separator = separator_between(output, text);
    let appended = separator.len().saturating_add(text.len());
    if output.len().saturating_add(appended) > MAX_SUBSTITUTED_BYTES {
        return Err(VariableError::ExpansionLimit {
            limit_bytes: MAX_SUBSTITUTED_BYTES,
        });
    }
    output.push_str(separator);
    output.push_str(text);
    Ok(())
}
