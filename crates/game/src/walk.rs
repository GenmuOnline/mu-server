use std::collections::VecDeque;
use std::time::Duration;

use crate::{Cell, Direction, MapRules};

/// A requested walk or, with no steps, a turn in place.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Path {
    /// Reported starting cell, which must be within tolerance and reachable along a walkable segment.
    pub from: Cell,
    /// Directions from the reported cell, or empty for a turn at the player's current cell.
    pub steps: Vec<Direction>,
    /// Facing to announce for this walk or turn.
    pub facing: Direction,
}

#[derive(Default)]
pub(crate) struct WalkControl {
    last_motion: Option<Duration>,
    previous_cell: Option<Cell>,
    pub(crate) refusals: u64,
}

impl WalkControl {
    fn allows_origin(&self, from: Cell, origin: Cell, step: Duration, now: Duration) -> bool {
        let steps = from.x.abs_diff(origin.x).max(from.y.abs_diff(origin.y));
        self.last_motion
            .is_none_or(|last| now.saturating_sub(last) >= step.saturating_mul(u32::from(steps)))
    }

    pub(crate) fn begin(&mut self, now: Duration, corrected_origin: bool) {
        if corrected_origin {
            self.last_motion = Some(now);
            self.previous_cell = None;
        } else {
            self.last_motion.get_or_insert(now);
        }
    }

    pub(crate) fn stepped(&mut self, from: Cell, at: Duration) {
        self.last_motion = Some(at);
        self.previous_cell = Some(from);
    }

    pub(crate) fn forget_previous_cell(&mut self) {
        self.previous_cell = None;
    }

    fn recent_cell(&self, origin: Cell, received: Duration, margin: Duration) -> bool {
        self.previous_cell == Some(origin) && self.last_motion.is_some_and(|at| at.abs_diff(received) <= margin)
    }

    pub(crate) fn replan(
        &self,
        (path, cell): (Path, Cell),
        previous: &Walk,
        rules: &MapRules,
        (received, now, margin): (Duration, Duration, Duration),
    ) -> Option<(Cell, Walk)> {
        let margin = margin.min(rules.step / 3);
        let (origin, walk) = Walk::plan(&path, cell, rules, now)?;
        if rules.step.is_zero() || path.steps.is_empty() {
            return Some((origin, walk));
        }
        if origin == cell {
            return (self.previous_cell.is_none()
                || self.last_motion.is_none_or(|at| at.saturating_sub(received) <= margin))
            .then_some((origin, walk));
        }
        if self.recent_cell(origin, received, margin) {
            let rebased = Path { from: cell, ..path };
            return Walk::plan(&rebased, cell, rules, now);
        }
        if let Some(step) = previous.steps.front().filter(|step| step.cell == origin) {
            if step.due.saturating_sub(received) > margin {
                return None;
            }
            let (_, mut replacement) = Walk::plan(&path, cell, rules, step.due)?;
            replacement.steps.push_front(*step);
            return Some((cell, replacement));
        }
        self.allows_origin(cell, origin, rules.step, received)
            .then_some((origin, walk))
    }
}

#[derive(Default)]
pub(crate) struct Walk {
    steps: VecDeque<Step>,
}

#[derive(Clone, Copy)]
pub(crate) struct Step {
    due: Duration,
    pub(crate) cell: Cell,
    pub(crate) facing: Direction,
}

impl Walk {
    pub(crate) fn plan(path: &Path, from: Cell, rules: &MapRules, now: Duration) -> Option<(Cell, Self)> {
        if path.steps.len() > usize::from(rules.longest_path_steps) {
            return None;
        }
        if !from.within_distance(path.from, rules.start_tolerance_cells) {
            return None;
        }
        if !from.cells_to(path.from).all(|cell| rules.terrain.can_walk(cell)) {
            return None;
        }
        let origin = if path.steps.is_empty() { from } else { path.from };

        let mut steps = VecDeque::new();
        let mut cell = origin;
        let mut due = now;
        for &direction in &path.steps {
            cell = cell.step(direction)?;
            if !rules.terrain.can_walk(cell) {
                return None;
            }
            due = due.checked_add(rules.step)?;
            steps.push_back(Step {
                due,
                cell,
                facing: direction,
            });
        }
        if let Some(last) = steps.back_mut() {
            last.facing = path.facing;
        }
        Some((origin, Self { steps }))
    }

    pub(crate) fn target(&self) -> Option<Cell> {
        self.steps.back().map(|step| step.cell)
    }

    pub(crate) fn due(&self) -> Option<Duration> {
        self.steps.front().map(|step| step.due)
    }

    pub(crate) fn take_step(&mut self) -> Option<Step> {
        self.steps.pop_front()
    }
}
