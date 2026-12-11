//! Bounded history of transactions and link events shown in the log panel.

use std::collections::VecDeque;

use chrono::{DateTime, Local};

pub const CAPACITY: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    /// Connection state changes and other non-transaction events.
    Event,
    Success,
    Failure,
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub at: DateTime<Local>,
    pub kind: LogKind,
    pub summary: String,
    /// Secondary line, e.g. the request PDU.
    pub detail: Option<String>,
}

#[derive(Debug, Default)]
pub struct TransactionLog {
    entries: VecDeque<LogEntry>,
    successes: u64,
    failures: u64,
}

impl TransactionLog {
    pub fn push(&mut self, kind: LogKind, summary: impl Into<String>, detail: Option<String>) {
        match kind {
            LogKind::Success => self.successes += 1,
            LogKind::Failure => self.failures += 1,
            LogKind::Event => {}
        }
        if self.entries.len() == CAPACITY {
            self.entries.pop_back();
        }
        self.entries.push_front(LogEntry {
            at: Local::now(),
            kind,
            summary: summary.into(),
            detail,
        });
    }

    pub fn event(&mut self, summary: impl Into<String>) {
        self.push(LogKind::Event, summary, None);
    }

    /// Newest first.
    pub fn entries(&self) -> impl Iterator<Item = &LogEntry> {
        self.entries.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn successes(&self) -> u64 {
        self.successes
    }

    pub fn failures(&self) -> u64 {
        self.failures
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_newest_entries_and_counts() {
        let mut log = TransactionLog::default();
        for i in 0..CAPACITY + 5 {
            let kind = if i % 2 == 0 {
                LogKind::Success
            } else {
                LogKind::Failure
            };
            log.push(kind, i.to_string(), None);
        }
        log.event("connected");

        assert_eq!(log.entries().count(), CAPACITY);
        assert_eq!(log.entries().next().unwrap().summary, "connected");
        assert_eq!(log.successes() + log.failures(), (CAPACITY + 5) as u64);

        log.clear();
        assert!(log.is_empty());
        assert_eq!(log.successes(), 0);
    }
}
