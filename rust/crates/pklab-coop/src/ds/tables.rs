use super::Facing;

type Look = (&'static str, Option<usize>);

pub struct Layout {
    pub frames: [[usize; 3]; 4],
    pub run: usize,
    pub gen: u8,
    pub archive: &'static str,
    pub looks: [[Look; 2]; 2],
    pub ride: &'static str,
    pub swim: [Look; 2],
    pub swim_base: usize,
}

const FRAMES4: [[usize; 3]; 4] = [[5, 6, 8], [1, 2, 4], [9, 10, 12], [13, 14, 16]];
const FRAMES5: [[usize; 3]; 4] = [[4, 5, 6], [1, 2, 3], [7, 8, 9], [10, 11, 12]];
const FRAMES6: [[usize; 3]; 4] = [[3, 4, 5], [0, 1, 2], [6, 7, 8], [9, 10, 11]];
const HERO: [[Look; 2]; 2] = [
    [("hero", None), ("cyclehero", None)],
    [("heroine", None), ("cycleheroine", None)],
];
const SWIM: [Look; 2] = [("swimhero", None), ("swimheroine", None)];

const DIAMOND: Layout = Layout {
    frames: FRAMES4,
    run: 16,
    gen: 4,
    archive: "data/mmodel/mmodel.narc",
    looks: HERO,
    ride: "data/mmodel/fldeff.narc",
    swim: SWIM,
    swim_base: 1,
};
const PLATINUM: Layout = Layout {
    looks: [
        [("pl_boy01c", None), ("pl_cyclehero", None)],
        [("pl_girl01c", None), ("pl_cycheroine", None)],
    ],
    swim: [("pl_swimhiro", None), ("pl_swimhiroine", None)],
    ..DIAMOND
};
const JOHTO: Layout = Layout {
    archive: "a/0/8/1",
    ride: "a/1/0/3",
    ..DIAMOND
};
const BLACK: Layout = Layout {
    frames: FRAMES5,
    run: 12,
    gen: 5,
    archive: "a/0/4/9",
    looks: [
        [("t4x4hero", Some(6)), ("t4x4cycle", Some(7))],
        [("t4x4hero", Some(9)), ("t4x4cycle", Some(10))],
    ],
    ride: "a/0/7/5",
    swim: [("t4x4swim", Some(8)), ("t4x4swim", Some(11))],
    swim_base: 1,
};
const BLACK2: Layout = Layout {
    frames: FRAMES6,
    run: 12,
    gen: 5,
    archive: "a/0/4/8",
    looks: [
        [("t4x4x24", Some(209)), ("t4x4x16", Some(210))],
        [("t4x4x24", Some(218)), ("t4x4x16", Some(219))],
    ],
    ride: "a/0/7/4",
    swim: [("t4x4x4", Some(211)), ("t4x4x4", Some(220))],
    swim_base: 0,
};

impl Layout {
    pub fn of(rom: &[u8]) -> Option<&'static Self> {
        Some(match rom.get(0xC..0xF)? {
            b"ADA" | b"APA" => &DIAMOND,
            b"CPU" => &PLATINUM,
            b"IPK" | b"IPG" => &JOHTO,
            b"IRA" | b"IRB" => &BLACK,
            b"IRE" | b"IRD" => &BLACK2,
            _ => return None,
        })
    }
}

pub struct View {
    pub origin: (f64, f64),
    pub pitch: (f64, f64),
    pub depth: f64,
    pub foot: (f64, f64),
    pub head: (f64, f64),
    pub step: (f64, f64),
}

const VIEW4: View = View {
    origin: (128.2, 97.1),
    pitch: (16.64, 13.9),
    depth: -0.0203,
    foot: (17.2, 28.1),
    head: (128.0, 84.0),
    step: (16.0, 13.0),
};
const VIEW5: View = View {
    origin: (128.0, 96.0),
    pitch: (19.74, 14.95),
    depth: -0.049,
    foot: (16.0, 28.0),
    head: (128.0, 80.0),
    step: (16.0, 13.0),
};

impl View {
    pub fn of(gen: u8) -> &'static Self {
        if gen == 4 {
            &VIEW4
        } else {
            &VIEW5
        }
    }

    pub fn place(&self, walker: (f64, f64), camera: (f64, f64)) -> (f64, f64, f64) {
        let (dx, dy) = (walker.0 - camera.0, walker.1 - camera.1);
        let scale = 1.0 + self.depth * dy;
        if scale < 0.3 {
            return (-64.0, -64.0, 1.0);
        }
        let size = 1.0 / scale;
        let foot_x = self.origin.0 + self.pitch.0 * dx / scale;
        let foot_y = self.origin.1 + self.pitch.1 * dy / scale;
        (
            foot_x - self.foot.0 * size,
            foot_y - self.foot.1 * size,
            size,
        )
    }

    pub fn project(&self, partner: (i32, i32), local: (i32, i32)) -> Option<(f64, f64)> {
        let away = |partner: i32, local: i32| f64::from(partner) - f64::from(local);
        let x = self.head.0 + away(partner.0, local.0) * self.step.0;
        let y = self.head.1 + away(partner.1, local.1) * self.step.1;
        (0.0 < x && x < 256.0 && 0.0 < y && y < 192.0).then_some((x, y))
    }
}

pub fn yaw(facing: Facing) -> f64 {
    match facing {
        Facing::Down => 0.0,
        Facing::Up => 180.0,
        Facing::Left => 270.0,
        Facing::Right => 90.0,
    }
}
