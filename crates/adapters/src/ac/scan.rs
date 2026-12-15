use super::cache::{Cache, Pending};
use super::ContentRoot;
use cm_domain::content::{ContentIndex, Problem};
use cm_domain::Locations;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperationId(u64);

#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub id: OperationId,
    pub steps: usize,
    pub elapsed: Duration,
}

#[derive(Debug)]
pub enum Outcome {
    Completed {
        index: Arc<ContentIndex>,
        persisted: bool,
        scan_time: Duration,
    },
    Cancelled,
    Superseded,
    Failed(Problem),
}

#[derive(Debug)]
pub enum Event {
    Cached {
        id: OperationId,
        index: Arc<ContentIndex>,
        elapsed: Duration,
    },
    Finished {
        id: OperationId,
        outcome: Outcome,
        elapsed: Duration,
    },
}

pub struct Operation {
    pub id: OperationId,
    pub progress: Receiver<Progress>,
    pub events: Receiver<Event>,
}

struct Job {
    id: OperationId,
    started: Instant,
    warm: bool,
    progress: SyncSender<Progress>,
    events: SyncSender<Event>,
}

impl Job {
    fn finish(self, outcome: Outcome) {
        let _ = self.events.try_send(Event::Finished {
            id: self.id,
            outcome,
            elapsed: self.started.elapsed(),
        });
    }
}

#[derive(Default)]
struct State {
    pending: Option<Job>,
    running: Option<OperationId>,
    stopped: Option<Outcome>,
    completed: Option<Arc<ContentIndex>>,
    shutdown: bool,
}

impl State {
    fn stop(&mut self, outcome: Outcome) {
        if let Some(job) = self.pending.take() {
            job.finish(outcome);
        } else if self.running.is_some() && self.stopped.is_none() {
            self.stopped = Some(outcome);
        }
    }
}

#[derive(Default)]
struct Queue {
    state: Mutex<State>,
    ready: Condvar,
}

impl Queue {
    fn next(&self) -> Option<Job> {
        let mut state = self.state.lock().unwrap();
        while state.pending.is_none() && !state.shutdown {
            state = self.ready.wait(state).unwrap();
        }
        let job = state.pending.take()?;
        state.running = Some(job.id);
        Some(job)
    }

    fn finish(&self, job: Job, result: Result<Scanned, Problem>) {
        let mut state = self.state.lock().unwrap();
        state.running = None;
        if let Some(reason) = state.stopped.take() {
            drop(state);
            drop(result);
            job.finish(reason);
            return;
        }
        match result {
            Ok(scan) => {
                let persisted = scan.pending.is_some_and(Pending::publish);
                let old = state.completed.replace(scan.index.clone());
                drop(state);
                job.finish(Outcome::Completed {
                    index: scan.index,
                    persisted,
                    scan_time: scan.time,
                });
                drop(old);
            }
            Err(problem) => job.finish(Outcome::Failed(problem)),
        }
    }
}

pub struct Scanner {
    queue: Arc<Queue>,
    worker: Option<JoinHandle<()>>,
}

impl Scanner {
    pub fn new(content: PathBuf, locations: &Locations) -> io::Result<Self> {
        let cache = locations.cache.clone();
        let mut last = None;
        Self::spawn(move |queue, job| scan(queue, job, &content, &cache, &mut last))
    }

    fn spawn(
        mut run: impl FnMut(&Queue, &Job) -> Result<Scanned, Problem> + Send + 'static,
    ) -> io::Result<Self> {
        let queue = Arc::new(Queue::default());
        let worker_queue = queue.clone();
        let worker = thread::Builder::new()
            .name("content-index".into())
            .spawn(move || {
                while let Some(job) = worker_queue.next() {
                    let result = run(&worker_queue, &job);
                    worker_queue.finish(job, result);
                }
            })?;
        Ok(Self {
            queue,
            worker: Some(worker),
        })
    }

    pub fn startup(&self) -> Operation {
        self.submit(true)
    }

    pub fn rescan(&self) -> Operation {
        self.submit(false)
    }

    pub fn completed(&self) -> Option<Arc<ContentIndex>> {
        self.queue.state.lock().unwrap().completed.clone()
    }

    pub fn cancel(&self, id: OperationId) -> bool {
        let mut state = self.queue.state.lock().unwrap();
        let pending = state.pending.as_ref().map(|job| job.id);
        if pending == Some(id) || (state.running == Some(id) && state.stopped.is_none()) {
            state.stop(Outcome::Cancelled);
            return true;
        }
        false
    }

    fn submit(&self, warm: bool) -> Operation {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = OperationId(NEXT.fetch_add(1, Ordering::Relaxed));
        let (updates, progress) = mpsc::sync_channel(1);
        let (results, events) = mpsc::sync_channel(2);
        let mut state = self.queue.state.lock().unwrap();
        state.stop(Outcome::Superseded);
        state.pending = Some(Job {
            id,
            started: Instant::now(),
            warm,
            progress: updates,
            events: results,
        });
        self.queue.ready.notify_one();
        Operation {
            id,
            progress,
            events,
        }
    }
}

impl Drop for Scanner {
    fn drop(&mut self) {
        {
            let mut state = self.queue.state.lock().unwrap();
            state.stop(Outcome::Cancelled);
            state.shutdown = true;
            self.queue.ready.notify_one();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Scanned {
    index: Arc<ContentIndex>,
    pending: Option<Pending>,
    time: Duration,
}

fn scan(
    queue: &Queue,
    job: &Job,
    content: &Path,
    base: &Path,
    last: &mut Option<Instant>,
) -> Result<Scanned, Problem> {
    let root = ContentRoot::open(content)?;
    let cache = Cache::open(base, content, &root);
    if job.warm {
        if let Some(index) = cache.as_ref().and_then(Cache::load) {
            let state = queue.state.lock().unwrap();
            if state.stopped.is_none() {
                let _ = job.events.try_send(Event::Cached {
                    id: job.id,
                    index: Arc::new(index),
                    elapsed: job.started.elapsed(),
                });
            }
        }
    }
    let start = Instant::now();
    let mut steps = 0;
    let (index, complete) = root.traverse(&mut || {
        let state = queue.state.lock().unwrap();
        if state.stopped.is_some() {
            return false;
        }
        steps += 1;
        if last.is_none_or(|time| time.elapsed() >= Duration::from_millis(100)) {
            let progress = Progress {
                id: job.id,
                steps,
                elapsed: job.started.elapsed(),
            };
            if job.progress.try_send(progress).is_ok() {
                *last = Some(Instant::now());
            }
        }
        true
    });
    let time = start.elapsed();
    if !complete || queue.state.lock().unwrap().stopped.is_some() {
        return Err(Problem::Inaccessible);
    }
    let pending = cache.and_then(|cache| cache.stage(&index));
    if root.identity()? != ContentRoot::open(content)?.identity()? {
        return Err(Problem::UnsafePath);
    }
    Ok(Scanned {
        index: Arc::new(index),
        pending,
        time,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn restarts_reuse_one_worker_and_skip_displaced_jobs() {
        let (started, observed) = mpsc::channel();
        let (resume, gate) = mpsc::channel();
        let scanner = Scanner::spawn(move |_, job| {
            started.send((job.id, thread::current().id())).unwrap();
            gate.recv_timeout(Duration::from_secs(5)).unwrap();
            Err(Problem::Missing)
        })
        .unwrap();
        let first = scanner.rescan();
        let (id, worker) = observed.recv().unwrap();
        assert_eq!(id, first.id);
        let mut latest = scanner.rescan();
        for _ in 0..100 {
            latest = scanner.rescan();
        }
        assert!(observed.try_recv().is_err());
        resume.send(()).unwrap();
        assert_eq!(observed.recv().unwrap(), (latest.id, worker));
        resume.send(()).unwrap();
        assert!(matches!(
            first.events.recv(),
            Ok(Event::Finished {
                outcome: Outcome::Superseded,
                ..
            })
        ));
    }

    #[test]
    fn stopped_jobs_cannot_publish_after_staging() {
        let base = std::env::temp_dir().join(format!("cm-staging-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let content = base.join("content");
        let cache = base.join("content-manager-linux");
        fs::create_dir_all(content.join("cars")).unwrap();
        fs::create_dir_all(content.join("tracks")).unwrap();
        let scanner = Scanner {
            queue: Arc::default(),
            worker: None,
        };
        let queue = &scanner.queue;
        let mut last = None;
        let initial = scanner.startup();
        let job = queue.next().unwrap();
        let result = scan(queue, &job, &content, &cache, &mut last);
        queue.finish(job, result);
        let original = scanner.completed().unwrap();
        let mut entries = fs::read_dir(&cache).unwrap();
        let file = entries.next().unwrap().unwrap().path();
        let bytes = fs::read(&file).unwrap();
        fs::create_dir(content.join("cars/new")).unwrap();

        for cancel in [false, true] {
            let current = scanner.rescan();
            let job = queue.next().unwrap();
            let result = scan(queue, &job, &content, &cache, &mut last).unwrap();
            assert!(result.pending.is_some());
            assert_ne!(result.index, original);
            assert!(!scanner.cancel(initial.id));
            if cancel {
                assert!(scanner.cancel(current.id));
            }
            let mut pending = scanner.rescan();
            for _ in 0..100 {
                let next = scanner.rescan();
                assert!(matches!(
                    pending.events.try_recv(),
                    Ok(Event::Finished {
                        outcome: Outcome::Superseded,
                        ..
                    })
                ));
                pending = next;
            }
            assert_eq!(queue.state.lock().unwrap().running, Some(current.id));
            queue.finish(job, Ok(result));
            let Event::Finished { outcome, .. } = current.events.try_recv().unwrap() else {
                panic!("expected terminal outcome");
            };
            assert!(matches!(
                (cancel, outcome),
                (true, Outcome::Cancelled) | (false, Outcome::Superseded)
            ));
            assert!(scanner.cancel(pending.id));
            assert_eq!(scanner.completed().unwrap(), original);
            assert_eq!(fs::read(&file).unwrap(), bytes);
            assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
        }
        fs::remove_dir_all(base).unwrap();
    }
}
