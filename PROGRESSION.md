# PKLab - relais du 30/12/2026
Source: `C:\pkmn`; depot: `C:\pkmn\github`. Repondre en francais. Aucun push ni release.

## Derniere etape - accueil FR/EN/ES
- `site_pklab\index.html`, `fr\index.html`, `es\index.html`: noms mGBA/melonDS/Azahar remplaces par les coeurs integres PKLab; precision maintenue que le v1.1.0 public est anterieur aux coeurs 3DS/coop de la preview Windows locale.
- `site_pklab\css\home.css`: coop 3DS en vert et gras; boutons VirusTotal verts, texte sombre.
- Verifie: UTF-8/CRLF, 9 FAQ et JSON de demo par page; aucune ancienne marque d'emulateur dans les accueils; `python -B -m unittest discover -s tests`: 813 reussis, 0 echec, 1 ignore. Aucune previsualisation navigateur, NON teste en jeu. Les pages d'aide et demos historiques n'ont pas ete modifiees.
- Source verifiee: `rust/crates/pklab-play/src/cartridge.rs` ouvre les coeurs `pklab-emu` GB/GBA/DS/3DS; `play.rs::engine_of` garde les anciens identifiants pour compatibilite interne. Pages site locales hors depot; aucun push.

## Etat code et relais
- Commits locaux recents: `fcfa812` (parite Linux), `3656376` (manettes SDL3/Game Bar), `21b5f78` (demo accueil), `521c0b9` (coop 3DS). Aucune publication.
- Build Windows de la tranche manettes: `_3dstest\rust_exe_115z\PKLab.exe`, SHA-256 `6ce822a75445...`, envoye; physique Bluetooth/Game Bar NON verifie.
- Travail a preserver: SDL3 dans `C:\pkmn\rust`; `rust_miroir\rust\crates\pklab-app\src\routes.rs`; correctif natif melonDS dans `app\app.py`, `app\shiny4.py`, `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip`. Ne pas toucher sans demande.
- Tranche RED: aucune. Exes construits pour cette etape: aucun. Probleme site ouvert: captures contenant des noms/chemins personnels, a reexaminer avant publication.
- Prochaine etape precise: continuer proxy systeme Linux et sockets Discord Snap/Vesktop dans `rust/crates/pklab-net/src/net.rs` et `rust/crates/pklab-app/src/discord.rs`, sans modifier les fichiers SDL3.