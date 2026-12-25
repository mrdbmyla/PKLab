const SCREEN: (f64, f64) = (256.0, 192.0);
const RATIO: f64 = 2.0 / 3.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Screens {
    pub layout: u8,
    pub rotation: u8,
    pub sizing: u8,
    pub gap: u16,
    pub integer: bool,
    pub swapped: bool,
    pub top_aspect: u8,
    pub bottom_aspect: u8,
    pub part: u8,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    x: f64,
    y: f64,
}

type Point = (f64, f64);
pub type Placed = (Option<Matrix>, Option<Matrix>);

const TURNS: [Matrix; 4] = [
    Matrix::turn(1.0, 0.0, 0.0, 1.0),
    Matrix::turn(0.0, 1.0, -1.0, 0.0),
    Matrix::turn(-1.0, 0.0, 0.0, -1.0),
    Matrix::turn(0.0, -1.0, 1.0, 0.0),
];

impl Matrix {
    const fn turn(a: f64, b: f64, c: f64, d: f64) -> Self {
        Self {
            a,
            b,
            c,
            d,
            x: 0.0,
            y: 0.0,
        }
    }

    fn at(&self, x: f64, y: f64) -> Point {
        (
            self.a * x + self.c * y + self.x,
            self.b * x + self.d * y + self.y,
        )
    }

    fn then(self, next: Self) -> Self {
        let (x, y) = next.at(self.x, self.y);
        Self {
            a: next.a * self.a + next.c * self.b,
            b: next.b * self.a + next.d * self.b,
            c: next.a * self.c + next.c * self.d,
            d: next.b * self.c + next.d * self.d,
            x,
            y,
        }
    }

    fn moved(self, x: f64, y: f64) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            ..self
        }
    }

    fn scaled(self, by: f64) -> Self {
        self.then(Self::turn(by, 0.0, 0.0, by))
    }

    pub fn back(&self, x: f64, y: f64) -> Option<Point> {
        let scale = self.a * self.d - self.b * self.c;
        if scale == 0.0 {
            return None;
        }
        let (x, y) = (x - self.x, y - self.y);
        Some((
            (self.d * x - self.c * y) / scale,
            (self.a * y - self.b * x) / scale,
        ))
    }

    pub fn corners(&self) -> [f64; 4] {
        let (one, two) = (self.at(0.0, 0.0), self.at(SCREEN.0, SCREEN.1));
        [
            one.0.min(two.0),
            one.1.min(two.1),
            one.0.max(two.0),
            one.1.max(two.1),
        ]
    }
}

#[derive(Debug, Clone, Copy)]
struct Span {
    one: Point,
    two: Point,
}

impl Span {
    fn of(matrix: &Matrix) -> Self {
        Self {
            one: matrix.at(0.0, 0.0),
            two: matrix.at(SCREEN.0, SCREEN.1),
        }
    }

    fn low(&self) -> Point {
        (self.one.0.min(self.two.0), self.one.1.min(self.two.1))
    }

    fn high(&self) -> Point {
        (self.one.0.max(self.two.0), self.one.1.max(self.two.1))
    }

    fn size(&self) -> Point {
        let (low, high) = (self.low(), self.high());
        (high.0 - low.0, high.1 - low.1)
    }

    fn join(&self, other: &Self) -> Self {
        let (low, high) = (self.low(), self.high());
        let (first, last) = (other.low(), other.high());
        Self {
            one: (low.0.min(first.0), low.1.min(first.1)),
            two: (high.0.max(last.0), high.1.max(last.1)),
        }
    }
}

fn aspect(kind: u8, width: f64, height: f64) -> f64 {
    let wide = 4.0 / 3.0;
    match kind {
        1 => (16.0 / 9.0) / wide,
        2 => (21.0 / 9.0) / wide,
        3 => (width / height) / wide,
        4 => (5.0 / 3.0) / wide,
        _ => 1.0,
    }
}

pub fn whole(scale: f64, integer: bool) -> f64 {
    if integer && scale >= 1.0 {
        scale.floor()
    } else {
        scale
    }
}

fn main_scale(place: Point, main: Point, other: Point, beside: bool) -> f64 {
    let (room, length, kept) = if beside {
        (place.0, main.0, other.0)
    } else {
        (place.1, main.1, other.1)
    };
    let scale = (place.0 / main.0).min(place.1 / main.1);
    if room - length * scale < kept {
        ((room - kept) / length).min(scale)
    } else {
        scale
    }
}

pub fn place(width: f64, height: f64, screens: &Screens) -> Option<Placed> {
    let rotation = screens.rotation % 4;
    let sideways = rotation % 2 == 1;
    let known = matches!(screens.layout, 0..=2) && matches!(screens.sizing, 0 | 1 | 2 | 4 | 5);
    if !known || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let beside = match screens.layout {
        0 => sideways,
        layout => layout == 2,
    };
    let turn = TURNS.get(usize::from(rotation))?;
    let start = |kind: u8| {
        let wide = Matrix::turn(aspect(kind, width, height), 0.0, 0.0, 1.0);
        Matrix::turn(1.0, 0.0, 0.0, 1.0)
            .moved(-SCREEN.0 / 2.0, -SCREEN.1 / 2.0)
            .then(wide)
            .then(*turn)
    };
    let (mut top, mut bottom) = (start(screens.top_aspect), start(screens.bottom_aspect));
    let single = matches!(screens.sizing, 4 | 5);
    if single {
        let shown = if screens.sizing == 4 {
            &mut top
        } else {
            &mut bottom
        };
        let size = Span::of(shown).size();
        let scale = (width / size.0).min(height / size.1);
        *shown = shown.scaled(whole(scale, screens.integer));
    } else {
        let narrow = beside == sideways;
        let length = if narrow { SCREEN.1 } else { SCREEN.0 };
        let mut offset = (length + f64::from(screens.gap.min(500))) / 2.0;
        if matches!(rotation, 1 | 2) != screens.swapped {
            offset = -offset;
        }
        let (right, down) = if beside { (offset, 0.0) } else { (0.0, offset) };
        top = top.moved(-right, -down);
        bottom = bottom.moved(right, down);
        let (one, two) = (Span::of(&top), Span::of(&bottom));
        if screens.sizing == 0 {
            let size = one.join(&two).size();
            let scale = (width / size.0).min(height / size.1);
            let scale = whole(scale, screens.integer);
            (top, bottom) = (top.scaled(scale), bottom.scaled(scale));
        } else {
            let reach = |span: &Span| {
                let (low, high, size) = (span.low(), span.high(), span.size());
                if beside {
                    (high.0.max(-low.0), size.1)
                } else {
                    (size.0, high.1.max(-low.1))
                }
            };
            let on_top = screens.sizing == 1;
            let (main, other) = if on_top { (one, two) } else { (two, one) };
            let main = main_scale((width, height), reach(&main), reach(&other), beside);
            let (main, other) = (whole(main, screens.integer), 1.0);
            let (above, below) = if on_top { (main, other) } else { (other, main) };
            (top, bottom) = (top.scaled(above), bottom.scaled(below));
        }
    }
    let shown = match screens.sizing {
        4 => Span::of(&top),
        5 => Span::of(&bottom),
        _ => Span::of(&top).join(&Span::of(&bottom)),
    };
    let (low, size) = (shown.low(), shown.size());
    let shift = (
        width / 2.0 - size.0 / 2.0 - low.0,
        height / 2.0 - size.1 / 2.0 - low.1,
    );
    let top = (screens.sizing != 5).then(|| top.moved(shift.0, shift.1));
    let bottom = (screens.sizing != 4).then(|| bottom.moved(shift.0, shift.1));
    Some((top, bottom))
}

pub fn ratio(screens: &Screens) -> f64 {
    let Some((top, bottom)) = place(100_000.0, 384.0, screens) else {
        return RATIO;
    };
    let edges: Vec<_> = [top, bottom]
        .iter()
        .flatten()
        .map(Matrix::corners)
        .collect();
    let left = edges.iter().fold(f64::MAX, |left, edge| left.min(edge[0]));
    let right = edges
        .iter()
        .fold(f64::MIN, |right, edge| right.max(edge[2]));
    (right - left) / 384.0
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn screens_are_placed_like_the_python_version() {
        let cases: Value =
            serde_json::from_str(include_str!("../tests/data/screens.json")).unwrap();
        let near = |one: f64, two: &Value| (one - two.as_f64().unwrap()).abs() < 1e-3;
        for case in cases.as_array().unwrap() {
            let set = |at: usize| case[2][at].as_u64().unwrap();
            let screens = Screens {
                layout: set(0) as u8,
                rotation: set(1) as u8,
                sizing: set(2) as u8,
                gap: set(3) as u16,
                integer: set(4) == 1,
                swapped: set(5) == 1,
                top_aspect: set(6) as u8,
                bottom_aspect: set(7) as u8,
                part: 0,
            };
            let size = |at: usize| case[at].as_f64().unwrap();
            let (top, bottom) = place(size(0), size(1), &screens).unwrap();
            for (mine, theirs) in [(top, &case[3]), (bottom, &case[4])] {
                let Some(m) = mine else {
                    assert!(theirs.is_null(), "{case}");
                    continue;
                };
                let same = [m.a, m.b, m.c, m.d, m.x, m.y];
                let same = same
                    .iter()
                    .enumerate()
                    .all(|(at, one)| near(*one, &theirs[at]));
                assert!(same, "{case} {m:?}");
            }
            assert!(near(ratio(&screens), &case[5]), "{case}");
        }
    }

    #[test]
    fn a_point_of_the_window_comes_back_to_the_screen() {
        for rotation in 0..4 {
            let screens = Screens {
                rotation,
                ..Screens::default()
            };
            let (_, bottom) = place(900.0, 700.0, &screens).unwrap();
            let bottom = bottom.unwrap();
            let (x, y) = bottom.at(12.0, 150.0);
            let (x, y) = bottom.back(x, y).unwrap();
            assert!((x - 12.0).abs() < 1e-9 && (y - 150.0).abs() < 1e-9);
        }
    }
}
