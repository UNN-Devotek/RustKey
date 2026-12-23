//! The engine and the platform sender behind one lock, shared by the input and UI threads.

use crate::config::Config;
use crate::engine::Engine;
use crate::platform::Sender;
use std::sync::{Mutex, MutexGuard, OnceLock};

pub struct Core {
    pub engine: Engine,
    pub sender: Sender,
}

impl Core {
    /// Deliver everything the engine has queued.
    pub fn flush(&mut self) {
        let deliveries = self.engine.take_outbox();
        if !deliveries.is_empty() {
            self.sender.deliver(&deliveries);
        }
    }
}

static CORE: OnceLock<Mutex<Core>> = OnceLock::new();

pub fn init(config: Config, sender: Sender) {
    let _ = CORE.set(Mutex::new(Core { engine: Engine::new(config), sender }));
}

pub fn lock() -> MutexGuard<'static, Core> {
    CORE.get().expect("core is initialised at startup").lock().unwrap_or_else(|e| e.into_inner())
}
