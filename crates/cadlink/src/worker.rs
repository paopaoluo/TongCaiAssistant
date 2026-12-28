use super::CadResult;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, RecvTimeoutError},
};
use std::time::{Duration, Instant};

// No COM pointers cross thread boundaries. Never wait on a lock held during
// an RPC, nor tear down another thread's apartment while the server is busy.
pub(super) struct Watch {
    until: Instant,
    idle: Duration,
    last: Mutex<Option<Instant>>,
}

impl Watch {
    fn remaining(&self, update: bool) -> CadResult<Duration> {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if let Some(when) = *last {
            let limit = self.until.min(when + self.idle);
            if now < limit {
                if update {
                    *last = Some(now);
                }
                return Ok(limit - now);
            }
        }
        *last = None;
        Err("AutoCAD 响应超时，已停止后续调用。请检查弹窗或分批框选读取。".into())
    }

    pub(super) fn tick(&self) -> CadResult<()> {
        self.remaining(true).map(|_| ())
    }
}

struct Lease(&'static AtomicBool);
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[cfg(windows)]
pub(super) fn run<T: Send + 'static>(
    job: impl FnOnce(&Watch) -> CadResult<T> + Send + 'static,
) -> CadResult<T> {
    // Shared by capture AND zoom, even though their results have different types.
    static BUSY: AtomicBool = AtomicBool::new(false);
    run_exclusive(&BUSY, Duration::from_secs(4), Duration::from_secs(120), job)
}

fn run_exclusive<T: Send + 'static>(
    slot: &'static AtomicBool,
    idle: Duration,
    total: Duration,
    job: impl FnOnce(&Watch) -> CadResult<T> + Send + 'static,
) -> CadResult<T> {
    if slot
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return Err("上一次 AutoCAD 调用尚未结束，请先检查 CAD 是否忙碌或有弹窗。".into());
    }
    let lease = Lease(slot);
    let start = Instant::now();
    let watch = Arc::new(Watch {
        until: start + total,
        idle,
        last: Mutex::new(Some(start)),
    });
    let timer = watch.clone();
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("tc-cadlink".into())
        .spawn(move || {
            // The lease stays on this worker after a caller timeout. A hung server
            // may delay cleanup, but repeated clicks never accumulate stuck threads.
            let result = timer.tick().and_then(|_| job(&timer));
            drop(lease);
            let _ = sender.send(result);
        })
        .map_err(|_| "无法创建 AutoCAD 连接线程。")?;
    loop {
        match receiver.recv_timeout(watch.remaining(false)?) {
            Ok(result) => return result,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Err("AutoCAD 连接线程已中断。".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicBool, mpsc::channel};
    use std::time::Duration;

    #[test]
    fn stalled_server_returns_and_cannot_continue_or_accumulate_threads() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        let (release, paused) = channel();
        let (checked, after) = channel();
        let result = run_exclusive(
            &BUSY,
            Duration::from_millis(50),
            Duration::from_secs(2),
            move |watch| {
                let _ = paused.recv();
                checked.send(watch.tick()).unwrap();
                Ok(42)
            },
        );
        assert!(result.unwrap_err().contains("超时"));
        let next = run_exclusive(
            &BUSY,
            Duration::from_secs(2),
            Duration::from_secs(3),
            |_| Ok(()),
        );
        assert!(next.unwrap_err().contains("上一次"));
        release.send(()).unwrap();
        assert!(after.recv_timeout(Duration::from_secs(2)).unwrap().is_err());
    }
    #[test]
    fn isolated_missing_server_releases_the_slot_for_the_next_request() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        let wait = Duration::from_secs(3);
        let failure = run_exclusive(&BUSY, wait, wait, |_| Err::<(), _>("没有活动实例".into()));
        assert_eq!(failure.unwrap_err(), "没有活动实例");
        assert_eq!(run_exclusive(&BUSY, wait, wait, |_| Ok(12)).unwrap(), 12);
    }
}
