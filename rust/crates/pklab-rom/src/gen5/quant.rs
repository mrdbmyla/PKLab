use std::cmp::Reverse;
use std::collections::BTreeMap;

pub type Color = [u8; 3];

const WEIGHTS: [i32; 3] = [77, 150, 29];

struct Part {
    colors: Vec<(Color, u32)>,
    count: u32,
    split: Option<(usize, usize)>,
}

impl Part {
    fn new(colors: Vec<(Color, u32)>) -> Self {
        Self {
            count: colors.iter().map(|c| c.1).sum(),
            colors,
            split: None,
        }
    }

    fn range(&self, axis: usize) -> (u8, u8) {
        let values = || self.colors.iter().map(|(c, _)| c[axis]);
        (values().min().unwrap_or(0), values().max().unwrap_or(0))
    }

    fn cut(&mut self) -> (Self, Self) {
        let spread = |axis: usize| {
            let (low, high) = self.range(axis);
            i32::from(high - low) * WEIGHTS[axis]
        };
        let axis = (0..3).fold(0, |a, b| if spread(a) < spread(b) { b } else { a });
        let mut colors = std::mem::take(&mut self.colors);
        colors.sort_by_key(|(c, _)| Reverse(c[axis]));
        let mut seen = 0;
        let mut last = 0;
        for (color, count) in &colors {
            seen += count;
            last = color[axis];
            if seen * 2 > self.count {
                break;
            }
        }
        let lowest = colors.last().map_or(0, |(c, _)| c[axis]);
        let left = |c: &Color| c[axis] > lowest && c[axis] >= last;
        let (left, right) = colors.into_iter().partition(|(c, _)| left(c));
        (Self::new(left), Self::new(right))
    }
}

struct Heap(Vec<(u32, usize)>);

impl Heap {
    fn add(&mut self, value: (u32, usize)) {
        self.0.push(value);
        let mut k = self.0.len();
        while k != 1 && value.0 > self.0[k / 2 - 1].0 {
            self.0[k - 1] = self.0[k / 2 - 1];
            k /= 2;
        }
        self.0[k - 1] = value;
    }

    fn take(&mut self) -> Option<usize> {
        let top = self.0.first()?.1;
        let value = self.0.pop()?;
        let count = self.0.len();
        if count == 0 {
            return Some(top);
        }
        let mut k = 1;
        while k * 2 <= count {
            let mut l = k * 2;
            if l < count && self.0[l - 1].0 < self.0[l].0 {
                l += 1;
            }
            if value.0 > self.0[l - 1].0 {
                break;
            }
            self.0[k - 1] = self.0[l - 1];
            k = l;
        }
        self.0[k - 1] = value;
        Some(top)
    }
}

fn boxes(counts: &BTreeMap<Color, u32>, most: usize) -> Vec<Vec<(Color, u32)>> {
    let mut parts = vec![Part::new(counts.iter().map(|(c, n)| (*c, *n)).collect())];
    let mut heap = Heap(Vec::new());
    heap.add((parts[0].count, 0));
    for _ in 1..most {
        let next = std::iter::from_fn(|| heap.take()).find(|at| parts[*at].colors.len() > 1);
        let Some(at) = next else {
            break;
        };
        let (left, right) = parts[at].cut();
        let first = parts.len();
        parts[at].split = Some((first, first + 1));
        heap.add((left.count, first));
        heap.add((right.count, first + 1));
        parts.extend([left, right]);
    }
    let (mut out, mut todo) = (Vec::new(), vec![0]);
    while let Some(at) = todo.pop() {
        match parts[at].split {
            Some((left, right)) => todo.extend([right, left]),
            None => out.push(std::mem::take(&mut parts[at].colors)),
        }
    }
    out
}

fn average(colors: &[(Color, u32)]) -> Color {
    let count: u32 = colors.iter().map(|c| c.1).sum();
    std::array::from_fn(|axis| {
        let sum: u32 = colors.iter().map(|(c, n)| u32::from(c[axis]) * n).sum();
        (0.5 + f64::from(sum) / f64::from(count)) as u8
    })
}

fn distance(a: Color, b: Color) -> u32 {
    let gap = |axis: usize| u32::from(a[axis].abs_diff(b[axis])).pow(2);
    gap(0) + gap(1) + gap(2)
}

pub fn quantize(pixels: &[Color], most: usize) -> (Vec<Color>, Vec<u8>) {
    let mut counts = BTreeMap::new();
    for pixel in pixels {
        *counts.entry(*pixel).or_insert(0) += 1;
    }
    let boxes = boxes(&counts, most.min(256));
    let palette: Vec<Color> = boxes.iter().map(|colors| average(colors)).collect();
    let mut chosen = BTreeMap::new();
    for (own, colors) in boxes.iter().enumerate() {
        let mut near: Vec<usize> = (0..palette.len()).collect();
        near.sort_by_key(|at| distance(palette[own], palette[*at]));
        for (color, _) in colors {
            let mut best = (distance(palette[own], *color), own);
            for at in &near {
                let gap = distance(palette[*at], *color);
                if gap < best.0 {
                    best = (gap, *at);
                }
            }
            chosen.insert(*color, best.1 as u8);
        }
    }
    let indices = pixels.iter().map(|p| chosen.get(p).copied().unwrap_or(0));
    (palette, indices.collect())
}
