pub mod graphics;
pub mod native;

use crate::{Emulator, Error, Frame};
use chrono::{Local, NaiveDate, NaiveDateTime};
use pklab_save::file::Pending;
use std::fs::{copy, create_dir_all, read, read_dir, remove_dir_all, File, OpenOptions};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use zakuro_common::Screen;
use zakuro_core::microphone::Microphone;
use zakuro_core::services::hid::{InputState, PadState};
use zakuro_core::services::host_archive::{self, FormatInfo, HostArchive};
use zakuro_core::{host, loader, Config, FrameOutcome, System};

pub const WIDTH: usize = 400;
pub const TOP_HEIGHT: usize = 240;
pub const BOTTOM_LEFT: usize = 40;
pub const BOTTOM_WIDTH: usize = 320;
pub const FRENCH: u8 = 2;
const HEIGHT: usize = TOP_HEIGHT * 2;
const KEYS: u32 = 0xFFF;
const PAD_EDGE: f32 = 0.27;
const FRAME_RATE: f64 = 59.83;
const GPU_TRIES: u32 = 5;
const GPU_WAIT: u32 = 120;
const AUDIO_LIMIT: usize = 32_728 * 4;
const SAVE_LIMIT: usize = 16 << 20;
const CLOCK_SLACK: u64 = 2_000;
const STATE_MAGIC: &[u8; 8] = b"PKLAB3DS";
const STATE_VERSION: u32 = 1;
const STATE_HEADER: usize = 24;
const OUTSIDE: [&str; 2] = ["extdata", "nand"];

pub struct Options {
    pub data_dir: PathBuf,
    pub language: u8,
    pub username: String,
    pub gpu: bool,
    pub jit: bool,
    pub clock: Option<NaiveDateTime>,
}

impl Options {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            language: FRENCH,
            username: "PKLab".into(),
            gpu: true,
            jit: true,
            clock: None,
        }
    }
}

pub struct Nintendo3Ds {
    system: System,
    _in_use: File,
    pixels: Vec<u32>,
    audio: Vec<i16>,
    pad: (f32, f32),
    touch: Option<(u16, u16)>,
    microphone: Arc<Mutex<Vec<i16>>>,
    follows_host: bool,
    pictures: bool,
    stopped: bool,
    wants_gpu: bool,
    gpu_tries: u32,
    frames_without_gpu: u32,
}

struct FrameSound {
    samples: Arc<Mutex<Vec<i16>>>,
    position: f64,
}

impl Microphone for FrameSound {
    fn sampling(&mut self, _on: bool) {}

    fn read(&mut self, rate: f64, out: &mut [f32]) {
        let samples = lock(&self.samples);
        for heard in out {
            let at = (self.position * samples.len() as f64) as usize;
            *heard = samples.get(at).map_or(0.0, |&s| f32::from(s) / 32_768.0);
            self.position = (self.position + FRAME_RATE / rate.max(1.0)).fract();
        }
    }
}

fn lock(samples: &Mutex<Vec<i16>>) -> MutexGuard<'_, Vec<i16>> {
    samples.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn use_fast_cores(on: bool) -> Option<usize> {
    host::fast_cores(on)
}

fn milliseconds(time: NaiveDateTime) -> u64 {
    let start = NaiveDate::from_ymd_opt(1900, 1, 1).and_then(|day| day.and_hms_opt(0, 0, 0));
    start.map_or(0, |start| (time - start).num_milliseconds().max(0) as u64)
}

fn now() -> u64 {
    milliseconds(Local::now().naive_local())
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}

fn field<const N: usize>(data: &[u8], offset: usize) -> [u8; N] {
    data.get(offset..offset + N)
        .and_then(|bytes| bytes.try_into().ok())
        .unwrap_or([0; N])
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    create_dir_all(to)?;
    for entry in read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn add_files(from: &Path, to: &Path, wanted: &dyn Fn(&Path, &Path) -> bool) -> std::io::Result<()> {
    create_dir_all(to)?;
    for entry in read_dir(from)? {
        let entry = entry?;
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            add_files(&from, &to, wanted)?;
        } else if wanted(&from, &to) {
            Pending::write(&to, &read(&from)?)?.replace(&to)?;
        }
    }
    Ok(())
}

pub fn bring_back(from: &Path, to: &Path) -> std::io::Result<()> {
    let differs = |from: &Path, to: &Path| read(from).ok() != read(to).ok();
    let folders = OUTSIDE.iter().filter(|name| from.join(name).is_dir());
    let mut folders = folders.map(|name| (from.join(name), to.join(name)));
    folders.try_for_each(|(from, to)| add_files(&from, &to, &differs))
}

pub fn take_extra(card: &Path, user: &Path) -> std::io::Result<()> {
    let from = card.join("extdata").join("00000000");
    if !from.is_dir() {
        return Ok(());
    }
    let changed = |path: &Path| path.metadata()?.modified();
    for entry in read_dir(from)? {
        let entry = entry?;
        let id = u32::from_str_radix(&entry.file_name().to_string_lossy(), 16);
        let files = entry.path().join("user");
        let Some(id) = id.ok().filter(|_| files.is_dir()) else {
            continue;
        };
        let folder = user.join("extdata").join(format!("{id:016X}"));
        let (format, mark) = (
            folder.with_extension("format"),
            folder.with_extension("azahar"),
        );
        let last = changed(&mark).ok();
        let is_new = |from: &Path, to: &Path| {
            !to.exists() && last.is_none_or(|last| changed(from).is_ok_and(|time| time > last))
        };
        add_files(&files, &folder, &is_new)?;
        let given = entry.path().join("metadata");
        if !format.exists() && given.is_file() {
            Pending::write(&format, &read(given)?)?.replace(&format)?;
        }
        Pending::write(&mark, &[])?.replace(&mark)?;
    }
    Ok(())
}

fn axis(value: i16) -> f32 {
    (f32::from(value) / f32::from(i16::MAX)).max(-1.0)
}

impl Nintendo3Ds {
    pub fn open(rom: &Path, options: Options) -> Result<Self, Error> {
        Self::open_as(rom, options, None)
    }

    fn open_as(rom: &Path, options: Options, expected: Option<u64>) -> Result<Self, Error> {
        let data_dir = std::path::absolute(&options.data_dir)
            .map_err(|error| Error::Storage(error.to_string()))?;
        let title = catch_unwind(|| zakuro_fs::Title::load(rom))
            .ok()
            .and_then(Result::ok)
            .filter(|title| expected.is_none_or(|id| id == title.program_id()))
            .ok_or(Error::BadRom)?;
        let in_use = claim(&data_dir, title.program_id())?;
        drop(title);
        let usable = !options.gpu || graphics::survived();
        let config = Config {
            language: options.language,
            hardware_renderer: options.gpu && usable,
            jit: options.jit,
            clock: Some(options.clock.map_or_else(now, milliseconds)),
            data_dir: Some(data_dir),
            code_patch: patch_beside(rom),
            username: options.username,
            ..Config::default()
        };
        let mut system = catch_unwind(AssertUnwindSafe(|| loader::load(rom, config)))
            .ok()
            .and_then(Result::ok)
            .ok_or(Error::BadRom)?;
        let microphone = Arc::new(Mutex::new(Vec::new()));
        system.microphone = Some(Box::new(FrameSound {
            samples: Arc::clone(&microphone),
            position: 0.0,
        }));
        if options.gpu && !system.gpu.draws_on_gpu() {
            let slow = if usable {
                "no graphics card with Vulkan was found, the game will be very slow"
            } else {
                "Vulkan crashed or hung when tried on this graphics card, the game will be very slow"
            };
            system.host_errors.push(slow.into());
        }
        Ok(Self {
            wants_gpu: system.gpu.draws_on_gpu(),
            gpu_tries: GPU_TRIES,
            frames_without_gpu: 0,
            system,
            _in_use: in_use,
            pixels: vec![0; WIDTH * HEIGHT],
            audio: Vec::new(),
            pad: (0.0, 0.0),
            touch: None,
            microphone,
            follows_host: options.clock.is_none(),
            pictures: true,
            stopped: false,
        })
    }

    pub fn title_id(&self) -> u64 {
        self.system.kernel.program_id
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    pub fn draws_on_gpu(&self) -> bool {
        self.system.gpu.draws_on_gpu()
    }

    pub fn has_jit(&self) -> bool {
        self.system.jit.is_some()
    }

    pub fn cycles(&self) -> u64 {
        self.system.cpu.cycles
    }

    pub fn registers(&self) -> [u32; 16] {
        self.system.cpu.regs
    }

    pub fn clock(&self) -> u64 {
        self.system.clock()
    }

    pub fn regions(&self) -> Vec<(u32, u32)> {
        let mappings = self.system.memory.mappings();
        mappings.map(|area| (area.base, area.size)).collect()
    }

    pub fn set_pictures(&mut self, on: bool) {
        self.pictures = on;
    }

    pub fn is_mapped(&self, address: u32, size: usize) -> bool {
        let size = u32::try_from(size).unwrap_or(u32::MAX);
        self.system.memory.is_mapped(address, size)
    }

    pub fn save_format(&self) -> Option<[u8; 16]> {
        self.save().format_info().map(FormatInfo::encode)
    }

    pub fn set_save_format(&mut self, format: [u8; 16]) -> Result<(), Error> {
        let save = self.save();
        match FormatInfo::decode(&format).filter(|_| !save.exists()) {
            Some(info) => save.format(info).map_err(|_| self.storage()),
            None => Ok(()),
        }
    }

    pub fn forget_save(&mut self) -> Result<(), Error> {
        let save = self.save();
        if !save.exists() {
            return Ok(());
        }
        save.delete().map_err(|_| self.storage())
    }

    pub fn wipe_save(&mut self) -> Result<(), Error> {
        self.save().wipe().map_err(|_| self.storage())
    }

    pub fn outside(&self) -> &Path {
        &self.system.services.fs.user_dir
    }

    pub fn copy_outside(&mut self, from: &Path) -> Result<(), Error> {
        let to = self.outside();
        let done = OUTSIDE.iter().try_for_each(|name| {
            let (from, to) = (from.join(name), to.join(name));
            if to.exists() {
                remove_dir_all(&to)?;
            }
            if from.is_dir() {
                copy_folder(&from, &to)?;
            }
            Ok(())
        });
        done.map_err(|error: std::io::Error| Error::Storage(error.to_string()))
    }

    fn storage(&mut self) -> Error {
        self.system.note_host_errors();
        Error::Storage(self.system.host_errors.join("; "))
    }

    fn save(&self) -> HostArchive {
        HostArchive::save_data(&self.system.services.fs.user_dir, self.title_id())
    }

    fn draw(&mut self) {
        for (screen, top, left) in [
            (Screen::Top, 0, 0),
            (Screen::Bottom, TOP_HEIGHT, BOTTOM_LEFT),
        ] {
            let (picture, width, _) = self.system.read_screen_scaled(screen);
            let lines = picture.chunks_exact(width.max(1) as usize * 4);
            for (line, target) in lines.zip(self.pixels[top * WIDTH..].as_chunks_mut::<WIDTH>().0) {
                for (pixel, out) in line.as_chunks().0.iter().zip(&mut target[left..]) {
                    *out = u32::from_le_bytes(*pixel);
                }
            }
        }
    }

    fn recover_gpu(&mut self) {
        if !self.wants_gpu || self.system.gpu.draws_on_gpu() {
            return;
        }
        if self.frames_without_gpu == 0 {
            let lost = "the graphics card stopped, its driver may have restarted";
            self.system.host_errors.push(lost.into());
        }
        if self.gpu_tries > 0 && self.frames_without_gpu.is_multiple_of(GPU_WAIT) {
            self.gpu_tries -= 1;
            let title = Some(self.title_id());
            if self
                .system
                .gpu
                .enable_hardware_renderer(1, None, title)
                .is_ok()
            {
                self.frames_without_gpu = 0;
                return;
            }
        }
        self.frames_without_gpu += 1;
    }

    fn follow_clock(&mut self) {
        if self.follows_host {
            let now = now();
            if self.system.clock() + CLOCK_SLACK < now {
                self.system.set_clock(now);
            }
        }
    }

    fn replace_save(&mut self, data: &[u8]) -> Result<(), Error> {
        let save = self.save();
        let info = save.format_info().unwrap_or(FormatInfo {
            duplicate_data: true,
            ..FormatInfo::default()
        });
        let done = save
            .keep_copy()
            .and_then(|()| {
                if save.exists() {
                    Ok(())
                } else {
                    save.format(info)
                }
            })
            .and_then(|()| save.open_file("/main", true))
            .and_then(|main| {
                host_archive::set_size(&main, data.len() as u64)?;
                let written = host_archive::write_at(&main, 0, data);
                if written == data.len() {
                    save.commit()
                } else {
                    save.discard();
                    Err(zakuro_common::result::errors::FS_NOT_IMPLEMENTED)
                }
            });
        self.system.note_host_errors();
        done.map_err(|_| self.storage())
    }
}

fn patch_beside(rom: &Path) -> Option<PathBuf> {
    let mut folder = rom.as_os_str().to_owned();
    folder.push(".exefsdir");
    Some(PathBuf::from(folder).join("code.ips")).filter(|patch| patch.is_file())
}

fn claim(data_dir: &Path, title: u64) -> Result<File, Error> {
    let folder = data_dir.join("user");
    let path = folder.join(format!("{title:016X}.lock"));
    let file = create_dir_all(&folder)
        .and_then(|()| {
            OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
        })
        .map_err(|error| Error::Storage(format!("{}: {error}", path.display())))?;
    file.try_lock().map_err(|_| Error::SaveInUse)?;
    Ok(file)
}

impl Emulator for Nintendo3Ds {
    fn run_frame(&mut self, keys: u32) {
        if self.stopped {
            return;
        }
        let (x, y) = self.pad;
        let mut buttons = PadState::from_bits_truncate(keys & KEYS);
        buttons.set(PadState::CIRCLE_RIGHT, x > PAD_EDGE);
        buttons.set(PadState::CIRCLE_LEFT, x < -PAD_EDGE);
        buttons.set(PadState::CIRCLE_UP, y > PAD_EDGE);
        buttons.set(PadState::CIRCLE_DOWN, y < -PAD_EDGE);
        self.follow_clock();
        self.system.set_input(InputState {
            buttons,
            circle_x: x,
            circle_y: y,
            touch: self.touch,
            ..InputState::default()
        });
        let ran = catch_unwind(AssertUnwindSafe(|| {
            let outcome = self.system.run_frame();
            if self.pictures {
                self.draw();
            }
            self.recover_gpu();
            outcome
        }));
        self.stopped = !matches!(ran, Ok(FrameOutcome::Completed));
        self.audio
            .extend(self.system.take_audio().into_iter().flatten());
        let excess = self.audio.len().saturating_sub(AUDIO_LIMIT);
        self.audio.drain(..excess);
    }

    fn frame(&self) -> Frame<'_> {
        Frame {
            width: WIDTH as u32,
            height: HEIGHT as u32,
            pixels: &self.pixels,
        }
    }

    fn audio_rate(&self) -> u32 {
        zakuro_core::AUDIO_SAMPLE_RATE as u32
    }

    fn take_audio(&mut self, out: &mut Vec<i16>) {
        out.append(&mut self.audio);
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        self.system.memory.peek(address, out);
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        self.system.memory.poke(address, data);
    }

    fn save_data(&mut self) -> Option<Vec<u8>> {
        let main = self.save().committed_file("main");
        match std::fs::read(&main) {
            Ok(data) => Some(data),
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    let error = format!("{}: {error}", main.display());
                    self.system.host_errors.push(error);
                }
                None
            }
        }
    }

    fn saves_at_once(&self) -> bool {
        true
    }

    fn load_save_data(&mut self, data: &[u8]) -> Result<(), Error> {
        let known = self.save_data();
        if known.as_deref() == Some(data) {
            self.save().discard();
            return Ok(());
        }
        let expected = known.map_or(0, |save| save.len());
        if data.is_empty() || data.len() > SAVE_LIMIT || (expected != 0 && data.len() != expected) {
            return Err(Error::BadSaveSize {
                expected,
                got: data.len(),
            });
        }
        self.replace_save(data)
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        if self.stopped {
            return Err(Error::BadState("the console is stopped"));
        }
        let body = catch_unwind(AssertUnwindSafe(|| self.system.save_state()))
            .ok()
            .and_then(Result::ok)
            .ok_or(Error::BadState("the game is saving"))?;
        let mut out = Vec::with_capacity(STATE_HEADER + body.len());
        out.extend(STATE_MAGIC);
        out.extend(STATE_VERSION.to_le_bytes());
        out.extend(self.title_id().to_le_bytes());
        out.extend(crc32(&body).to_le_bytes());
        out.extend(body);
        Ok(out)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), Error> {
        let (header, body) = data
            .split_at_checked(STATE_HEADER)
            .filter(|(header, _)| header.starts_with(STATE_MAGIC))
            .ok_or(Error::BadState("not a Nintendo 3DS state"))?;
        if u32::from_le_bytes(field(header, 8)) != STATE_VERSION {
            return Err(Error::BadState("unknown state version"));
        }
        if u64::from_le_bytes(field(header, 12)) != self.title_id() {
            return Err(Error::BadState("state of another game"));
        }
        if u32::from_le_bytes(field(header, 20)) != crc32(body) {
            return Err(Error::BadState("damaged state"));
        }
        match catch_unwind(AssertUnwindSafe(|| self.system.load_state(body))) {
            Ok(Ok(())) => {
                self.stopped = false;
                self.audio.clear();
                self.system.take_audio();
                self.follow_clock();
                Ok(())
            }
            _ => {
                self.stopped = true;
                Err(Error::BadState("unreadable state"))
            }
        }
    }

    fn set_touch(&mut self, point: Option<(u16, u16)>) {
        self.touch = point.map(|(x, y)| (x.min(319), y.min(239)));
    }

    fn set_microphone(&mut self, samples: &[i16]) {
        let mut heard = lock(&self.microphone);
        heard.clear();
        heard.extend_from_slice(samples);
    }

    fn set_circle_pad(&mut self, x: i16, y: i16) {
        self.pad = (axis(x), axis(y));
    }

    fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.system.host_errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_microphone_stretches_one_frame_of_sound() {
        let samples = Arc::new(Mutex::new(vec![16_384, -16_384]));
        let mut microphone = FrameSound {
            samples: Arc::clone(&samples),
            position: 0.0,
        };
        let mut heard = [9.0; 4];
        microphone.read(FRAME_RATE * 4.0, &mut heard);
        assert_eq!(heard, [0.5, 0.5, -0.5, -0.5]);
        lock(&samples).clear();
        microphone.read(16_000.0, &mut heard);
        assert_eq!(heard, [0.0; 4]);
    }
}
