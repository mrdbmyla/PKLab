use super::device::Device;
use super::mask::color_tile_at;
use super::tables::{color_pose, mirror, Color, Frames};
use crate::partner::{Screen, Sprite};

const UNSEEN: [Color; 3] = [
    [0x88, 0x88, 0x88, 255],
    [0x44, 0x44, 0x44, 255],
    [0x10, 0x10, 0x10, 255],
];

fn shown(screen: &Screen, x: usize, y: usize) -> Color {
    let pixel = screen.pixels.get(y * screen.width + x);
    let pixel = pixel.filter(|_| x < screen.width).copied();
    let [r, g, b, _] = pixel.unwrap_or_default().to_le_bytes();
    [r, g, b, 255]
}

fn vote(votes: &mut Vec<(Color, u32)>, color: Color) {
    match votes.iter_mut().find(|(known, _)| *known == color) {
        Some((_, count)) => *count += 1,
        None => votes.push((color, 1)),
    }
}

fn winner(votes: &[(Color, u32)], unseen: Color) -> Color {
    let most = votes.iter().rev().max_by_key(|(_, count)| *count);
    most.map_or(unseen, |(color, _)| *color)
}

fn pose(console: &mut dyn Device, first: usize, second_bank: bool, palette: [Color; 3]) -> Sprite {
    let bank = usize::from(second_bank || console.register(0x4F) & 1 == 1);
    let start = bank * 0x2000 + first * 16;
    let tiles = console.video_ram().get(start..start + 64);
    color_pose(tiles.unwrap_or_default(), palette)
}

pub(super) fn player(console: &mut dyn Device, screen: &Screen) -> Option<Frames> {
    let mut votes = [vec![], vec![], vec![]];
    let mut bank = None;
    let objects = console.objects().to_vec();
    for [y, x, tile, flags] in objects.as_chunks().0.iter().take(40).copied() {
        let centred = (64..=88).contains(&x) && (68..=92).contains(&y);
        if tile >= 12 || flags & 0x80 != 0 || !centred {
            continue;
        }
        let second_bank = flags & 8 != 0;
        bank = Some(second_bank);
        let tile = color_tile_at(console, tile.into(), second_bank);
        for (row, line) in tile.iter().enumerate() {
            for (column, index) in line.iter().enumerate() {
                let across = if flags & 0x20 != 0 {
                    7 - column
                } else {
                    column
                };
                let down = if flags & 0x40 != 0 { 7 - row } else { row };
                let found = usize::from(*index).checked_sub(1);
                if let Some(votes) = found.and_then(|index| votes.get_mut(index)) {
                    let (x, y) = (usize::from(x) - 8 + across, usize::from(y) - 16 + down);
                    vote(votes, shown(screen, x, y));
                }
            }
        }
    }
    let bank = bank?;
    let [one, two, three] = &votes;
    let [a, b, c] = UNSEEN;
    let palette = [winner(one, a), winner(two, b), winner(three, c)];
    let [down, up, side] = [0, 4, 8].map(|first| pose(console, first, bank, palette));
    let (down_flip, up_flip) = (mirror(&down), mirror(&up));
    Some(Frames::new(
        [down.clone(), down, down_flip],
        [up.clone(), up, up_flip],
        [side.clone(), side.clone(), side],
    ))
}
