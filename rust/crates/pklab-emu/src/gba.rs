use crate::{copy_save, drain, state::append_save, state::open_state, Emulator, Error, Frame};
use chrono::{Local, NaiveDate, Offset, TimeZone};
use rgba_core::core::Core;
use rgba_gba::gba::{Gba, HW_RTC};

const CLOCK_SIZE: usize = 16;

pub struct GameBoyAdvance(pub Box<Gba>, Option<Vec<u8>>);

fn local_offset(unix: i64) -> i64 {
    Local
        .timestamp_opt(unix, 0)
        .single()
        .map_or(0, |t| i64::from(t.offset().fix().local_minus_utc()))
}

fn local_to_unix(time: &[u8; 7]) -> Option<i64> {
    let digits = |v: u8| u32::from(v >> 4) * 10 + u32::from(v & 15);
    NaiveDate::from_ymd_opt(
        2000 + digits(time[0]) as i32,
        digits(time[1]),
        digits(time[2]),
    )?
    .and_hms_opt(digits(time[4]), digits(time[5]), digits(time[6]))?
    .and_local_timezone(Local)
    .earliest()
    .map(|t| t.timestamp())
}

impl GameBoyAdvance {
    pub fn new(rom: Vec<u8>) -> Result<Self, Error> {
        let mut core = Gba::new();
        if !Gba::is_rom(&rom) || !core.load_rom(rom) {
            return Err(Error::BadRom);
        }
        core.local_offset_fn = local_offset;
        core.reset();
        Ok(Self(core, None))
    }

    fn has_clock(&self) -> bool {
        self.0.hw.devices & HW_RTC != 0
    }

    fn load_clock(&mut self, data: &[u8]) {
        let Ok(data) = <&[u8; CLOCK_SIZE]>::try_from(data) else {
            return;
        };
        let mut time = [0; 7];
        time.copy_from_slice(&data[..7]);
        let mut latch = [0; 8];
        latch.copy_from_slice(&data[8..]);
        let latch = i64::from_le_bytes(latch);
        let Some(unix) = local_to_unix(&time) else {
            return;
        };
        let hw = &mut self.0.hw;
        hw.rtc_time = time;
        if data[7] != 1 {
            hw.rtc_control = data[7];
        }
        hw.rtc_last_latch = latch;
        hw.rtc_offset = latch.saturating_sub(unix);
    }
}

impl GameBoyAdvance {
    fn settle(&mut self) {
        if self.0.savedata.dirty != 0 {
            self.1 = None;
        }
    }
}

impl Emulator for GameBoyAdvance {
    fn run_frame(&mut self, keys: u32) {
        self.0.set_keys(keys);
        self.0.run_frame();
        self.settle();
    }

    fn skip_picture(&mut self) {
        self.0.video.frameskip_counter = 1;
    }

    fn frame(&self) -> Frame<'_> {
        let (width, height) = self.0.base_video_size();
        Frame {
            width,
            height,
            pixels: &self.0.video_buffer()[..(width * height) as usize],
        }
    }

    fn audio_rate(&self) -> u32 {
        self.0.audio_sample_rate() as u32
    }

    fn take_audio(&mut self, out: &mut Vec<i16>) {
        drain(self.0.audio_buffer(), out);
    }

    fn read(&mut self, address: u32, out: &mut [u8]) {
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = self.0.view8(address.wrapping_add(i as u32));
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        for (i, byte) in data.iter().enumerate() {
            self.0
                .patch8(address.wrapping_add(i as u32), *byte as i8, None);
        }
    }

    fn save_data(&mut self) -> Option<Vec<u8>> {
        self.settle();
        let mut out = match &self.1 {
            Some(save) => save.clone(),
            None => self.0.savedata()?.to_vec(),
        };
        if self.has_clock() {
            let hw = &self.0.hw;
            out.extend(hw.rtc_time);
            out.push(hw.rtc_control);
            out.extend(hw.rtc_last_latch.to_le_bytes());
        }
        Some(out)
    }

    fn load_save_data(&mut self, data: &[u8]) -> Result<(), Error> {
        let target = self.0.savedata_mut().ok_or(Error::BadSaveSize {
            expected: 0,
            got: data.len(),
        })?;
        let size = target.len();
        copy_save(target, data)?;
        self.1 = None;
        if self.has_clock() {
            self.load_clock(data.get(size..).unwrap_or_default());
        }
        Ok(())
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        self.0.save_state(&mut out).map_err(Error::BadState)?;
        if let Some(save) = self.0.savedata() {
            append_save(&mut out, save);
        }
        Ok(out)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), Error> {
        self.settle();
        let size = self.0.savedata().map_or(0, <[u8]>::len);
        let kept = open_state(data, self.0.state_size(), size)?;
        self.0.load_state(&kept.state).map_err(Error::BadState)?;
        if let Some((target, save)) = self.0.savedata_mut().zip(kept.save) {
            let real = target.to_vec();
            target.copy_from_slice(&save[..size]);
            self.1.get_or_insert(real);
            self.0.savedata.dirty = 0;
        }
        Ok(())
    }
}
