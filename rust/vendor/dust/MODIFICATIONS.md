# dust dans PKLab

Source : https://github.com/kelpsyberry/dust, commit 76d79f2, licence GPL-3.0 (`LICENSE`).
Caisses reprises : `core`, `render/soft-2d` (et `base`), `render/soft-3d`. Ne sont pas repris : interface de bureau, version web, rendu wgpu, désassembleur, recompilateur (non écrit dans dust), rendu 2D à plusieurs fils.
Aucun BIOS ni micrologiciel Nintendo : dust remplace le BIOS par ses propres fonctions, et `pklab-emu` génère le micrologiciel.

`emu-utils` (avec `derive`) et `arm-decoder` sont des caisses écrites pour PKLab le 24/12/2026, sous GPL-3.0-only (même `LICENSE`). Elles remplacent les dépendances du même nom, publiées sans licence, d'après leur seul usage dans dust. Le code d'origine n'a pas été ouvert. Contrôle du décodeur : GBATEK.

Corrections apportées :
1. Longueur de `CpuSet` et `CpuFastSet` de l'ARM9 lue dans r2, et non r3.
2. Division `0x80000000 / -1` du BIOS (plantage).
3. Fonctions du BIOS ajoutées : `BitUnPack`, `LZ77` et `RL` en écriture 8 bits (deux processeurs), `Diff8` et `Diff16` (ARM9).
4. Micro : position de lecture bornée à la fin de l'image (plantage possible).

Changements pour compiler avec Rust stable :

5. `portable_simd` et `simd_div` remplacés par `emu_utils::simd` (tableaux vectorisés par le compilateur). Une division par zéro y donne 0.
6. `adt_const_params` remplacé par des paramètres `u8` : `code()` et `from_code()` sur chaque énumération (`const_param!` dans `engines_common.rs`).
7. `core::intrinsics::likely` et `unlikely` remplacés par `emu_utils::hint`.
8. `String::from_utf16le` remplacé par `char::decode_utf16`. Attributs `doc(cfg)` retirés.
9. Constantes AVX2 écrites en tableaux au lieu de `u64x4` et `u32x8`.
10. Option `nightly` de `proc-bitfield` retirée.

Ajout et réglages :

11. `render/soft-3d/src/threaded.rs` : rendu 3D dans un fil séparé, adapté de l'interface de bureau de dust. Si ce fil plante, l'image est abandonnée au lieu de bloquer le jeu.
12. `emu-utils` et `arm-decoder` sont des chemins locaux, options `jit`, `disasm` et `threaded` retirées.
13. `#![allow(warnings)]` en tête des caisses de dust, pour ne pas noyer les vérifications de PKLab.

14. Mise en veille (`HALTCNT` = 3) : l'image en cours se termine, puis `run` rend la main sans avancer tant qu'aucune interruption autorisée n'arrive sur l'ARM7. Réveil par le capot (`set_lid_closed`), les touches de `KEYCNT` ou les alarmes 1 et 2 de l'horloge (GBATEK). Les autres modes de `INT1` ne sont pas faits.
15. Image sautée en vitesse accélérée (`render/soft-2d/src/sync.rs`) : la 2D n'est pas dessinée, sauf l'écran A pendant une capture d'image. La 3D (`threaded.rs`) ne démarre alors que si une ligne est lue ; elle repart d'avance après deux images dessinées de suite.

16. Assembleur AArch64 de `cpu/interpreter/alu_utils` retiré : `lsl_reg` et `lsr_reg` comparaient le registre entier au lieu de l'octet bas, donc un décalage par 0x101 donnait 0 sur Apple Silicon. Le code Rust `all` le remplace ; un test le compare à l'assembleur x86 sur toutes les quantités de décalage.
17. `Emu::run_to_rest` : avance jusqu'à ce que l'ARM9 attende une interruption, au plus jusqu'à la fin de l'image (`RunOutput::Rested`). `run` termine ensuite l'image entamée.

Fonctions du BIOS non écrites : 12h, 13h et 15h. Elles lisent leurs données en appelant des fonctions du jeu, ce que le BIOS remplacé par dust ne sait pas faire.

Le format des états est propre à PKLab : les états faits avec dust d'origine ne se chargent pas.
Tests : `cargo test` dans `emu-utils` et `arm-decoder` ; fonctions du BIOS testées par `crates/pklab-emu/tests/nds.rs`.
