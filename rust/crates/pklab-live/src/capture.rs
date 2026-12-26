#[derive(Default)]
pub(crate) struct CaptureWatch {
    is_fighting: bool,
    is_armed: bool,
    is_caught: bool,
}

impl CaptureWatch {
    pub fn step(&mut self, is_fighting: bool, can_catch: bool, is_caught: bool) {
        if is_fighting && !self.is_fighting {
            self.is_armed = false;
            self.is_caught = false;
        }
        self.is_fighting = is_fighting;
        if is_fighting {
            self.is_armed |= !is_caught;
            self.is_caught |= self.is_armed && can_catch && is_caught;
        }
    }

    pub fn is_caught(&self) -> bool {
        self.is_caught
    }
}
