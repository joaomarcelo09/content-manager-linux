use std::io;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;

const WORKERS: usize = 2;
const PENDING: usize = 8;

type Job = Box<dyn FnOnce() + Send>;

pub(super) struct Pool(mpsc::SyncSender<Job>);

pub(super) fn shared() -> Result<&'static Pool, io::ErrorKind> {
    static POOL: OnceLock<Result<Pool, io::ErrorKind>> = OnceLock::new();
    POOL.get_or_init(|| Pool::new().map_err(|error| error.kind()))
        .as_ref()
        .map_err(|error| *error)
}

impl Pool {
    fn new() -> io::Result<Self> {
        let (send, receive) = mpsc::sync_channel::<Job>(PENDING);
        let queue = Arc::new(Mutex::new(receive));
        for _ in 0..WORKERS {
            let queue = queue.clone();
            thread::Builder::new()
                .name("content-preview".into())
                .spawn(move || loop {
                    let next = queue.lock().unwrap().recv();
                    match next {
                        Ok(job) => job(),
                        Err(_) => break,
                    }
                })?;
        }
        Ok(Self(send))
    }

    pub(super) fn submit(&self, job: impl FnOnce() + Send + 'static) -> bool {
        self.0.try_send(Box::new(job)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::time::Duration;

    #[test]
    fn two_active_jobs_and_eight_pending_then_recover() {
        let pool = Pool::new().unwrap();
        let gate = Arc::new(Barrier::new(3));
        let (send, receive) = mpsc::channel();
        for _ in 0..2 {
            let gate = gate.clone();
            let send = send.clone();
            assert!(pool.submit(move || {
                send.send(()).unwrap();
                gate.wait();
            }));
        }
        for _ in 0..2 {
            receive.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        for _ in 0..8 {
            let send = send.clone();
            assert!(pool.submit(move || send.send(()).unwrap()));
        }
        assert!(!pool.submit(|| {}));
        gate.wait();
        for _ in 0..8 {
            receive.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert!(pool.submit(|| {}));
    }
}
