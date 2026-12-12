use std::{
    io::{self, Read, Write},
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub struct Progress {
    pub completed: u64,
    pub total: Option<u64>,
    pub remaining: Option<Duration>,
}

pub struct Meter {
    started: Instant,
    updated: Instant,
    completed: u64,
    total: Option<u64>,
}

impl Meter {
    pub fn new(total: Option<u64>) -> Self {
        let now = Instant::now();
        Self {
            started: now,
            updated: now,
            completed: 0,
            total: total.filter(|total| *total > 0),
        }
    }

    pub fn advance(&mut self, amount: u64) -> Option<Progress> {
        self.completed = self.completed.saturating_add(amount);
        if self.updated.elapsed() < Duration::from_millis(200) {
            return None;
        }
        self.updated = Instant::now();
        Some(self.snapshot())
    }

    pub fn snapshot(&self) -> Progress {
        let seconds = self.started.elapsed().as_secs_f64();
        let remaining = self.total.and_then(|total| {
            if self.completed >= total {
                Some(Duration::ZERO)
            } else if self.completed > 0 && seconds >= 0.5 {
                Duration::try_from_secs_f64(
                    seconds * total.saturating_sub(self.completed) as f64 / self.completed as f64,
                )
                .ok()
            } else {
                None
            }
        });
        Progress {
            completed: self.completed,
            total: self.total,
            remaining,
        }
    }
}

pub fn copy(
    source: impl Read,
    target: &mut impl Write,
    on_read: &mut impl FnMut(u64),
) -> io::Result<u64> {
    struct Counted<R, F> {
        source: R,
        on_read: F,
    }

    impl<R: Read, F: FnMut(u64)> Read for Counted<R, F> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let amount = self.source.read(buffer)?;
            if amount > 0 {
                (self.on_read)(amount as u64);
            }
            Ok(amount)
        }
    }

    io::copy(&mut Counted { source, on_read }, target)
}
