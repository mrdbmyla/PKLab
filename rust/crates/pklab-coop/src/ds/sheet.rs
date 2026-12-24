use super::nitro::{color, triangles, Model, Textures};
use super::render::{Canvas, Paint};
use super::tables::{yaw, Layout, View};
use super::Facing;
use crate::partner::{Partner, Sprite};
use pklab_live::nds::water::Water;
use pklab_rom::nds::{file, narc::Narc};

pub const PAD: usize = 8;
const SIDE: usize = 32;
const RIDE: usize = SIDE + 2 * PAD;
const SHADOW: [u8; 4] = [16, 16, 24, 110];
const SHADOW_LINES: [usize; 5] = [3, 5, 6, 5, 3];
const SHADOW_CUT: [usize; 4] = [4, 6, 6, 4];
const SHADOW_CENTER: usize = 16;

pub type Steps = [[Sprite; 3]; 4];
pub type Ride = [Sprite; 4];

pub struct Sheet {
    pub gen: u8,
    pub walk: Vec<Steps>,
    pub ride: Option<[Ride; 2]>,
    pub water: Option<Water>,
}

pub fn composite(under: [u8; 4], over: [u8; 4]) -> [u8; 4] {
    let ([r, g, b, a], [r2, g2, b2, a2]) = (over.map(u32::from), under.map(u32::from));
    if a == 0 {
        return under;
    }
    let shrink = |value: u32| ((value >> 8) + value) >> 8;
    let whole = a * 255 + a2 * (255 - a);
    let part = a * 255 * 255 * 128 / whole;
    let mix = |x: u32, y: u32| (shrink(x * part + y * (255 * 128 - part) + (128 << 7)) >> 7) as u8;
    [
        mix(r, r2),
        mix(g, g2),
        mix(b, b2),
        shrink(whole + 128) as u8,
    ]
}

pub fn with_shadow(image: Sprite) -> Sprite {
    let mut lines = image.pixels.chunks(image.width.max(1));
    let Some(last) = lines.rposition(|line| line.iter().any(|[.., alpha]| *alpha != 0)) else {
        return image;
    };
    let feet = last + 1;
    let (top, halves) = match feet.checked_sub(4) {
        Some(top) => (top, &SHADOW_LINES[..]),
        None => (0, SHADOW_CUT.get(3 - feet..).unwrap_or_default()),
    };
    let mut out = Sprite::new(image.width, image.height);
    for (line, half) in (top..).zip(halves) {
        for x in SHADOW_CENTER - half..=SHADOW_CENTER + half {
            out.set(x, line, SHADOW);
        }
    }
    for (under, over) in out.pixels.iter_mut().zip(&image.pixels) {
        *under = composite(*under, *over);
    }
    out
}

fn members(rom: &[u8], path: &str) -> Option<Vec<Vec<u8>>> {
    Some(Narc::parse(&file(rom, path).ok()?).ok()?.members)
}

fn textures<'a>(
    files: &'a [Vec<u8>],
    (name, entry): (&str, Option<usize>),
    least: usize,
) -> Option<Textures<'a>> {
    let named = entry.and_then(|entry| files.get(entry));
    let mut packs = named.into_iter().chain(files);
    packs.find_map(|data| {
        let is_pack = data.starts_with(b"BTX0");
        let found = is_pack.then(|| Textures::read(data)).flatten()?;
        (found.frames(name) >= least).then_some(found)
    })
}

fn picture(textures: &Textures, name: &str, index: usize) -> Option<Sprite> {
    let texture = textures.decode(&format!("{name}.{index}"), textures.first_palette()?)?;
    (texture.width == SIDE && texture.height == SIDE).then(|| Sprite {
        width: SIDE,
        height: SIDE,
        pixels: texture.pixels.clone(),
    })
}

fn sprites<const N: usize>(read: impl FnMut(usize) -> Option<Sprite>) -> Option<[Sprite; N]> {
    let found: Option<Vec<Sprite>> = (0..N).map(read).collect();
    found?.try_into().ok()
}

fn steps(textures: Option<&Textures>, name: &str, layout: &Layout, shift: usize) -> Option<Steps> {
    let textures = textures?;
    let rows: Option<Vec<[Sprite; 3]>> = layout
        .frames
        .iter()
        .map(|row| sprites(|i| picture(textures, name, row.get(i)? + shift).map(with_shadow)))
        .collect();
    rows?.try_into().ok()
}

fn mount(model: &Model, textures: &Textures, facing: Facing, view: &View) -> Option<Sprite> {
    let origin = (PAD as f64 + 16.0, PAD as f64 + view.foot.1);
    let (tilt_sin, tilt_cos) = (view.pitch.1 / view.pitch.0).min(1.0).asin().sin_cos();
    let (sin, cos) = yaw(facing).to_radians().sin_cos();
    let unit = view.pitch.0 / 16.0;
    let corner = |at: [f64; 3]| {
        let [x, y, z] = at.map(|value| value * model.scale);
        let (x, z) = (x * cos + z * sin, -x * sin + z * cos);
        let (near, down) = (y * tilt_sin + z * tilt_cos, -y * tilt_cos + z * tilt_sin);
        (origin.0 + x * unit, origin.1 + down * unit, near)
    };
    let mut canvas = Canvas::new(RIDE, RIDE);
    for part in model.parts() {
        let (material, list) = part?;
        let name = material.texture.as_str();
        let texture = match textures.has(name) {
            true => Some(textures.decode(name, &material.palette)?),
            false => None,
        };
        let paint = Paint {
            texture: texture.as_deref(),
            wrapping: material.wrapping,
            ambient: color(material.ambient),
        };
        for triangle in triangles(list)? {
            canvas.triangle(&triangle, &paint, triangle.map(|vertex| corner(vertex.at)));
        }
    }
    Some(Sprite {
        width: RIDE,
        height: RIDE,
        pixels: canvas.pixels(),
    })
}

fn rides(rom: &[u8], layout: &Layout, files: &[Vec<u8>]) -> Option<[Ride; 2]> {
    let mounts = members(rom, layout.ride)?;
    let (model, skin) = mounts.iter().find_map(|data| {
        let named = data.windows(8).any(|part| part == b"sea_ride");
        let model = (data.starts_with(b"BMD0") && named).then(|| Model::read(data));
        let model = model.flatten().filter(|model| model.name == "sea_ride")?;
        Some((model, Textures::read(data)?))
    })?;
    let view = View::of(layout.gen);
    let under: Ride = sprites(|i| mount(&model, &skin, *Facing::ALL.get(i)?, view))?;
    let both: Option<Vec<Ride>> = layout
        .swim
        .iter()
        .map(|(name, entry)| {
            let swimmers = textures(files, (name, *entry), 4)?;
            sprites(|i| {
                let swimmer = picture(&swimmers, name, layout.swim_base + i)?;
                let mut out = under.get(i)?.clone();
                for (at, over) in swimmer.pixels.iter().enumerate() {
                    let (x, y) = (PAD + at % SIDE, PAD + at / SIDE);
                    out.set(x, y, composite(out.get(x, y), *over));
                }
                let is_seen = out.pixels.iter().any(|[.., alpha]| *alpha != 0);
                is_seen.then_some(out)
            })
        })
        .collect();
    both?.try_into().ok()
}

impl Sheet {
    pub fn read(rom: &[u8]) -> Option<Self> {
        let layout = Layout::of(rom)?;
        let files = members(rom, layout.archive)?;
        let mut found = vec![];
        for [walk, bike] in &layout.looks {
            let walking = textures(&files, *walk, 16);
            let cycling = textures(&files, *bike, 16);
            found.extend([
                steps(walking.as_ref(), walk.0, layout, 0),
                steps(walking.as_ref(), walk.0, layout, layout.run),
                steps(cycling.as_ref(), bike.0, layout, 0),
            ]);
        }
        let base = found.first()?.clone()?;
        let variant = |i: usize| {
            let stand = found.get(i - i % 3).cloned().flatten();
            let own = found.get(i).cloned().flatten();
            own.or(stand).unwrap_or_else(|| base.clone())
        };
        let ride = rides(rom, layout, &files);
        Some(Self {
            gen: layout.gen,
            walk: (0..found.len()).map(variant).collect(),
            water: ride.as_ref().and_then(|_| Water::read(rom)),
            ride,
        })
    }

    pub fn step(&self, partner: &Partner, facing: Facing, frame: usize) -> Option<&Sprite> {
        let gait = usize::from(partner.gait);
        let variant = 3 * gender(partner) + if gait <= 2 { gait } else { 0 };
        let steps = self.walk.get(variant)?;
        steps.get(facing as usize)?.get(frame)
    }

    pub fn swimmer(&self, partner: &Partner, facing: Facing) -> Option<&Sprite> {
        self.ride
            .as_ref()?
            .get(gender(partner))?
            .get(facing as usize)
    }

    pub fn is_water(&self, zone: u16, (x, y): (i32, i32)) -> bool {
        let (Some(water), Ok(x), Ok(y)) = (&self.water, x.try_into(), y.try_into()) else {
            return false;
        };
        water.is_water(zone, x, y)
    }
}

fn gender(partner: &Partner) -> usize {
    usize::from(partner.look == 2)
}
