use crate::partner::Partner;

const SIDES: [(u32, i64, i64); 4] = [(4, 1, 0), (5, -1, 0), (6, 0, -1), (7, 0, 1)];

fn standing(partners: &[Partner]) -> impl Iterator<Item = (&Partner, (i32, i32))> {
    let present = partners.iter().filter(|p| p.here && !p.battle);
    present.filter_map(|partner| Some((partner, partner.at?)))
}

pub fn blocked(local: (i32, i32), partners: &[Partner]) -> u32 {
    let wide = |(x, y): (i32, i32)| (i64::from(x), i64::from(y));
    let (x, y) = wide(local);
    let is_taken = |at: (i64, i64)| standing(partners).any(|(_, place)| wide(place) == at);
    let sides = SIDES
        .iter()
        .filter(|(_, dx, dy)| is_taken((x + dx, y + dy)));
    sides.fold(0, |keys, (bit, ..)| keys | 1 << bit)
}

pub fn facing_partner(
    local: (i32, i32),
    face: Option<(f64, f64)>,
    partners: &[Partner],
    reach: f64,
    close: f64,
) -> Option<&str> {
    let (face_x, face_y) = face.unwrap_or_default();
    let mut best: Option<(f64, &str)> = None;
    for (partner, (x, y)) in standing(partners) {
        let dx = f64::from(x) - f64::from(local.0);
        let dy = f64::from(y) - f64::from(local.1);
        let distance = dx.hypot(dy);
        let is_touching = distance <= close.max(reach * 0.25);
        let is_ahead = is_touching || (dx * face_x + dy * face_y) / distance >= 0.7;
        if distance <= reach && is_ahead && best.is_none_or(|(least, _)| distance < least) {
            best = Some((distance, &partner.peer));
        }
    }
    best.map(|(_, peer)| peer)
}
