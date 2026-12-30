# PKLab - relais du 30/12/2026
Source: `C:\pkmn`; depot: `C:\pkmn\github`. Repondre en francais. Aucun push ni release.

## Derniere etape - maximisation Linux
- Commit local `d1fafb3`: la fenetre demande maintenant l'etat maximise sur tous les OS au lieu de Windows seul; test du `WindowBuilder` ajoute. Aucun changement SDL3.
- Verifie: fmt et clippy workspace Linux OK; `pklab-app --lib` Linux 56/56; Windows 53/53 et `cargo check -p pklab-app` OK. Python: 813 reussis, 0 echec, 1 ignore.
- NON verifie en vraie fenetre Linux: le gestionnaire de fenetres peut traiter la maximisation initiale comme une demande; aucun affichage Wayland/X11 reel.
- Probleme ouvert: `ctr::a_3ds_soul_link_lives_through_a_hunt_and_a_return` passe seul et dans le binaire coop entier, mais a echoue dans deux executions du workspace complet (avis attendu non trouve); cause inconnue. La suite complete n'est donc pas declaree verte sur cette etape.
- Prochaine action: examiner l'acceleration CPU 3DS Linux dans le code courant et choisir le prochain ecart independant, sans toucher au chantier manettes SDL3.

## Derniere etape - proxy et Discord Linux
- Commit local `b86487d` : proxy manuel GNOME lu via `gsettings`, bypass des hotes/IP CIDR et sockets Discord Snap/Vesktop ajoutees. Aucun nouveau crate ni changement a Cargo.lock; aucun push.
- Verifie sous Linux en conteneur isole: fmt 0, clippy 0, Rust workspace sequentiel 882 reussis, 0 echec, 27 ignores. Les deux tests proxy et le test Discord passent. La suite parallele a eu deux echecs intermittents dans `pklab-update`; les deux tests ont ensuite passe seuls, puis la suite complete a passe en sequentiel.
- Windows: `pklab-app --lib` 52/52, `pklab-net` proxy cible 1/1, fmt OK. Python: 813 reussis, 0 echec, 1 ignore.
- NON verifie sur vrai GNOME/Discord. Proxy automatique PAC, proxy authentifie et KDE non pris en charge; AppImage non reconstruite.
- Prochaine tranche: autres ecarts Linux, en preservant les fichiers manette du chantier SDL3; coordonner le focus manette avant modification.

## Derniere etape - accueil FR/EN/ES
- `site_pklab\index.html`, `fr\index.html`, `es\index.html`: noms mGBA/melonDS/Azahar remplaces par les coeurs integres PKLab; precision maintenue que le v1.1.0 public est anterieur aux coeurs 3DS/coop de la preview Windows locale.
- `site_pklab\css\home.css`: coop 3DS en vert et gras; boutons VirusTotal verts, texte sombre.
- Verifie: UTF-8/CRLF, 9 FAQ et JSON de demo par page; aucune ancienne marque d'emulateur dans les accueils; `python -B -m unittest discover -s tests`: 813 reussis, 0 echec, 1 ignore. Aucune previsualisation navigateur, NON teste en jeu. Les pages d'aide et demos historiques n'ont pas ete modifiees.
- Source verifiee: `rust/crates/pklab-play/src/cartridge.rs` ouvre les coeurs `pklab-emu` GB/GBA/DS/3DS; `play.rs::engine_of` garde les anciens identifiants pour compatibilite interne. Pages site locales hors depot; aucun push.

## Etat code et relais
- Commits locaux recents: `d1fafb3`, `2015025`, `b86487d`, `fcfa812` (parite Linux), `3656376` (manettes SDL3/Game Bar), `21b5f78` (demo accueil), `521c0b9` (coop 3DS). Aucune publication.
- Build Windows de la tranche manettes: `_3dstest\rust_exe_115z\PKLab.exe`, SHA-256 `6ce822a75445...`, envoye; physique Bluetooth/Game Bar NON verifie.
- Travail a preserver: SDL3 dans `C:\pkmn\rust`; `rust_miroir\rust\crates\pklab-app\src\routes.rs`; correctif natif melonDS dans `app\app.py`, `app\shiny4.py`, `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip`. Ne pas toucher sans demande.
- Tranche RED: aucune. Exes construits pour cette etape: aucun. Probleme site ouvert: captures contenant des noms/chemins personnels, a reexaminer avant publication.
- Prochaine etape precise: examiner l'acceleration CPU 3DS Linux dans `rust/crates/pklab-app/src` sans modifier les fichiers SDL3; focus manette reste a coordonner.
