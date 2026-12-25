//! Free-space distribution of a flex container: the flexible lengths (CSS
//! Flexbox L1 §9.7), `justify-content` and `align-content`.

use graphics::{Au, Px};

use super::Axis;
use super::items::ResolvedItem;
use crate::domain::computed::flex::{AlignContent, FlexFactor, JustifyContent};

// ---- main-axis distribution: flex-grow / flex-shrink (CSS Flexbox L1 §9.7) -

/// Resolves every item's used main size, and reports the main-axis space
/// `justify-content` still has to place. Every round distributes the free space
/// over the items still flexing, then freezes those that break their bounds in
/// the direction of the total violation (CSS Flexbox L1 §9.7).
pub(super) fn resolve_main_sizes(
    line: &[ResolvedItem],
    main_available: Option<Au>,
) -> (Vec<Au>, Au) {
    let Some(available) = main_available else {
        let sizes = line.iter().map(ResolvedItem::hypothetical);
        return (sizes.collect(), Au::ZERO);
    };
    let used = line.iter().fold(Au::ZERO, |sum, item| {
        sum.saturating_add(item.outer_hypothetical())
    });
    let flexing = if used < available {
        Flexing::Grow
    } else {
        Flexing::Shrink
    };
    let mut frozen: Vec<Option<Au>> = line.iter().map(|item| flexing.inflexible(item)).collect();
    while frozen.iter().any(Option::is_none) {
        freeze_violators(line, &mut frozen, flexing, available);
    }
    let sizes: Vec<Au> = frozen.into_iter().flatten().collect();
    let taken = line.iter().zip(&sizes).fold(Au::ZERO, |sum, (item, size)| {
        sum.saturating_add(*size).saturating_add(item.around)
    });
    (sizes, available.saturating_sub(taken))
}

/// One round of §9.7 step 4: at least one more item is frozen.
fn freeze_violators(
    line: &[ResolvedItem],
    frozen: &mut [Option<Au>],
    flexing: Flexing,
    available: Au,
) {
    let targets = flex_once(line, frozen, flexing, available);
    let clamped: Vec<Au> = line
        .iter()
        .zip(&targets)
        .map(|(item, target)| item.bounds.clamp(*target))
        .collect();
    let violation = clamped
        .iter()
        .zip(&targets)
        .zip(frozen.iter())
        .filter(|(_, frozen)| frozen.is_none())
        .fold(0_i64, |sum, ((used, target), _)| {
            sum.saturating_add(i64::from(used.saturating_sub(*target).raw()))
        });
    for ((slot, used), target) in frozen.iter_mut().zip(clamped).zip(targets) {
        let freezes = match violation.signum() {
            0 => true,
            1 => used > target,
            _ => used < target,
        };
        if slot.is_none() && freezes {
            *slot = Some(used);
        }
    }
}

/// Which flex factor a line uses (CSS Flexbox L1 §9.7.1).
#[derive(Clone, Copy)]
enum Flexing {
    Grow,
    Shrink,
}

impl Flexing {
    fn weight(self, item: &ResolvedItem) -> i64 {
        match self {
            Self::Grow => factor_weight_raw(item.flex.grow()),
            Self::Shrink => shrink_weight(item),
        }
    }

    /// The size of an item this flexing cannot move, frozen at the start: it
    /// has no factor, or its bounds already hold it the other way (§9.7.2).
    fn inflexible(self, item: &ResolvedItem) -> Option<Au> {
        let hypothetical = item.hypothetical();
        let held = match self {
            Self::Grow => item.basis > hypothetical,
            Self::Shrink => item.basis < hypothetical,
        };
        (held || self.weight(item) == 0).then_some(hypothetical)
    }
}

/// The free space shared out over the items not yet frozen; a frozen item
/// keeps its size.
fn flex_once(
    line: &[ResolvedItem],
    frozen: &[Option<Au>],
    flexing: Flexing,
    available: Au,
) -> Vec<Au> {
    let mut bases = Vec::with_capacity(line.len());
    let mut weights = Vec::with_capacity(line.len());
    let mut used = Au::ZERO;
    for (item, &frozen) in line.iter().zip(frozen) {
        let size = frozen.unwrap_or(item.basis);
        used = used.saturating_add(size).saturating_add(item.around);
        bases.push(size);
        weights.push(frozen.map_or_else(|| flexing.weight(item), |_| 0));
    }
    let free = available.saturating_sub(used);
    apply_deltas(&bases, &distribute(free, &weights))
}

fn apply_deltas(bases: &[Au], deltas: &[Au]) -> Vec<Au> {
    bases
        .iter()
        .zip(deltas)
        // A target may go below zero: it then counts as a violation, and the
        // clamp corrects it (CSS Flexbox L1 §9.7).
        .map(|(base, delta)| base.saturating_add(*delta))
        .collect()
}

/// `flex-shrink`'s weight is scaled by the item's own basis (CSS Flexbox L1
/// §9.7.4b) — a bigger item shrinks more for the same factor.
fn shrink_weight(item: &ResolvedItem) -> i64 {
    let factor = factor_weight_raw(item.flex.shrink());
    let basis = i64::from(item.basis.raw().max(0));
    factor.saturating_mul(basis)
}

/// The scale a `FlexFactor` is turned into an integer weight at, before any
/// further arithmetic touches an [`Au`] (`ADR-0016`).
const WEIGHT_SCALE: f32 = 1000.0;

/// The one place a dimensionless `FlexFactor` crosses into `Au`-flavoured
/// integer arithmetic — through [`Au::from_px`], the crate's one sanctioned
/// float-to-fixed-point crossing, the same way [`crate::domain::length::Length::resolve_to_au`]
/// turns a declared magnitude into geometry. Everything downstream of this
/// call (`distribute`) works in plain integer numerator/denominator division.
fn factor_weight_raw(factor: FlexFactor) -> i64 {
    let scaled = Au::from_px(Px::new(factor.value() * WEIGHT_SCALE)).unwrap_or(Au::ZERO);
    i64::from(scaled.raw())
}

// ---- justify-content: main-axis placement within a line (CSS Flexbox L1 §9.4) --

/// Every item's main-axis margins, and the free space left for
/// `justify-content`: `auto` margins take the positive free space in equal
/// shares before it does (CSS Flexbox L1 §8.1).
pub(super) fn main_margins_of(
    line: &[ResolvedItem],
    axis: Axis,
    leftover: Au,
) -> (Vec<(Au, Au)>, Au) {
    let mut weights = Vec::with_capacity(line.len().saturating_mul(2));
    for item in line {
        let (leading, trailing) = axis.auto_main_margins(item.metrics);
        weights.push(i64::from(leading));
        weights.push(i64::from(trailing));
    }
    let takers = weights.iter().any(|weight| *weight > 0);
    let shares = distribute(leftover.larger(Au::ZERO), &weights);
    let mut shares = shares.into_iter();
    let margins = line.iter().map(|item| {
        let (leading, trailing) = axis.main_margins(item.metrics.edges().margin());
        let added_before = shares.next().unwrap_or(Au::ZERO);
        let added_after = shares.next().unwrap_or(Au::ZERO);
        (
            leading.saturating_add(added_before),
            trailing.saturating_add(added_after),
        )
    });
    let margins = margins.collect();
    if takers && leftover > Au::ZERO {
        return (margins, Au::ZERO);
    }
    (margins, leftover)
}

/// Where every item's border box starts along the main axis, in **abstract**
/// start-to-end coordinates (main-start is always `0`, regardless of
/// direction) — [`mirror_main_origin`] flips this into physical space for a
/// `*-reverse` direction once the container's main extent is known.
pub(super) fn abstract_positions(
    line: &[ResolvedItem],
    resolved_mains: &[Au],
    axis: Axis,
    margins: &[(Au, Au)],
    (start, gaps): (Au, Vec<Au>),
    gap: Au,
) -> Vec<(Au, Au)> {
    let count = line.len();
    let mut cursor = start;
    let mut gap_iter = gaps.into_iter();
    let mut placed = Vec::with_capacity(count);
    for ((item, &main_size), &(leading, trailing)) in line.iter().zip(resolved_mains).zip(margins) {
        let border_origin = cursor.saturating_add(leading);
        let border_main = main_size.saturating_add(axis.inner_main(item.metrics));
        placed.push((border_origin, border_main));
        let outer = leading.saturating_add(border_main).saturating_add(trailing);
        cursor = cursor.saturating_add(outer);
        if let Some(space) = gap_iter.next() {
            cursor = cursor.saturating_add(space).saturating_add(gap);
        }
    }
    placed
}

pub(super) fn justify_offsets(
    justify: JustifyContent,
    leftover: Au,
    count: usize,
) -> (Au, Vec<Au>) {
    let no_gaps = vec![Au::ZERO; count.saturating_sub(1)];
    if leftover.is_zero() || count == 0 {
        return (Au::ZERO, no_gaps);
    }
    match justify {
        // With no room the `space-*` values fall back to `safe flex-start` or
        // `safe center` (CSS Flexbox L1 §8.2): both start at the main start.
        JustifyContent::SpaceBetween
        | JustifyContent::SpaceAround
        | JustifyContent::SpaceEvenly
            if leftover < Au::ZERO =>
        {
            (Au::ZERO, no_gaps)
        }
        JustifyContent::FlexStart => (Au::ZERO, no_gaps),
        JustifyContent::FlexEnd => (leftover, no_gaps),
        JustifyContent::Center => (center_share(leftover), no_gaps),
        JustifyContent::SpaceBetween => space_between(leftover, count, no_gaps),
        JustifyContent::SpaceAround => {
            slots_to_start_and_gaps(leftover, &around_weights(count), count)
        }
        JustifyContent::SpaceEvenly => {
            slots_to_start_and_gaps(leftover, &vec![1_i64; count.saturating_add(1)], count)
        }
    }
}

fn space_between(leftover: Au, count: usize, no_gaps: Vec<Au>) -> (Au, Vec<Au>) {
    if count < 2 {
        return (Au::ZERO, no_gaps);
    }
    let weights = vec![1_i64; count.saturating_sub(1)];
    (Au::ZERO, distribute(leftover, &weights))
}

fn center_share(leftover: Au) -> Au {
    distribute(leftover, &[1, 1])
        .first()
        .copied()
        .unwrap_or(Au::ZERO)
}

fn around_weights(count: usize) -> Vec<i64> {
    let mut weights = vec![2_i64; count.saturating_add(1)];
    set_ends(&mut weights, 1);
    weights
}

const fn set_ends(weights: &mut [i64], value: i64) {
    if let Some(first) = weights.first_mut() {
        *first = value;
    }
    if let Some(last) = weights.last_mut() {
        *last = value;
    }
}

/// Splits `leftover` over `count + 1` slots (the space before the first item,
/// between every pair, and after the last) and reports the first slot plus the
/// `count - 1` between-item ones — the trailing slot is empty space nothing
/// needs to know the size of.
fn slots_to_start_and_gaps(leftover: Au, weights: &[i64], count: usize) -> (Au, Vec<Au>) {
    let shares = distribute(leftover, weights);
    let start = shares.first().copied().unwrap_or(Au::ZERO);
    let gaps = shares.get(1..count).map(<[Au]>::to_vec).unwrap_or_default();
    (start, gaps)
}

/// Flips an abstract (always start-to-end) main-axis origin into physical
/// space for `row-reverse` / `column-reverse`.
pub(super) const fn mirror_main_origin(
    axis: Axis,
    main_extent: Au,
    origin: Au,
    border_size: Au,
) -> Au {
    if !axis.is_reversed() {
        return origin;
    }
    main_extent
        .saturating_sub(origin)
        .saturating_sub(border_size)
}

// ---- align-content: cross-axis placement of the lines themselves (CSS Flexbox L1 §9.6) --

/// Distributes the container's cross size over its lines. Per spec this only
/// ever has an effect with two or more lines — the early return below is that
/// rule, not an extra simplification.
pub(super) fn distribute_align_content(
    align_content: AlignContent,
    resolved_cross_total: Au,
    natural_sizes: &[Au],
) -> (Au, Vec<Au>, Vec<Au>) {
    let count = natural_sizes.len();
    let natural_sum = natural_sizes
        .iter()
        .fold(Au::ZERO, |sum, size| sum.saturating_add(*size));
    let leftover = resolved_cross_total.saturating_sub(natural_sum);
    let no_gaps = vec![Au::ZERO; count.saturating_sub(1)];
    if count <= 1 || leftover.is_zero() {
        return (Au::ZERO, natural_sizes.to_vec(), no_gaps);
    }
    match align_content {
        AlignContent::Stretch => (Au::ZERO, stretch_lines(natural_sizes, leftover), no_gaps),
        AlignContent::FlexStart => (Au::ZERO, natural_sizes.to_vec(), no_gaps),
        AlignContent::FlexEnd => (leftover, natural_sizes.to_vec(), no_gaps),
        AlignContent::Center => (center_share(leftover), natural_sizes.to_vec(), no_gaps),
        AlignContent::SpaceBetween => {
            let weights = vec![1_i64; count.saturating_sub(1)];
            (
                Au::ZERO,
                natural_sizes.to_vec(),
                distribute(leftover, &weights),
            )
        }
        AlignContent::SpaceAround => {
            let (start, gaps) = slots_to_start_and_gaps(leftover, &around_weights(count), count);
            (start, natural_sizes.to_vec(), gaps)
        }
    }
}

fn stretch_lines(natural_sizes: &[Au], leftover: Au) -> Vec<Au> {
    let weights = vec![1_i64; natural_sizes.len()];
    let extra = distribute(leftover, &weights);
    natural_sizes
        .iter()
        .zip(extra)
        .map(|(size, share)| size.saturating_add(share))
        .collect()
}

// ---- generic integer proportional distribution -----------------------------

/// Splits `total` proportionally over `weights`, in pure integer arithmetic
/// (`ADR-0016`): each share is `total * weight / sum(weights)`, and the
/// rounding remainder is handed out one raw unit at a time, in order, so the
/// shares always sum back to exactly `total`.
fn distribute(total: Au, weights: &[i64]) -> Vec<Au> {
    let sum = weights
        .iter()
        .fold(0_i64, |acc, weight| acc.saturating_add(*weight));
    if sum == 0 {
        return weights.iter().map(|_| Au::ZERO).collect();
    }
    let raw = i64::from(total.raw());
    let mut shares: Vec<i64> = weights
        .iter()
        .map(|weight| raw.saturating_mul(*weight).checked_div(sum).unwrap_or(0))
        .collect();
    let allocated = shares
        .iter()
        .fold(0_i64, |acc, share| acc.saturating_add(*share));
    let mut leftover = raw.saturating_sub(allocated);
    distribute_leftover(&mut shares, weights, &mut leftover);
    shares
        .into_iter()
        .map(|share| i32::try_from(share).map_or(Au::ZERO, Au::from_raw))
        .collect()
}

/// Hands out the rounding remainder from [`distribute`] one raw unit per
/// weighted slot, in order — deterministic, and bounded (the remainder is
/// always smaller in magnitude than `weights.len()`, so this always
/// terminates within a handful of passes).
fn distribute_leftover(shares: &mut [i64], weights: &[i64], leftover: &mut i64) {
    if *leftover == 0 {
        return;
    }
    let step: i64 = if *leftover > 0 { 1 } else { -1 };
    loop {
        let mut progressed = false;
        for (share, weight) in shares.iter_mut().zip(weights.iter()) {
            if *leftover == 0 {
                return;
            }
            if *weight > 0 {
                *share = share.saturating_add(step);
                *leftover = leftover.saturating_sub(step);
                progressed = true;
            }
        }
        if !progressed {
            return;
        }
    }
}
