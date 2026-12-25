use pklab_live::nds::{MainRam, BASE, SIZE};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const CHUNK: usize = 0x800;

pub trait Machine {
    fn read(&mut self, at: u32, len: usize) -> Option<Vec<u8>>;
    fn write(&mut self, at: u32, data: &[u8]) -> bool;
    fn layout(&mut self) -> Option<String> {
        None
    }
    fn in_battle(&mut self) -> bool {
        false
    }
}

pub struct Ram<'a> {
    pub ram: &'a mut dyn MainRam,
    pub in_battle: bool,
}

impl Machine for Ram<'_> {
    fn read(&mut self, at: u32, len: usize) -> Option<Vec<u8>> {
        let start = at.checked_sub(BASE)? as usize;
        let end = start.checked_add(len).filter(|end| *end <= SIZE)?;
        self.ram.bytes().get(start..end).map(<[u8]>::to_vec)
    }

    fn write(&mut self, at: u32, data: &[u8]) -> bool {
        let fits = self.read(at, data.len()).is_some();
        if fits {
            self.ram.write((at - BASE) as usize, data);
        }
        fits
    }

    fn in_battle(&mut self) -> bool {
        self.in_battle
    }
}

pub struct Bridge<'a>(pub &'a mut dyn FnMut(&str) -> Option<String>);

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let pairs = digits.chunks(2);
    pairs
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Machine for Bridge<'_> {
    fn read(&mut self, at: u32, len: usize) -> Option<Vec<u8>> {
        let mut found = Vec::with_capacity(len);
        while found.len() < len {
            let size = CHUNK.min(len - found.len());
            let start = at.checked_add(found.len() as u32)?;
            let part = (self.0)(&format!("peek:{start:x}:{size:x}"))?;
            found.extend(unhex(&part).filter(|_| part.len() == 2 * size)?);
        }
        Some(found)
    }

    fn write(&mut self, at: u32, data: &[u8]) -> bool {
        self.read(at, data.len()).is_some_and(|before| {
            (self.0)(&format!("swap:{at:x}:{}:{}", hex(&before), hex(data))).is_some()
        })
    }

    fn layout(&mut self) -> Option<String> {
        (self.0)("livelayout")
    }
}

type Job = Arc<Mutex<Option<Visit>>>;

pub type Visit = Box<dyn FnOnce(&mut dyn Machine) + Send>;

#[derive(Clone)]
pub struct Door {
    send: Arc<dyn Fn(Visit) -> bool + Send + Sync>,
    patience: Duration,
}

pub struct Desk(Receiver<Visit>);

pub fn door(patience: Duration) -> (Door, Desk) {
    let (jobs, desk) = channel();
    let door = Door::over(patience, move |visit| jobs.send(visit).is_ok());
    (door, Desk(desk))
}

fn claim(job: &Job) -> Option<Visit> {
    job.lock().unwrap_or_else(PoisonError::into_inner).take()
}

fn work<T: Send + 'static>(
    action: impl FnOnce(&mut dyn Machine) -> T + Send + 'static,
    answer: SyncSender<T>,
) -> Job {
    let work: Visit = Box::new(move |machine| {
        let _ = answer.send(action(machine));
    });
    Arc::new(Mutex::new(Some(work)))
}

impl Door {
    pub fn over(patience: Duration, send: impl Fn(Visit) -> bool + Send + Sync + 'static) -> Self {
        Self {
            send: Arc::new(send),
            patience,
        }
    }

    pub fn run<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut dyn Machine) -> T + Send + 'static,
    ) -> Option<T> {
        let (answer, wait) = sync_channel(1);
        let job = work(action, answer);
        let waiting = job.clone();
        let visit: Visit = Box::new(move |machine| {
            if let Some(work) = claim(&waiting) {
                work(machine);
            }
        });
        if !(self.send)(visit) {
            return None;
        }
        match wait.recv_timeout(self.patience) {
            Ok(found) => Some(found),
            Err(RecvTimeoutError::Timeout) if claim(&job).is_none() => wait.recv().ok(),
            Err(_) => None,
        }
    }
}

impl Desk {
    pub fn serve(&self, machine: &mut dyn Machine) {
        self.0.try_iter().for_each(|visit| visit(machine));
    }
}
