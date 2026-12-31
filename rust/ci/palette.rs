#[path = "../crates/pklab-app/tests/fixtures/palette.rs"]
mod palette;

fn main() -> std::io::Result<()> {
    std::fs::write("target/Palette.nds", palette::palette_rom())
}
