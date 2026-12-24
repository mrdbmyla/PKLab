use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

pub type NameOf<'a> = &'a dyn Fn(u16) -> String;
pub type SharedBundle = Arc<Mutex<Map<String, Value>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub species: u16,
    pub min_level: u8,
    pub max_level: u8,
}

pub fn rows(slots: &[Slot], rates: &[u8], names: NameOf) -> Value {
    let rows = slots.iter().zip(rates).map(|(slot, rate)| {
        json!({"species": slot.species, "name": names(slot.species),
               "minLevel": slot.min_level, "maxLevel": slot.max_level, "rate": rate})
    });
    rows.collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    path: String,
    modified: SystemTime,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Self> {
        Some(Self {
            path: crate::paths::normal_case(&path.to_string_lossy()),
            modified: path.metadata().ok()?.modified().ok()?,
        })
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Queue {
    wanted: Option<Job>,
    running: bool,
}

#[derive(Clone, Default)]
pub struct Worker(Arc<Mutex<Queue>>);

impl Worker {
    pub fn later(&self, job: Job) {
        {
            let mut queue = locked(&self.0);
            queue.wanted = Some(job);
            if queue.running {
                return;
            }
            queue.running = true;
        }
        let worker = self.clone();
        let thread = std::thread::Builder::new().name("pklab-map".into());
        if thread.spawn(move || worker.run()).is_err() {
            locked(&self.0).running = false;
        }
    }

    fn run(&self) {
        loop {
            let job = {
                let mut queue = locked(&self.0);
                let job = queue.wanted.take();
                queue.running = job.is_some();
                job
            };
            match job {
                Some(job) => job(),
                None => return,
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawn {
    pub image: String,
    pub width: u32,
    pub height: u32,
}

pub fn fill(
    bundle: Map<String, Value>,
    cached: impl FnOnce() -> bool,
    draw: impl FnOnce() -> Result<Drawn, String> + Send + 'static,
    failed: impl FnOnce(String) + Send + 'static,
    worker: Option<&Worker>,
) -> SharedBundle {
    let bundle = Arc::new(Mutex::new(bundle));
    let target = Arc::clone(&bundle);
    let run = move || match draw() {
        Ok(drawn) => {
            let mut target = locked(&target);
            target.insert("image".into(), drawn.image.into());
            target.insert("width".into(), drawn.width.into());
            target.insert("height".into(), drawn.height.into());
        }
        Err(error) => failed(error),
    };
    match worker.filter(|_| !cached()) {
        None => run(),
        Some(worker) => {
            locked(&bundle).insert("pending".into(), true.into());
            let target = Arc::clone(&bundle);
            worker.later(Box::new(move || {
                run();
                locked(&target).shift_remove("pending");
            }));
        }
    }
    bundle
}
