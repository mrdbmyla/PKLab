use crate::{copy_save, drain, state::append_save, state::open_state, Emulator, Error, Frame};
use rgba_core::core::Core;
use rgba_gb::mbc::rtc;
use rgba_gb::Gb;

pub struct GameBoy(pub Box<Gb>, Option<Held>);

struct Held {
    real: Vec<u8>,
    loaded: Vec<u8>,
}

impl GameBoy {
    pub fn new(rom: Vec<u8>) -> Result<Self, Error> {
        let mut core = Gb::new();
        if rom.len() < 0x8000 || !core.load_rom(rom) {
            return Err(Error::BadRom);
        }
        core.reset();
        Ok(Self(core, None))
    }
}

impl GameBoy {
    fn settle(&mut self) {
        let now = self.0.savedata();
        if self
            .1
            .as_ref()
            .is_some_and(|held| now != Some(&held.loaded))
        {
            self.1 = None;
        }
    }
}

impl Emulator for GameBoy {
    fn run_frame(&mut self, keys: u32) {
        self.0.set_keys(keys);
        self.0.run_frame();
        self.settle();
    }

    fn skip_picture(&mut self) {
        self.0.video.frameskip_counter = i32::from(!self.0.model_has_sgb());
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
            *byte = self.0.view8(address.wrapping_add(i as u32) as u16, -1);
        }
    }

    fn write(&mut self, address: u32, data: &[u8]) {
        for (i, byte) in data.iter().enumerate() {
            self.0
                .patch8(address.wrapping_add(i as u32) as u16, *byte, None, -1);
        }
    }

    fn save_data(&mut self) -> Option<Vec<u8>> {
        self.settle();
        let mut out = match &self.1 {
            Some(held) => held.real.clone(),
            None => self.0.savedata()?.to_vec(),
        };
        rtc::write_rtc_if_needed(&mut self.0);
        out.extend(rtc::rtc_save_bytes(&self.0).unwrap_or_default());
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
        if let Some(clock) = data.get(size..).filter(|c| !c.is_empty()) {
            rtc::rtc_load_bytes(&mut self.0, clock);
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
            let real = self
                .1
                .take()
                .map_or_else(|| target.to_vec(), |held| held.real);
            target.copy_from_slice(&save[..size]);
            let loaded = target.to_vec();
            self.1 = Some(Held { real, loaded });
        }
        Ok(())
    }
}
