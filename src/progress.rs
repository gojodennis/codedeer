// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use std::{
    io::{self, Write},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

enum Event {
    Receiving,
    Stop,
}

pub(crate) struct Wait {
    events: Sender<Event>,
    worker: Option<JoinHandle<()>>,
}

impl Wait {
    pub fn start(label: String, run: Instant, limit: u64) -> Self {
        let (events, rx) = mpsc::channel();
        let start = Instant::now();
        let worker = thread::Builder::new()
            .name("progress".into())
            .spawn(move || {
                let mut output = io::stderr();
                let mut width = 0;
                let mut phase = "waiting";
                loop {
                    let line = frame(
                        &label,
                        phase,
                        start.elapsed(),
                        limit.saturating_sub(run.elapsed().as_secs()),
                    );
                    width = width.max(line.len());
                    if write!(output, "\r{line:width$}")
                        .and_then(|_| output.flush())
                        .is_err()
                    {
                        return;
                    }
                    match rx.recv_timeout(Duration::from_millis(125)) {
                        Ok(Event::Receiving) => phase = "receiving",
                        Err(RecvTimeoutError::Timeout) => {}
                        _ => break,
                    }
                }
                let _ = write!(output, "\r{:width$}\r", "");
                let _ = output.flush();
            })
            .ok();
        Self { events, worker }
    }

    pub fn receiving(&self) {
        let _ = self.events.send(Event::Receiving);
    }
}

// Finish the last redraw before the next log, including on early HTTP errors.
impl Drop for Wait {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn frame(label: &str, phase: &str, elapsed: Duration, left: u64) -> String {
    let spinner = ['|', '/', '-', '\\'][(elapsed.as_millis() / 125 % 4) as usize];
    format!(
        "  {spinner}  {label}  |  {phase} {}  |  run limit in {}",
        clock(elapsed.as_secs()),
        clock(left)
    )
}

#[test]
fn shows_live_request_time_and_separate_run_deadline() {
    let first = frame("2/7  Checking F001", "waiting", Duration::ZERO, 301);
    assert_ne!(
        first,
        frame(
            "2/7  Checking F001",
            "waiting",
            Duration::from_millis(125),
            301
        )
    );
    let later = frame(
        "2/7  Checking F001",
        "receiving",
        Duration::from_secs(73),
        228,
    );
    assert!(later.contains("Checking F001  |  receiving 1:13  |  run limit in 3:48"));
    assert!(!later.contains('%'));
}
