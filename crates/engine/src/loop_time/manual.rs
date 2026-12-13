use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use magic_island_protocol::DataEvent;

use super::LoopTime;

const SEND_NOTICE: Duration = Duration::from_millis(1);
const REAL_CAP: Duration = Duration::from_secs(10);
const PARKS_AFTER_EVERY_SEND: u64 = 2;

#[derive(Default)]
struct Ticks {
    offset: Duration,
    parked: u64,
    waits: Vec<Duration>,
}

#[derive(Clone)]
pub(crate) struct ManualTime {
    origin: Instant,
    shared: Arc<(Mutex<Ticks>, Condvar)>,
}

impl ManualTime {
    pub(crate) fn new() -> ManualTime {
        ManualTime {
            origin: Instant::now(),
            shared: Arc::new((Mutex::new(Ticks::default()), Condvar::new())),
        }
    }

    fn ticks(&self) -> MutexGuard<'_, Ticks> {
        self.shared.0.lock().expect("the manual time lock")
    }

    fn wake(&self) -> &Condvar {
        &self.shared.1
    }

    pub(crate) fn waits(&self) -> Vec<Duration> {
        self.ticks().waits.clone()
    }

    pub(crate) fn advance(&self, by: Duration) {
        self.ticks().offset += by;
        self.wake().notify_all();
    }

    pub(crate) fn settle(&self) {
        let started = Instant::now();
        let mut ticks = self.ticks();
        let wanted = ticks.parked + PARKS_AFTER_EVERY_SEND;
        while ticks.parked < wanted {
            assert!(
                started.elapsed() < REAL_CAP,
                "the loop did not go idle within {REAL_CAP:?} of real time"
            );
            self.wake().notify_all();
            ticks = self
                .wake()
                .wait_timeout(ticks, SEND_NOTICE)
                .expect("the manual time lock")
                .0;
        }
    }

    pub(crate) fn run_for(&self, span: Duration) {
        self.settle();
        self.advance(span);
        self.settle();
    }

    pub(crate) fn run_in_steps(&self, span: Duration, step: Duration) {
        let mut passed = Duration::ZERO;
        while passed < span {
            let next = step.min(span - passed);
            self.run_for(next);
            passed += next;
        }
    }

    pub(crate) fn keep_pace_until(&self, step: Duration, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(
                started.elapsed() < REAL_CAP,
                "the awaited state did not come within {REAL_CAP:?} of real time"
            );
            std::thread::sleep(step);
            self.run_for(step);
        }
    }

    pub(crate) fn keep_pace_until_received<T>(&self, rx: &Receiver<T>, step: Duration) -> T {
        let mut received = None;
        self.keep_pace_until(step, || {
            received = rx.try_recv().ok();
            received.is_some()
        });
        received.expect("keep_pace_until returns only once something was received")
    }
}

impl LoopTime for ManualTime {
    fn now(&self) -> Instant {
        self.origin + self.ticks().offset
    }

    fn recv(
        &self,
        events: &Receiver<DataEvent>,
        timeout: Duration,
    ) -> Result<DataEvent, RecvTimeoutError> {
        let deadline = {
            let mut ticks = self.ticks();
            ticks.waits.push(timeout);
            self.origin + ticks.offset + timeout
        };
        loop {
            match events.try_recv() {
                Ok(event) => return Ok(event),
                Err(TryRecvError::Disconnected) => return Err(RecvTimeoutError::Disconnected),
                Err(TryRecvError::Empty) => {}
            }
            let mut ticks = self.ticks();
            if self.origin + ticks.offset >= deadline {
                return Err(RecvTimeoutError::Timeout);
            }
            ticks.parked += 1;
            self.wake().notify_all();
            let _ = self
                .wake()
                .wait_timeout(ticks, SEND_NOTICE)
                .expect("the manual time lock");
        }
    }
}
