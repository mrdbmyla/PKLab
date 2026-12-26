pub mod ctr;
pub mod gb;
pub mod gba;
pub mod nds;
pub mod save_file;
mod state;

pub mod key {
    pub const A: u32 = 1;
    pub const B: u32 = 1 << 1;
    pub const SELECT: u32 = 1 << 2;
    pub const START: u32 = 1 << 3;
    pub const RIGHT: u32 = 1 << 4;
    pub const LEFT: u32 = 1 << 5;
    pub const UP: u32 = 1 << 6;
    pub const DOWN: u32 = 1 << 7;
    pub const R: u32 = 1 << 8;
    pub const L: u32 = 1 << 9;
    pub const X: u32 = 1 << 10;
    pub const Y: u32 = 1 << 11;
    pub const STICK_RIGHT: u32 = 1 << 16;
    pub const STICK_LEFT: u32 = 1 << 17;
    pub const STICK_UP: u32 = 1 << 18;
    pub const STICK_DOWN: u32 = 1 << 19;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    BadRom,
    BadSaveSize { expected: usize, got: usize },
    BadState(&'static str),
    SaveInUse,
    Storage(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::BadRom => write!(f, "unsupported ROM"),
            Error::BadSaveSize { expected, got } => {
                write!(f, "save has {got} bytes, expected {expected}")
            }
            Error::BadState(why) => write!(f, "invalid state: {why}"),
            Error::SaveInUse => write!(f, "this save is already in use"),
            Error::Storage(why) => write!(f, "the save could not be written: {why}"),
        }
    }
}

impl std::error::Error for Error {}

pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u32],
}

pub trait Emulator {
    fn run_frame(&mut self, keys: u32);
    fn skip_picture(&mut self) {}
    fn frame(&self) -> Frame<'_>;
    fn audio_rate(&self) -> u32;
    fn take_audio(&mut self, out: &mut Vec<i16>);
    fn read(&mut self, address: u32, out: &mut [u8]);
    fn write(&mut self, address: u32, data: &[u8]);
    fn save_data(&mut self) -> Option<Vec<u8>>;
    fn load_save_data(&mut self, data: &[u8]) -> Result<(), Error>;
    fn saves_at_once(&self) -> bool {
        false
    }
    fn save_state(&mut self) -> Result<Vec<u8>, Error>;
    fn load_state(&mut self, data: &[u8]) -> Result<(), Error>;
    fn set_touch(&mut self, _point: Option<(u16, u16)>) {}
    fn set_microphone(&mut self, _samples: &[i16]) {}
    fn set_circle_pad(&mut self, _x: i16, _y: i16) {}
    fn take_errors(&mut self) -> Vec<String> {
        Vec::new()
    }
}

fn drain(ring: &mut rgba_core::ring::RingI16, out: &mut Vec<i16>) {
    let start = out.len();
    out.resize(start + ring.len(), 0);
    let read = ring.read_into(&mut out[start..]);
    out.truncate(start + read);
}

fn copy_save(target: &mut [u8], data: &[u8]) -> Result<(), Error> {
    if data.len() < target.len() && !(data.len() >= 512 && data.len().is_power_of_two()) {
        return Err(Error::BadSaveSize {
            expected: target.len(),
            got: data.len(),
        });
    }
    let count = data.len().min(target.len());
    target[..count].copy_from_slice(&data[..count]);
    target[count..].fill(0xFF);
    Ok(())
}
