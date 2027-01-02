mod firmware;

use crate::{Emulator, Error, Frame};
use chrono::{Datelike, Local, NaiveDateTime, Timelike};
use dust_core::cpu::interpreter::Interpreter;
use dust_core::ds_slot::{rom::Contents, spi::flash::Flash as SaveChip};
use dust_core::emu::{input::Keys, Builder, Emu, RunOutput};
use dust_core::utils::{
    mem_prelude::{BoxedByteSlice, Bytes},
    PersistentReadSavestate, PersistentWriteSavestate, ReadSavestate, WriteSavestate,
};
use dust_core::{audio, rtc, spi::tsc, SaveContents, SaveReloadContents};
pub use dust_soft_3d::threaded::Scene;
use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub const SAVE_SIZE: usize = 0x8_0000;
pub const TOP_SCREEN: usize = 256 * 192;
const HEADER_SIZE: usize = 0x170;
const SECURE_AREA_SIZE: usize = 0x800;
const RAM_SIZE: u32 = 0x40_0000;
const AUDIO_RATE: u32 = 32_728;
const AUDIO_LIMIT: usize = AUDIO_RATE as usize * 4;
const AUDIO_CHUNK: u16 = 128;
const STATE_MAGIC: &[u8; 8] = b"PKLABNDS";
const STATE_VERSION: u32 = 2;
const STATE_HEADER: usize = 20;

pub type Clock = Box<dyn FnMut() -> NaiveDateTime>;

pub struct NintendoDs {
    core: Emu<Interpreter>,
    audio: Arc<Mutex<Vec<i16>>>,
    microphone: Arc<Mutex<Vec<i16>>>,
    scene: Arc<Mutex<Scene>>,
    drawing: Arc<AtomicBool>,
    eager: Arc<AtomicBool>,
    drew: bool,
    midway: bool,
    touch: Option<(u8, u8)>,
    lid_closed: bool,
    cartridge: u32,
    stopped: bool,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

fn word(data: &[u8], offset: usize) -> u32 {
    data.get(offset..offset + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

fn boxed(data: &[u8]) -> BoxedByteSlice {
    Box::<[u8]>::from(data).into()
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}

struct Cartridge {
    data: Arc<Vec<u8>>,
    secure_start: usize,
    secure_area: Vec<u8>,
}

impl Cartridge {
    fn new(data: Arc<Vec<u8>>) -> Result<Self, Error> {
        let used = word(&data, 0x80) as usize;
        if data.len() < 0x4000 || data.len() > 1 << 29 || used > data.len() {
            return Err(Error::BadRom);
        }
        let ram = 0x0200_0000..0x0240_0000u64;
        let work_ram = 0x037F_8000..0x0381_0000u64;
        for (part, areas) in [(0x20, &[&ram][..]), (0x30, &[&ram, &work_ram])] {
            let [offset, entry, target, size] =
                [0, 4, 8, 12].map(|field| u64::from(word(&data, part + field)));
            let end = target + size;
            let inside = areas.iter().any(|area| {
                target >= area.start && end <= area.end && (target..end).contains(&(entry & !1))
            });
            if !inside || offset < 0x200 || offset + size > data.len() as u64 {
                return Err(Error::BadRom);
            }
        }
        let secure_start = word(&data, 0x20) as usize;
        let secure_area = data
            .get(secure_start..secure_start + SECURE_AREA_SIZE)
            .ok_or(Error::BadRom)?
            .to_vec();
        Ok(Self {
            data,
            secure_start,
            secure_area,
        })
    }
}

impl Contents for Cartridge {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn len(&self) -> u64 {
        self.data.len().next_power_of_two() as u64
    }

    fn game_code(&self) -> u32 {
        word(&self.data, 12)
    }

    fn secure_area_mut(&mut self) -> Option<&mut [u8]> {
        Some(&mut self.secure_area)
    }

    fn dldi_area_mut(&mut self, _: u32, _: usize) -> Option<&mut [u8]> {
        None
    }

    fn read_header(&self, output: &mut Bytes<HEADER_SIZE>) {
        output.copy_from_slice(&self.data[..HEADER_SIZE]);
    }

    fn read_slice(&self, address: u32, output: &mut [u8]) {
        let start = (address as usize).min(self.data.len());
        let count = output.len().min(self.data.len() - start);
        output[..count].copy_from_slice(&self.data[start..start + count]);
        output[count..].fill(0);
        let secure_end = self.secure_start + self.secure_area.len();
        let from = start.max(self.secure_start);
        let to = (start + count).min(secure_end);
        if from < to {
            output[from - start..to - start].copy_from_slice(
                &self.secure_area[from - self.secure_start..to - self.secure_start],
            );
        }
    }
}

struct Speaker(Arc<Mutex<Vec<i16>>>);

impl audio::Backend for Speaker {
    fn handle_sample_chunk(&mut self, samples: &mut Vec<[audio::OutputSample; 2]>) {
        let mut out = lock(&self.0);
        out.extend(
            samples
                .drain(..)
                .flatten()
                .map(|sample| ((i32::from(sample) - 0x200) << 6) as i16),
        );
        let excess = out.len().saturating_sub(AUDIO_LIMIT);
        out.drain(..excess);
    }
}

struct Microphone(Arc<Mutex<Vec<i16>>>);

impl tsc::MicBackend for Microphone {
    fn start_frame(&mut self) {}

    fn read_frame_samples(&mut self, offset: usize, samples: &mut [i16]) {
        let input = lock(&self.0);
        for (i, sample) in samples.iter_mut().enumerate() {
            let position = (offset + i) * input.len() / tsc::MIC_SAMPLES_PER_FRAME;
            *sample = input.get(position).copied().unwrap_or(0);
        }
    }
}

struct SystemClock(Clock);

impl rtc::Backend for SystemClock {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn get_time(&mut self) -> rtc::Time {
        self.get_date_time().1
    }

    fn get_date_time(&mut self) -> (rtc::Date, rtc::Time) {
        let now = (self.0)();
        (
            rtc::Date {
                years_since_2000: (now.year() - 2000).clamp(0, 99) as u8,
                month: now.month() as u8,
                day: now.day() as u8,
                days_from_sunday: now.weekday().num_days_from_sunday() as u8,
            },
            rtc::Time {
                hour: now.hour() as u8,
                minute: now.minute() as u8,
                second: now.second() as u8,
            },
        )
    }

    fn set_date_time(&mut self, _: (rtc::Date, rtc::Time)) {}
}

impl NintendoDs {
    pub fn new(rom: Arc<Vec<u8>>) -> Result<Self, Error> {
        Self::with_clock(rom, Box::new(|| Local::now().naive_local()))
    }

    pub fn with_clock(rom: Arc<Vec<u8>>, clock: Clock) -> Result<Self, Error> {
        let cartridge = Cartridge::new(rom)?;
        let id = crc32(&cartridge.data[..HEADER_SIZE]);
        let infrared = cartridge.data[12] == b'I';
        let chip = SaveChip::new(SaveContents::New(SAVE_SIZE), [0; 20], infrared)
            .map_err(|_| Error::BadRom)?;
        let audio = Arc::new(Mutex::new(Vec::new()));
        let microphone = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = dust_soft_3d::threaded::init();
        let (scene, eager) = (rx.scene(), rx.eager());
        let drawing = Arc::new(AtomicBool::new(true));
        let mut builder = Builder::new(
            firmware::generate().ok_or(Error::BadRom)?,
            Some(Box::new(cartridge)),
            chip.into(),
            Box::new(Speaker(Arc::clone(&audio))),
            Some(Box::new(Microphone(Arc::clone(&microphone)))),
            Box::new(SystemClock(clock)),
            Box::new(dust_soft_2d::sync::Renderer::new(
                Box::new(rx),
                Arc::clone(&drawing),
            )),
            Box::new(tx),
            None,
        );
        builder.audio_sample_chunk_size = AUDIO_CHUNK;
        let core = catch_unwind(AssertUnwindSafe(|| builder.build(Interpreter)))
            .ok()
            .and_then(Result::ok)
            .ok_or(Error::BadRom)?;
        Ok(Self {
            core,
            audio,
            microphone,
            scene,
            drawing,
            eager,
            drew: true,
            midway: false,
            touch: None,
            lid_closed: false,
            cartridge: id,
            stopped: false,
        })
    }

    pub fn stand_for(&mut self, header: &[u8]) {
        if let Some(header) = header.get(..HEADER_SIZE) {
            self.cartridge = crc32(header);
        }
    }

    pub fn has_infrared(&self) -> bool {
        matches!(&self.core.ds_slot.spi, dust_core::ds_slot::spi::Spi::Flash(chip) if chip.has_ir())
    }

    pub fn scene(&self) -> MutexGuard<'_, Scene> {
        lock(&self.scene)
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    pub fn is_sleeping(&self) -> bool {
        self.core.arm7.irqs.sleeping()
    }

    pub fn is_resting(&self) -> bool {
        self.core.arm9.irqs.halted()
    }

    pub fn rest(&mut self) -> bool {
        if self.stopped || self.is_resting() {
            return !self.stopped;
        }
        let output = catch_unwind(AssertUnwindSafe(|| self.core.run_to_rest()));
        self.midway = matches!(output, Ok(RunOutput::Rested));
        self.stopped = !self.midway && !matches!(output, Ok(RunOutput::FrameFinished));
        self.midway
    }

    pub fn set_lid_closed(&mut self, closed: bool) {
        self.lid_closed = closed;
    }

    fn restore(&mut self, state: &[u8]) -> bool {
        catch_unwind(AssertUnwindSafe(|| {
            PersistentReadSavestate::new(state)
                .is_ok_and(|mut state| state.load_into(&mut self.core).is_ok())
        }))
        .unwrap_or(false)
    }

    fn snapshot(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let Ok(()) = PersistentWriteSavestate::new(&mut out).store(&mut self.core);
        out
    }
}

fn ram_offset(address: u32) -> Option<usize> {
    (address >> 24 == 2).then_some((address & (RAM_SIZE - 1)) as usize)
}

impl Emulator for NintendoDs {
    fn run_frame(&mut self, keys: u32) {
        if self.stopped {
            return;
        }
        let pressed = Keys::from_bits_truncate(keys & 0x3FF | (keys >> 10 & 3) << 16);
        let buttons = Keys::all().difference(Keys::DEBUG);
        self.core.release_keys(buttons.difference(pressed));
        self.core.press_keys(pressed);
        self.core.set_lid_closed(self.lid_closed);
        match self.touch {
            Some((x, y)) => self
                .core
                .set_touch_pos([u16::from(x) * 16, u16::from(y) * 16]),
            None if self.core.spi.tsc.pen_down() => self.core.end_touch(),
            None => {}
        }
        if !std::mem::take(&mut self.midway) {
            lock(&self.scene).lines = 0;
        }
        let draws = self.drawing.load(Ordering::Relaxed);
        self.eager.store(draws && self.drew, Ordering::Relaxed);
        self.drew = draws;
        let output = catch_unwind(AssertUnwindSafe(|| self.core.run()));
        self.stopped = !matches!(output, Ok(RunOutput::FrameFinished));
        self.drawing.store(true, Ordering::Relaxed);
    }

    fn skip_picture(&mut self) {
        self.drawing.store(false, Ordering::Relaxed);
    }

    fn frame(&self) -> Frame<'_> {
        Frame {
            width: 256,
            height: 384,
            pixels: self.core.gpu.renderer_2d().framebuffer().as_flattened(),
        }
    }

    fn audio_rate(&self) -> u32 {
        AUDIO_RATE
    }

    fn take_audio(&mut self, out: &mut Vec<i16>) {
        out.append(&mut lock(&self.audio));
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        let mut address = address;
        let mut rest = out;
        while !rest.is_empty() {
            let left = (RAM_SIZE - address % RAM_SIZE) as usize;
            let (part, next) = rest.split_at_mut(left.min(rest.len()));
            match ram_offset(address) {
                Some(offset) => self.core.main_mem().read_slice(offset, part),
                None => part.fill(0),
            }
            address = address.wrapping_add(part.len() as u32);
            rest = next;
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        for (i, byte) in data.iter().enumerate() {
            if let Some(offset) = ram_offset(address.wrapping_add(i as u32)) {
                self.core.main_mem().write(offset, *byte);
            }
        }
    }

    fn save_data(&mut self) -> Option<Vec<u8>> {
        Some(self.core.ds_slot.spi.contents().to_vec())
    }

    fn load_save_data(&mut self, data: &[u8]) -> Result<(), Error> {
        if data.len() != SAVE_SIZE {
            return Err(Error::BadSaveSize {
                expected: SAVE_SIZE,
                got: data.len(),
            });
        }
        self.core
            .ds_slot
            .spi
            .reload_contents(SaveReloadContents::Existing(boxed(data)));
        Ok(())
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        if self.stopped {
            return Err(Error::BadState("the console is stopped"));
        }
        let body = self.snapshot();
        let mut out = Vec::with_capacity(STATE_HEADER + body.len());
        out.extend(STATE_MAGIC);
        out.extend(STATE_VERSION.to_le_bytes());
        out.extend(self.cartridge.to_le_bytes());
        out.extend(crc32(&body).to_le_bytes());
        out.extend(body);
        Ok(out)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), Error> {
        let (header, body) = data
            .split_at_checked(STATE_HEADER)
            .filter(|(header, _)| header.starts_with(STATE_MAGIC))
            .ok_or(Error::BadState("not a Nintendo DS state"))?;
        if word(header, 8) != STATE_VERSION {
            return Err(Error::BadState("unknown state version"));
        }
        if word(header, 12) != self.cartridge {
            return Err(Error::BadState("state of another game"));
        }
        if word(header, 16) != crc32(body) {
            return Err(Error::BadState("damaged state"));
        }
        let before = self.snapshot();
        if !self.restore(body) {
            self.stopped |= !self.restore(&before);
            return Err(Error::BadState("unreadable state"));
        }
        self.stopped = false;
        lock(&self.audio).clear();
        Ok(())
    }

    fn set_touch(&mut self, point: Option<(u16, u16)>) {
        self.touch = point.map(|(x, y)| (x.min(255) as u8, y.min(191) as u8));
    }

    fn set_microphone(&mut self, samples: &[i16]) {
        let mut input = lock(&self.microphone);
        input.clear();
        input.extend_from_slice(samples);
    }
}
