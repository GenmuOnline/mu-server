use std::collections::VecDeque;
use std::time::Duration;

use crate::{Cell, Direction, MapRules};

/// A requested walk or, with no steps, a turn in place.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Path {
    /// Reported starting cell of the requested walk.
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
        if path.steps.len() > usize::from(rules.longest_path_steps) {
            return None;
        }
        let margin = margin.min(rules.step / 3);
        if rules.step.is_zero() || path.steps.is_empty() {
            return Walk::from_reported(&path, cell, rules, now);
        }
        if path.from == cell {
            if !self.current_origin_is_timely(received, margin) {
                return None;
            }
            return Some((cell, Walk::plan(cell, &path.steps, path.facing, rules, now)?));
        }
        if self.recent_cell(path.from, received, margin) {
            let directions = match path.steps.as_slice() {
                [first, rest @ ..] if path.from.step(*first) == Some(cell) => rest,
                directions => directions,
            };
            return Some((cell, Walk::plan(cell, directions, path.facing, rules, now)?));
        }
        if let Some(step) = previous.steps.front().filter(|step| step.cell == path.from) {
            return Some((cell, step.keep(&path, rules, received, margin)?));
        }
        if !self.allows_origin(cell, path.from, rules.step, received) {
            return None;
        }
        Walk::from_reported(&path, cell, rules, now)
    }

    fn current_origin_is_timely(&self, received: Duration, margin: Duration) -> bool {
        self.previous_cell.is_none() || self.last_motion.is_none_or(|at| at.saturating_sub(received) <= margin)
    }
}

#[derive(Default)]
pub(crate) struct Walk {
    steps: VecDeque<Step>,
    final_facing: Option<Direction>,
}

#[derive(Clone, Copy)]
pub(crate) struct Step {
    due: Duration,
    pub(crate) cell: Cell,
    pub(crate) facing: Direction,
}

impl Step {
    fn keep(self, path: &Path, rules: &MapRules, received: Duration, margin: Duration) -> Option<Walk> {
        if self.due.saturating_sub(received) > margin {
            return None;
        }
        let mut walk = Walk::plan(self.cell, &path.steps, path.facing, rules, self.due)?;
        walk.steps.push_front(self);
        Some(walk)
    }
}

impl Walk {
    fn from_reported(path: &Path, from: Cell, rules: &MapRules, now: Duration) -> Option<(Cell, Self)> {
        if !from.within_distance(path.from, rules.start_tolerance_cells) {
            return None;
        }
        if !from.cells_to(path.from).all(|cell| rules.terrain.can_walk(cell)) {
            return None;
        }
        let origin = if path.steps.is_empty() { from } else { path.from };
        Some((origin, Self::plan(origin, &path.steps, path.facing, rules, now)?))
    }

    fn plan(
        origin: Cell,
        directions: &[Direction],
        facing: Direction,
        rules: &MapRules,
        now: Duration,
    ) -> Option<Self> {
        let mut steps = VecDeque::new();
        let mut cell = origin;
        let mut due = now;
        for &direction in directions {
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
        Some(Self {
            steps,
            final_facing: Some(facing),
        })
    }

    pub(crate) fn arrival_with_replacement(
        &self,
        path: &Path,
        rules: &MapRules,
        (received, now, margin): (Duration, Duration, Duration),
    ) -> Option<(Cell, Cell, Direction)> {
        let step = self.steps.front()?;
        let margin = margin.min(rules.step / 3);
        if self.steps.len() != 1
            || path.from != step.cell
            || !(received < step.due && step.due <= now)
            || step.due - received > margin
            || path.steps.len() > usize::from(rules.longest_path_steps)
        {
            return None;
        }
        let target = Self::plan(step.cell, &path.steps, path.facing, rules, now)?.target()?;
        Some((step.cell, target, step.facing))
    }

    pub(crate) fn target(&self) -> Option<Cell> {
        self.steps.back().map(|step| step.cell)
    }

    pub(crate) fn due(&self) -> Option<Duration> {
        self.steps.front().map(|step| step.due)
    }

    pub(crate) fn take_step(&mut self) -> Option<Step> {
        let mut step = self.steps.pop_front()?;
        if self.steps.is_empty() {
            step.facing = self.final_facing.unwrap_or(step.facing);
        }
        Some(step)
    }
}
