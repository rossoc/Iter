//! A task whose agent waits for the user is said once, when it starts waiting.

use std::collections::HashSet;

#[derive(Default)]
pub struct Announcer {
    waiting: HashSet<String>,
}

impl Announcer {
    /// The labels of `now` (the tasks awaiting at this poll) that were not awaiting at the last.
    pub fn update(&mut self, now: &[String]) -> Vec<String> {
        let new: Vec<String> = now
            .iter()
            .filter(|l| !self.waiting.contains(*l))
            .cloned()
            .collect();
        self.waiting = now.iter().cloned().collect();
        new
    }
}
