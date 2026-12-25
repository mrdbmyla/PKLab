use crate::app::App;
use crate::files;
use crate::py;
use flate2::write::ZlibEncoder;
use flate2::{Compression, Crc};
use sha1::{Digest, Sha1};
use std::io::{Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

const MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
const LARGEST: usize = 1 << 28;
const LOOK_EVERY: Duration = Duration::from_secs(5);
const SHOT_EVERY: Duration = Duration::from_secs(20);

pub fn path(app: &App, rom: &str) -> PathBuf {
    let digest = Sha1::digest(py::same_file_key(rom));
    let name: String = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    app.paths.base.join("screens").join(name + ".png")
}

pub fn state_path(app: &App, rom: &str) -> PathBuf {
    let shot = py::text(&path(app, rom));
    py::with(py::stem(&shot), "_state1.png")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 4]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Zone {
    rows: Range<usize>,
    cols: Range<usize>,
}

fn word(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at + 4)?.try_into().ok()?;
    usize::try_from(u32::from_be_bytes(bytes)).ok()
}

fn span(mask: impl IntoIterator<Item = bool>) -> Option<Range<usize>> {
    let mut found: Option<Range<usize>> = None;
    for (at, set) in mask.into_iter().enumerate() {
        if set {
            let start = found.as_ref().map_or(at, |range| range.start);
            found = Some(start..at + 1);
        }
    }
    found
}

fn longest(mask: &[bool]) -> Option<Range<usize>> {
    let mut best: Option<Range<usize>> = None;
    let mut start = 0;
    for run in mask.chunk_by(|a, b| a == b) {
        let range = start..start + run.len();
        start = range.end;
        if run.first() == Some(&true) && best.as_ref().is_none_or(|best| run.len() > best.len()) {
            best = Some(range);
        }
    }
    best
}

fn flat(pixels: &[[u8; 4]]) -> bool {
    let count = pixels.len() as f64;
    (0..3).all(|channel| {
        let values = || {
            pixels
                .iter()
                .filter_map(|pixel| pixel.get(channel))
                .map(|value| f64::from(*value))
        };
        let mean = values().sum::<f64>() / count;
        let spread = values().map(|value| (value - mean).powi(2)).sum::<f64>() / count;
        spread.sqrt() < 4.0
    })
}

fn peak([red, green, blue, _]: [u8; 4]) -> u8 {
    red.max(green).max(blue)
}

fn share(mask: impl Iterator<Item = bool>) -> f64 {
    let (set, all) = mask.fold((0_u32, 0_u32), |(set, all), on| {
        (set + u32::from(on), all + 1)
    });
    f64::from(set) / f64::from(all)
}

impl Image {
    pub fn decode(data: &[u8]) -> Option<Self> {
        if !data.starts_with(MAGIC) {
            return None;
        }
        let (mut at, mut packed, mut header) = (8, Vec::new(), None);
        while at + 8 <= data.len() {
            let size = word(data, at)?;
            let body = data.get(at + 8..).unwrap_or_default();
            let body = body.get(..size).unwrap_or(body);
            match data.get(at + 4..at + 8)? {
                b"IHDR" => header = Some(body),
                b"IDAT" => packed.extend_from_slice(body),
                _ => {}
            }
            at = at.checked_add(12)?.checked_add(size)?;
        }
        let header = header.filter(|header| header.get(8..) == Some(&[8, 6, 0, 0, 0]))?;
        let (width, height) = (word(header, 0)?, word(header, 4)?);
        let line = width.checked_mul(4)?.checked_add(1)?;
        let size = line
            .checked_mul(height)
            .filter(|size| (1..=LARGEST).contains(size))?;
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(packed.as_slice())
            .take(size as u64 + 1)
            .read_to_end(&mut raw)
            .ok()?;
        if raw.len() != size || width == 0 {
            return None;
        }
        let mut pixels = Vec::with_capacity(width * height);
        for line in raw.chunks_exact(line) {
            let (filter, line) = line.split_first()?;
            if *filter != 0 {
                return None;
            }
            pixels.extend_from_slice(line.as_chunks::<4>().0);
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn shown(pixels: &[u32], width: usize) -> Self {
        Self {
            width,
            height: pixels.len().checked_div(width).unwrap_or(0),
            pixels: pixels.iter().map(|pixel| pixel.to_le_bytes()).collect(),
        }
    }

    pub fn encode(&self) -> std::io::Result<Vec<u8>> {
        let mut packed = ZlibEncoder::new(Vec::new(), Compression::best());
        for line in self.pixels.chunks_exact(self.width.max(1)) {
            packed.write_all(&[0])?;
            packed.write_all(line.as_flattened())?;
        }
        let mut header = Vec::new();
        header.extend((self.width as u32).to_be_bytes());
        header.extend((self.height as u32).to_be_bytes());
        header.extend([8, 6, 0, 0, 0]);
        let mut out = MAGIC.to_vec();
        for (tag, body) in [
            (b"IHDR", header),
            (b"IDAT", packed.finish()?),
            (b"IEND", Vec::new()),
        ] {
            let mut sum = Crc::new();
            sum.update(tag);
            sum.update(&body);
            out.extend((body.len() as u32).to_be_bytes());
            out.extend(tag);
            out.extend(&body);
            out.extend(sum.sum().to_be_bytes());
        }
        Ok(out)
    }

    fn row(&self, y: usize) -> &[[u8; 4]] {
        let start = y * self.width;
        self.pixels
            .get(start..start + self.width)
            .unwrap_or_default()
    }

    fn at(&self, y: usize, x: usize) -> [u8; 4] {
        self.row(y).get(x).copied().unwrap_or_default()
    }

    fn whole(&self) -> Zone {
        Zone {
            rows: 0..self.height,
            cols: 0..self.width,
        }
    }

    fn cut(&self, zone: &Zone) -> Self {
        let rows = zone.rows.clone();
        let pixels = rows.flat_map(|y| self.row(y).get(zone.cols.clone()).unwrap_or_default());
        Self {
            width: zone.cols.len(),
            height: zone.rows.len(),
            pixels: pixels.copied().collect(),
        }
    }

    fn without_borders(&self) -> Option<Zone> {
        let (width, height) = (self.width, self.height);
        let busy: Vec<usize> = (0..height).filter(|y| !flat(self.row(*y))).collect();
        if busy.is_empty() {
            return None;
        }
        let dark = |y: usize, x: usize| peak(self.at(y, x)) < 24;
        let column = |x: usize| -> Vec<[u8; 4]> { (0..height).map(|y| self.at(y, x)).collect() };
        let bars: Vec<(bool, bool)> = (0..width)
            .map(|x| {
                let bar = share(busy.iter().map(|y| dark(*y, x))) > 0.9;
                (bar, flat(&column(x)))
            })
            .collect();
        let cols = span(bars.iter().map(|(bar, flat)| !(bar | flat)))?;
        let sides: Vec<usize> = bars
            .iter()
            .enumerate()
            .filter(|(x, (bar, flat))| !cols.contains(x) && *bar && !flat)
            .map(|(x, _)| x)
            .collect();
        if sides.is_empty() {
            return None;
        }
        let edge = |y: usize| share(sides.iter().map(|x| dark(y, *x))) > 0.9;
        let mut rows = span((0..height).map(edge))?;
        let shown = |y: usize| share(cols.clone().map(|x| dark(y, x))) < 0.9;
        if let Some(inner) = span(rows.clone().map(shown)) {
            rows = rows.start + inner.start..rows.start + inner.end;
        }
        let small = |part: usize, all: usize| (part as f64) < all as f64 * 0.25;
        (!small(cols.len(), width) && !small(rows.len(), height)).then_some(Zone { rows, cols })
    }

    fn top_screen(&self, ratio: f64) -> Option<Zone> {
        let lit = |y: usize, x: usize| peak(self.at(y, x)) > 16;
        let lines = (0..self.height).map(|y| share((0..self.width).map(|x| lit(y, x))) > 0.01);
        let rows = span(lines)?;
        let top = rows.start;
        let deep = (top + (rows.len() / 8).max(4)).min(self.height);
        let cols: Vec<bool> = (0..self.width)
            .map(|x| share((top..deep).map(|y| lit(y, x))) > 0.05)
            .collect();
        let cols = longest(&cols)?;
        let tall = pklab_rom::py::round(cols.len() as f64 * ratio);
        let tall = usize::try_from(tall).ok()?;
        if (cols.len() as f64) < self.width as f64 * 0.2
            || tall < 16
            || top + tall > self.height + 2
        {
            return None;
        }
        Some(Zone {
            rows: top..self.height.min(top + tall),
            cols,
        })
    }

    fn is_dull(&self) -> bool {
        let values = || {
            self.pixels
                .iter()
                .flat_map(|[red, green, blue, _]| [red, green, blue])
        };
        let count = (3 * self.pixels.len()).max(1) as f64;
        let mean = values().map(|value| f64::from(*value)).sum::<f64>() / count;
        let spread = values().map(|value| (f64::from(*value) - mean).powi(2));
        mean < 10.0 || (spread.sum::<f64>() / count).sqrt() < 6.0
    }

    pub fn shot(&self, engine: &str) -> Option<Self> {
        Some(self.framed(Some(engine))).filter(|image| !image.is_dull())
    }

    pub fn framed(&self, engine: Option<&str>) -> Self {
        let top = engine
            .filter(|engine| *engine == "azahar")
            .and_then(|_| self.top_screen(0.6));
        if let Some(top) = top {
            return self.cut(&top);
        }
        let mut zone = self.without_borders().unwrap_or_else(|| self.whole());
        let (tall, wide) = (zone.rows.len(), zone.cols.len());
        if tall as f64 > wide as f64 * 1.2 {
            zone.rows.end = zone.rows.start + tall / 2;
        }
        self.cut(&zone)
    }
}

pub fn keep(path: &Path, png: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    files::write(path, png)
}

fn keep_shot(app: &App) -> Option<()> {
    let playing = app.live.playing()?;
    let shot = app.live.sight()?.shot(&playing.engine)?;
    let kept = shot
        .encode()
        .and_then(|png| keep(&path(app, &playing.rom), &png));
    if let Err(error) = kept {
        app.log.write(&format!("[Capture] {error}"));
    }
    Some(())
}

pub fn watch(app: &Arc<App>) {
    let app: Weak<App> = Arc::downgrade(app);
    let work = move || {
        let mut last: Option<Instant> = None;
        loop {
            std::thread::sleep(LOOK_EVERY);
            let Some(app) = app.upgrade() else {
                return;
            };
            let is_due = last.is_none_or(|last| last.elapsed() >= SHOT_EVERY);
            if is_due && keep_shot(&app).is_some() {
                last = Some(Instant::now());
            }
        }
    };
    let _ = std::thread::Builder::new()
        .name("pklab-screens".into())
        .spawn(work);
}

pub fn recrop(app: &App, path: &Path, engine: Option<&str>) {
    let Some(image) = std::fs::read(path).ok().as_deref().and_then(Image::decode) else {
        return;
    };
    let framed = image.framed(engine);
    if (framed.width, framed.height) == (image.width, image.height) || framed.pixels.is_empty() {
        return;
    }
    let done = framed.encode().and_then(|data| files::write(path, &data));
    if let Err(error) = done {
        app.log.ignored(&error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_or_plain_pictures_are_not_kept() {
        let picture = |color: fn(usize) -> u32| {
            let pixels: Vec<u32> = (0..240 * 160).map(color).collect();
            Image::shown(&pixels, 240).shot("mgba")
        };
        assert!(picture(|_| 0xFF00_0000).is_none());
        assert!(picture(|_| 0xFFFF_FFFF).is_none());
        let shown = picture(|at| {
            if at % 3 == 0 {
                0xFFFF_FFFF
            } else {
                0xFF20_6040
            }
        });
        assert_eq!(
            shown.map(|shot| (shot.width, shot.height)),
            Some((240, 160))
        );
    }
}
