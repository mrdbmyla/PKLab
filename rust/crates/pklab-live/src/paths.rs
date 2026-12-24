use crate::tables::KEPT_BY_WINDOWS;

fn lowered_by_windows(glyph: char) -> char {
    let code = u32::from(glyph);
    let mut lower = glyph.to_lowercase();
    match (glyph, lower.next(), lower.next()) {
        ('/', _, _) => '\\',
        (_, Some(only), None)
            if !KEPT_BY_WINDOWS
                .iter()
                .any(|(first, last)| (*first..=*last).contains(&code)) =>
        {
            only
        }
        _ => glyph,
    }
}

pub fn normal_case(path: &str) -> String {
    if cfg!(windows) {
        path.chars().map(lowered_by_windows).collect()
    } else {
        path.into()
    }
}
