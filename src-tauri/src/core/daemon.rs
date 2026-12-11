use parking_lot::{Condvar, Mutex};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct DaemonState {
    enabled: bool,
    stop: bool,
    interval: Duration,
}

/// Reusable Condvar-parked background worker.
///
/// Architectural invariant:
/// - Defaults to disabled (`enabled = false`).
/// - When disabled, parks on `Condvar::wait` with ZERO timer wakeups and ZERO polling.
pub struct ParkedDaemon {
    inner: Arc<(Mutex<DaemonState>, Condvar)>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl ParkedDaemon {
    pub fn spawn<F>(name: &str, interval: Duration, mut tick: F) -> Self
    where
        F: FnMut() + Send + 'static,
    {
        let inner = Arc::new((
            Mutex::new(DaemonState {
                enabled: false,
                stop: false,
                interval,
            }),
            Condvar::new(),
        ));
        let worker_inner = Arc::clone(&inner);
        let handle = thread::Builder::new()
            .name(format!("lindeck-{}", name))
            .spawn(move || {
                let (lock, cvar) = &*worker_inner;
                loop {
                    let interval = {
                        let mut st = lock.lock();
                        while !st.enabled && !st.stop {
                            // Zero-wakeup sleep while disabled.
                            cvar.wait(&mut st);
                        }
                        if st.stop {
                            break;
                        }
                        st.interval
                    };

                    tick();

                    let mut st = lock.lock();
                    if st.stop {
                        break;
                    }
                    if st.enabled {
                        cvar.wait_for(&mut st, interval);
                    }
                }
            })
            .expect("failed to spawn parked daemon thread");

        Self {
            inner,
            handle: Mutex::new(Some(handle)),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let (lock, cvar) = &*self.inner;
        let mut st = lock.lock();
        st.enabled = enabled;
        cvar.notify_all();
    }

    pub fn is_enabled(&self) -> bool {
        self.inner.0.lock().enabled
    }

    pub fn shutdown(&self) {
        {
            let (lock, cvar) = &*self.inner;
            let mut st = lock.lock();
            st.stop = true;
            st.enabled = false;
            cvar.notify_all();
        }
        if let Some(h) = self.handle.lock().take() {
            let _ = h.join();
        }
    }
}

impl Drop for ParkedDaemon {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn parked_daemon_has_zero_ticks_when_disabled_and_runs_when_enabled() {
        let counter = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::clone(&counter);
        let daemon = ParkedDaemon::spawn("test-guard", Duration::from_millis(15), move || {
            c2.fetch_add(1, Ordering::SeqCst);
        });

        assert!(!daemon.is_enabled());
        thread::sleep(Duration::from_millis(50));
        assert_eq!(counter.load(Ordering::SeqCst), 0);

        daemon.set_enabled(true);
        thread::sleep(Duration::from_millis(60));
        let ran = counter.load(Ordering::SeqCst);
        assert!(ran >= 1, "expected daemon to tick when enabled");

        daemon.set_enabled(false);
        thread::sleep(Duration::from_millis(25));
        let paused_at = counter.load(Ordering::SeqCst);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(counter.load(Ordering::SeqCst), paused_at);

        daemon.shutdown();
    }
}
