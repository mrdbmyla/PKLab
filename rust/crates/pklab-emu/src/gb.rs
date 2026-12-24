use crate::{copy_save, drain, state::unwrap_state, Emulator, Error, Frame};
use rgba_core::core::Core;
use rgba_gb::mbc::rtc;
use rgba_gb::Gb;

pub struct GameBoy(pub Box<Gb>);

impl GameBoy {
    pub fn new(rom: Vec<u8>) -> Result<Self, Error> {
        let mut core = Gb::new();
        if rom.len() < 0x8000 || !core.load_rom(rom) {
            return Err(Error::BadRom);
        }
        core.reset();
        Ok(Self(core))
    }
}

impl Emulator for GameBoy {
    fn run_frame(&mut self, keys: u32) {
        self.0.set_keys(keys);
        self.0.run_frame();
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
        let mut out = self.0.savedata()?.to_vec();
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
        if let Some(clock) = data.get(size..).filter(|c| !c.is_empty()) {
            rtc::rtc_load_bytes(&mut self.0, clock);
        }
        Ok(())
    }

    fn save_state(&mut self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        self.0.save_state(&mut out).map_err(Error::BadState)?;
        Ok(out)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), Error> {
        self.0
            .load_state(&unwrap_state(data)?)
            .map_err(Error::BadState)
    }
}
