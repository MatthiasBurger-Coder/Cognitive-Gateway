use gateway_application::execution::Clock;
use std::time::Instant;

#[derive(Debug)]
pub struct ManualClock(pub std::sync::Mutex<Instant>);

impl Clock for ManualClock {
    fn monotonic(&self) -> Instant {
        *self.0.lock().unwrap()
    }
}
