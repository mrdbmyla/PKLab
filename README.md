<img width="130" height="120" alt="PKLab" src="https://github.com/user-attachments/assets/3f519223-4539-4050-92d5-a4a1bffdd908" />

# PKLab

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)

English / [Français](.github/README-fr.md) / [Español](.github/README-es.md)

PKLab is a companion app for Pokémon games (Gen 2 to 7: Game Boy Color, GBA, DS and 3DS). It runs your game itself, with built-in emulation, and shows your party, the opponent, weaknesses, stats and moves live. It also includes co-op, a randomizer with a Hardcore mode, a save editor, a save repairer, a shiny odds tool and a game speed control. PKLab is written in Rust.

Download: [PKLab for Windows](https://github.com/mrdbmyla/PKLab/releases/latest) → `PKLab.exe` (no installation, no separate emulator). ROMs are not included. On Linux (x86_64), download `PKLab-x86_64.AppImage` from [version 1.1.0](https://github.com/mrdbmyla/PKLab/releases/tag/v1.1.0): it has the same features. On Mac (beta, macOS 13.3 or later, Apple silicon and Intel), download `PKLab-macos.zip` from the same version. Apple has not checked the app, so the first time, open it from System Settings > Privacy & Security > "Open Anyway".

## Screenshots

<img src="docs/assets/captures-rust/pasted-image-7.jpg" alt="Live battle: your team, the opponent, weaknesses and cheats around the game" width="100%"><br>Live battle: your team, the opponent, weaknesses and cheats around the game

| | | |
|---|---|---|
| <img src="docs/assets/captures-rust/pasted-image-10.jpg" alt="Battle history" width="100%"><br>Battle history | <img src="docs/assets/captures-rust/pasted-image-8.jpg" alt="Area map and encounters" width="100%"><br>Area map and encounters | <img src="docs/assets/captures-rust/pasted-image-9.jpg" alt="Pokémon info sheet" width="100%"><br>Pokémon info sheet |
| <img src="docs/assets/captures-rust/pasted-image-2.jpg" alt="Randomizer &amp; Hardcore" width="100%"><br>Randomizer & Hardcore | <img src="docs/assets/captures-rust/pasted-image-3.jpg" alt="Shiny odds" width="100%"><br>Shiny odds | <img src="docs/assets/captures-rust/pasted-image-5.jpg" alt="Save repairer" width="100%"><br>Save repairer |
| <img src="docs/assets/captures-rust/pasted-image-11.jpg" alt="Controls and screens" width="100%"><br>Controls and screens |  |  |

## License

This repository contains the source code of PKLab. Anyone can check what the program does (no malware, no telemetry, and the only data sent is listed below).
PKLab is free software: © 2026 Mourad, released under the **GNU General Public License v3.0** (see [LICENSE](LICENSE)). You may use, study, modify and share it; any version you distribute, modified or not, must also be under GPL-3.0 with its source code. Game and Pokémon images and names belong to Nintendo / The Pokémon Company and are not covered by this license.

What the program does, in short:
- local server on `127.0.0.1:8731` only (not reachable from the network);
- runs the games inside PKLab with built-in cores, and reads the game's memory there to show your party. No external emulator is started or downloaded;
- if Discord is open, shows there that you are using PKLab, with a link to its site and nothing about your game;
- Internet downloads (nothing about you is sent):
  - this repository's GitHub API, for updates (`rust/crates/pklab-update`); downloaded files are checked by their sha256;
  - `raw.githubusercontent.com/pret/…`: public map data (`rust/crates/pklab-live`), cached locally;
  - `raw.githubusercontent.com/PokeAPI/sprites`: fallback Pokémon images;
- Friends, messages and co-op (optional, off until you choose a nickname in the Friends panel):
  - PKLab then creates a random identity on this PC and registers it with the PKLab relay (`https://social.pklab.fr`, `rust/crates/pklab-net`, server code in `rust/crates/pklab-relay`). No e-mail, no password, no external account;
  - sent to the relay: your nickname, the game you are playing, the messages you write, friend requests, blocks and reports; your party only if you turn on team sharing; your progress (captures, shinies, trainers, badges, Nuzlocke counts) only if you turn on progress sharing for friends or the community;
  - during co-op or Soul Link: positions, dialogues, battle updates and the Pokémon you trade go to your partners, directly between PCs when possible (your IP address is then visible to them; PKLab asks `stun.cloudflare.com` for your public address), otherwise through the relay. Save files stay on your PC;
  - the relay deletes chat messages and reports after 180 days and forgets your game and party after 24 hours of inactivity;
  - "Delete my Friends account" in the Friends panel erases your profile, friends, messages, progress and co-op sessions from the relay, and the identity file on your PC;
- error reports (optional, off by default): sent to the PKLab relay only if you turn them on, and they need a Friends profile;
- no telemetry, no advertising, no data sold.

## Contents

| Path | Role |
|---|---|
| `rust/crates/pklab-app` | window, local HTTP server, library, tools |
| `rust/crates/pklab-play` | runs a game: session, speed, quick saves, Shiny Hunt ×4 |
| `rust/crates/pklab-emu` | common layer over the emulation cores |
| `rust/crates/pklab-live` | reads the running game: party, battles, maps, encounters |
| `rust/crates/pklab-coop` | co-op: partners on the map, dialogues, trades |
| `rust/crates/pklab-net` | Friends, messages and direct links between PCs |
| `rust/crates/pklab-relay` | relay server |
| `rust/crates/pklab-rom` | randomizer, Hardcore mode, shiny odds, ROM search |
| `rust/crates/pklab-save` | save editor and save repairer |
| `rust/crates/pklab-update` | updates and packaging of the exe |
| `rust/crates/pklab-data`, `rust/crates/pklab-wire` | shared data and formats |
| `rust/vendor/` | emulation cores, modified for PKLab (see each `MODIFICATIONS.md`) |
| `pklab.html`, `data/` | interface and data |
| `app/`, `mgba_gen2_bridge.lua`, `mgba_gen3_bridge.lua` | previous Python version, kept as a reference and for its tests |
| `docs/` | website |

## Building the exe yourself

Requirements: Windows, Rust 1.100.1 (`x86_64-pc-windows-gnu`), and a MinGW-w64 toolchain with CMake in the `PATH`.

```bash
cd rust
cargo build --release --locked -p pklab-app -p pklab-update
```

This gives `rust/target/release/PKLab.exe`, which does not contain the interface and data yet. To run it as is, set `PKLAB_RES_DIR` to the root of the repository.

To make a single file, `pklab-livraison` adds the resources to it. `WebView2Loader.dll` (x64) comes out of the build, in the `webview2-com-sys` folder:

```bash
target/release/pklab-livraison exe target/release/PKLab.exe <WebView2Loader.dll> .. 1.1.0 PKLab-packed.exe
```

The game and Pokémon images (`boxart/`, `data/sprites/` and others) are **not** in this repository: they belong to Nintendo / The Pokémon Company and are not covered by the GPL. Without them, a build has missing pictures and is not identical to the published `PKLab.exe`.

To run the tests: `cargo test --locked -- --test-threads=1` in `rust/`.

## Emulation cores

| Consoles | Core | License |
|---|---|---|
| Game Boy Color, GBA | [rgba](https://github.com/portlandhodl/rgba), based on [mGBA](https://mgba.io) | MPL-2.0 |
| Nintendo DS | [dust](https://github.com/kelpsyberry/dust) | GPL-3.0 |
| Nintendo 3DS | [zakuro](https://github.com/fearkov/zakuro) | MIT |

Their modified source code is in `rust/vendor/`.

## Credits

Pokémon and all related names are trademarks of Nintendo, Game Freak and The Pokémon Company. PKLab is not affiliated with or endorsed by them.

The trainer sets used by the randomizer's Hardcore mode (`data/strat_sets.json`: moves, items, natures, abilities) come from the teams and usage statistics of [Coup Critique](https://www.coupcritique.fr); the Pokémon it does not cover use sets derived from the random battle sets of [Pokémon Showdown](https://github.com/smogon/pokemon-showdown) (MIT license), via [data.pkmn.cc](https://data.pkmn.cc).
