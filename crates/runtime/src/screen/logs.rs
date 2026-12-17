use std::collections::VecDeque;

#[derive(Clone, Debug)]
pub(crate) struct RecentLogs {
    capacity: usize,
    lines: VecDeque<String>,
}

impl RecentLogs {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            capacity,
            lines: VecDeque::new(),
        }
    }

    pub(crate) fn extend(&mut self, lines: impl IntoIterator<Item = String>) {
        if self.capacity == 0 {
            return;
        }
        for line in lines {
            if self.lines.len() == self.capacity {
                self.lines.pop_front();
            }
            self.lines.push_back(line);
        }
    }

    pub(super) fn lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    pub(super) fn len(&self) -> usize {
        self.lines.len()
    }
}
