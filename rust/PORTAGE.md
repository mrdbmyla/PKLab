# Portage de PKLab en Rust

Mission : `C:\pkmn\PROMPT_RUST.md`. États possibles : à faire, porté, vérifié, abandonné (avec raison).

## Référence Python (24/12/2026)
`python -B -m unittest discover -s tests` : 796 tests OK, 1 ignoré, 317 s. Dépôt propre à ab51f2f.

## Outils
- Rust 1.100.1 stable, hôte `x86_64-pc-windows-gnu` (rustup, empreinte vérifiée). Pas de compilateur Microsoft ni de droits administrateur sur ce PC.
- WinLibs GCC 16.2.0 MSVCRT (winget, portée utilisateur) : `dlltool`, `gcc`, `gdb`.
- `target` hors du dépôt : `CARGO_TARGET_DIR=C:\pkmn\_3dstest\rust_target\<nom>`.

## Étape 0 : cœurs d'émulation

| Console | Candidat | Résultat | Décision |
|---|---|---|---|
| GBA | `portlandhodl/rgba` 7fcca2e (MPL-2.0) + correctif | 5 jeux FR sur 5 : vraie sauvegarde chargée, équipe lue en RAM (sommes justes), images correctes, 755 à 1 893 i/s, quatre instances sans perte | Pressenti, porte de validation non terminée |
| GB/GBC | `portlandhodl/rgba` 7fcca2e + correctif | Or, Argent, Cristal FR : équipe lue en RAM, 2 216 à 2 797 i/s, quatre instances | Pressenti, porte de validation non terminée |
| GBA | `michelhe/rustboyadvance-ng` 1f159f5 (MIT) | NON essayé (première compilation arrêtée faute de `dlltool`) | À comparer |
| DS | `kelpsyberry/dust` 76d79f2 (GPL-3.0), `LouisMareau/pipit` 144598e (MIT) | En cours | |
| 3DS | `fearkov/zakuro` 14e5786 (MIT) | En cours | |

### Correctif rgba
Défaut d'origine : `Gb::schedule`, `Gb::with_timing` et leurs équivalents GBA recopient dans `cpu.next_event` une valeur périmée de `Timing::next_event` (i32::MAX après un passage d'événements). Le GBC se bloque dès le démarrage d'Or, d'Argent et de Cristal. mGBA partage un seul pointeur et n'a pas ce défaut.
Correction : `timing.set_next_event(self.cpu.next_event)` avant chaque `schedule` et `with_timing`. Copie corrigée : `_3dstest\rust_proto\rgba_fix`. Tests d'origine toujours OK.
Écarté avant de trouver : file perdue pendant `mem::take`, boucle HDMA. Preuve obtenue avec `gdb -p` : `timer_event` recevait un retard de 2 147 472 905 cycles.

### Licences
- `fearkov/3dsrecomp` (recompilateur de Zakuro) n'a aucun fichier de licence au 24/12/2026 : ne pas l'intégrer ni le distribuer tel quel. Zakuro dépend de sa caisse `recomp-abi`.
- azahar-emu/azahar#2667 (tas 3DS non exposé en libretro) est toujours ouvert au 24/12/2026.

### NON testé pour GB/GBA
ROM de test publiques, marche, combat, sauvegarde dans le jeu puis relecture par mGBA et par l'éditeur, comparaison RAM à mGBA à entrées identiques, son, horloge, ROM randomisées, relecture des états mGBA `.ss1`, vitesse de mGBA mesurée sur le même banc.

## Étape 0 : fenêtre
Décision : `wry` 0.58 + `tao` 0.38 + `axum` 0.8. Option écartée : Tauri 2.

| Mesure (24/12/2026, `pklab.html` réelle, fenêtre cachée) | wry + axum | Tauri 2 + axum |
|---|---|---|
| Exe | 1,7 Mo | 6,6 Mo |
| Mémoire privée, WebView2 compris | 502 à 531 Mo | 492 à 527 Mo |
| Page prête, 5 essais alternés après un premier | 7,9 à 20,0 s, médiane 8,7 | 6,0 à 14,7 s, médiane 11,6 |

- Critère : mémoire équivalente, temps non départageables ; la page n'utilise que HTTP, donc le pont et le paquet Tauri ne servent à rien ici, et l'exe est plus petit.
- Temps NON représentatifs : quatre portages compilaient en même temps. Le relevé wry compte en plus 300 ms d'attente ajoutés par l'essai. À remesurer au calme contre la version Python.
- Piège : avec GCC, `WebView2Loader.dll` doit être à côté de l'exe (sinon code 3221225781). Tauri la copie, pas wry : à fournir à la livraison.
- Bancs : `_3dstest/rust_proto/fenetre/essai.py` (compilation), `mesure.py` (mesure).
- NON testé : fenêtre visible, boîtes de dialogue de fichiers, agrandissement, icône, fermeture, Linux (WebKitGTK), appels `/api` réels (réponses vides dans l'essai).

## Briques Rust
| Brique | État | Preuve | NON testé |
|---|---|---|---|
| `pklab-data::pyrand` (hasard de Python) | vérifié | 16 graines x 400 opérations identiques à Python 3.11.9 (`tests/python_oracle.rs`) | graine entière au-delà de 64 bits ou négative (non utilisée) |
| `pklab-data::pyjson` (`json.dumps`) | vérifié | plus de 5 000 décimaux et 4 documents identiques | texte `-0` ou entier de plus de 64 bits lu depuis un JSON |

Vérifications : `python C:\pkmn\rust\cargo.py check` (fmt, clippy, tests). Références régénérées par `rust/oracle/`.

## Modules Python
Répartition provisoire, à ajuster pendant le portage. 113 modules.

| Module | Lignes | Destination | État | Preuve ou raison |
|---|---|---|---|---|
| `app.py` | 8317 | pklab-app | à faire | |
| `azahar_moves.py` | 17 | pklab-live | à faire | |
| `azahar_reader.py` | 709 | pklab-live | à faire | |
| `azahar_screens.py` | 142 | pklab-live | à faire | |
| `azahar_setup.py` | 99 | pklab-live | à faire | |
| `build_fiche_data.py` | 239 | pklab-data | à faire | |
| `build_gen6_data.py` | 68 | pklab-data | à faire | |
| `build_gen7_data.py` | 64 | pklab-data | à faire | |
| `build_i18n.py` | 184 | pklab-data | à faire | |
| `build_strat_sets.py` | 225 | pklab-rom | à faire | |
| `bw2_coop_actor.py` | 438 | pklab-net | à faire | |
| `bw2_coop_live.py` | 226 | pklab-net | à faire | |
| `bw2_coop_nameplate.py` | 785 | pklab-net | à faire | |
| `bw2_coop_party.py` | 280 | pklab-net | à faire | |
| `bw2_coop_patch.py` | 195 | pklab-rom | à faire | |
| `bw2_coop_rom.py` | 242 | pklab-rom | à faire | |
| `bw2_coop_story.py` | 117 | pklab-net | à faire | |
| `capture.py` | 556 | pklab-app | à faire | |
| `check_release.py` | 162 | pklab-app | à faire | |
| `coop_any.py` | 145 | pklab-net | à faire | |
| `coop_battle_stream.py` | 567 | pklab-relay | à faire | |
| `coop_collision.py` | 135 | pklab-net | à faire | |
| `coop_ctr_walk.py` | 240 | pklab-net | à faire | |
| `coop_dialogue_any.py` | 84 | pklab-net | à faire | |
| `coop_dialogue_ds.py` | 222 | pklab-net | à faire | |
| `coop_direct.py` | 447 | pklab-net | à faire | |
| `coop_ds_walk.py` | 760 | pklab-net | à faire | |
| `coop_maps.py` | 232 | pklab-net | à faire | |
| `coop_mgba.py` | 171 | pklab-net | à faire | |
| `coop_overlay_any.py` | 264 | pklab-net | à faire | |
| `coop_soul_link.py` | 223 | pklab-relay | à faire | |
| `coop_spectate_store.py` | 97 | pklab-relay | à faire | |
| `coop_spectator.py` | 391 | pklab-net | à faire | |
| `coop_sprites.py` | 207 | pklab-net | à faire | |
| `coop_stream.py` | 262 | pklab-relay | à faire | |
| `coop_talk.py` | 89 | pklab-net | à faire | |
| `coop_trade_any.py` | 566 | pklab-net | à faire | |
| `coop_trade_dialogue.py` | 963 | pklab-net | à faire | |
| `coop_trade_files.py` | 485 | pklab-net | à faire | |
| `coop_trade_live.py` | 277 | pklab-net | à faire | |
| `coop_trade_store.py` | 124 | pklab-relay | à faire | |
| `crash_report.py` | 106 | pklab-app | à faire | |
| `ctr_avatar.py` | 290 | pklab-live | à faire | |
| `ctr_field.py` | 363 | pklab-live | à faire | |
| `ctr_hero.py` | 992 | pklab-live | à faire | |
| `ctr_maps.py` | 358 | pklab-live | à faire | |
| `ctr_rom.py` | 610 | pklab-rom | à faire | |
| `discord_presence.py` | 161 | pklab-app | à faire | |
| `ds_water.py` | 125 | pklab-live | à faire | |
| `engine.py` | 237 | pklab-data | à faire | |
| `games.py` | 72 | pklab-data | à faire | |
| `games_gen3.py` | 34 | pklab-data | à faire | |
| `gen2_maps.py` | 185 | pklab-live | à faire | |
| `gen3_engine.py` | 25 | pklab-data | à faire | |
| `gen3_maps.py` | 586 | pklab-live | à faire | |
| `gen4_maps.py` | 922 | pklab-live | à faire | |
| `gen5_maps.py` | 536 | pklab-live | à faire | |
| `hardcore.py` | 482 | pklab-rom | à faire | |
| `i18n.py` | 71 | pklab-data | à faire | |
| `level_cap_ctr.py` | 296 | pklab-rom | à faire | |
| `level_cap_ds.py` | 418 | pklab-rom | à faire | |
| `level_cap_gb.py` | 293 | pklab-rom | à faire | |
| `make_update.py` | 57 | pklab-app | à faire | |
| `map_worker.py` | 47 | pklab-live | à faire | |
| `melon_depth.py` | 490 | pklab-live | à faire | |
| `melon_layout.py` | 91 | pklab-live | à faire | |
| `melon_screens.py` | 156 | pklab-live | à faire | |
| `melonds_runtime.py` | 82 | pklab-app | à faire | |
| `melonds_states.py` | 235 | pklab-save | à faire | |
| `memecrypto.py` | 191 | pklab-save | à faire | |
| `mon_stats.py` | 37 | pklab-data | à faire | |
| `mon_weights.py` | 54 | pklab-data | à faire | |
| `nature_ctr.py` | 110 | pklab-rom | à faire | |
| `nature_ds.py` | 176 | pklab-rom | à faire | |
| `nature_gb.py` | 79 | pklab-rom | à faire | |
| `nds_gfx.py` | 92 | pklab-data | à faire | |
| `nds_mem.py` | 102 | pklab-live | à faire | |
| `nds_reader.py` | 977 | pklab-live | à faire | |
| `nds_rebuild.py` | 476 | pklab-rom | à faire | |
| `nitro3d.py` | 313 | pklab-data | à faire | |
| `osdep.py` | 642 | pklab-app | à faire | |
| `paths.py` | 91 | pklab-app | à faire | |
| `pokedata.py` | 1829 | pklab-data | à faire | |
| `randomizer.py` | 2026 | pklab-rom | à faire | |
| `randomizer_ctr.py` | 815 | pklab-rom | à faire | |
| `randomizer_gen2.py` | 1456 | pklab-rom | à faire | |
| `randomizer_gen3.py` | 1267 | pklab-rom | à faire | |
| `randomizer_gen4.py` | 1197 | pklab-rom | à faire | |
| `randomizer_gen6.py` | 1039 | pklab-rom | à faire | |
| `randomizer_gen7.py` | 838 | pklab-rom | à faire | |
| `randomizer_output.py` | 11 | pklab-rom | à faire | |
| `rom_finder.py` | 254 | pklab-rom | à faire | |
| `save_convert.py` | 306 | pklab-save | à faire | |
| `save_copies.py` | 250 | pklab-save | à faire | |
| `save_editor.py` | 1764 | pklab-save | à faire | |
| `save_gen2.py` | 622 | pklab-save | à faire | |
| `save_gen6.py` | 524 | pklab-save | à faire | |
| `save_gen7.py` | 228 | pklab-save | à faire | |
| `save_repair.py` | 924 | pklab-save | à faire | |
| `shiny4.py` | 801 | pklab-live | à faire | |
| `shiny4_azahar.py` | 470 | pklab-live | à faire | |
| `shiny_patch.py` | 385 | pklab-rom | à faire | |
| `social_client.py` | 449 | pklab-net | à faire | |
| `social_coop.py` | 557 | pklab-relay | à faire | |
| `social_crash.py` | 95 | pklab-relay | à faire | |
| `social_messages.py` | 164 | pklab-relay | à faire | |
| `social_progress.py` | 179 | pklab-relay | à faire | |
| `social_relay.py` | 722 | pklab-relay | à faire | |
| `soul_link.py` | 210 | pklab-net | à faire | |
| `tracker.py` | 861 | pklab-live | à faire | |
| `ui_backgrounds.py` | 214 | pklab-app | à faire | |
| `updater.py` | 494 | pklab-app | à faire | |
| `win_notify.py` | 67 | pklab-app | à faire | |
