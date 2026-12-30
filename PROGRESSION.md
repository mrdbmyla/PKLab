# PKLab - relais du 30/12/2026
Source: `C:\pkmn`; depot: `C:\pkmn\github`. Repondre en francais. Aucun push ni release.

## Derniere etape - diagnostic focus manette Linux
- Aucun code `pads*` modifié : impossible de vérifier qu'un agent SDL3 n'est plus actif; aucun worktree additionnel et dépôt sans modifications locales observés, mais cela ne prouve pas l'absence d'une session active.
- Écart confirmé par lecture : `pads/native.rs::Reader::read` (Gilrs, Linux) transmet les boutons tenus sans consulter le focus; `pads/sdl.rs::Reader::read` (SDL3, Windows) vide les entrées quand `in_front()` est faux et supprime aussi les raccourcis au retour au premier plan. `PadDesk::mask` ne filtre pas le focus, seuls les raccourcis utilisent `Stage::shortcut_focus`.
- Docs consultées : gilrs 0.11.2 et Tao 0.38.0; le focus du widget GTK n'est pas à lui seul une preuve que la fenêtre de premier plan est PKLab. `GtkWindow::is_active` existe, mais il faut établir un indicateur sûr pour le thread des pads et un test avant tout correctif.
- Vérifications de l'étape précédente inchangées : Python 813 réussis, 0 échec, 1 ignoré; les fichiers de tests et Rust sont intacts. NON testé en jeu/Linux réel.
- Prochaine action : coordonner explicitement la fin du chantier SDL3; ensuite concevoir un test de perte/retour de focus et modifier en tranche coordonnée `pads.rs`, `pads/native.rs` et l'intégration GTK de `linux.rs`.

## Etape precedente - zoom Linux et politique CPU
- Commit local `b269722`: Wry ne prend pas en charge les raccourcis natifs zoom sur Linux; `zoom.js` les implémente avec Ctrl+plus/moins/0 et Ctrl+molette via `WebView::zoom`, échelle 50–200 %, mémorisée dans le profil WebView. Le message IPC est validé côté Rust. Aucun fichier manette SDL3 modifié.
- L'optimisation `fast_cores` est propre à Windows (efficiency class + power throttling). Pas de pinning Linux ajouté: `sched_setaffinity` est par thread et l'affinité réelle peut être réduite par les cgroups; le planificateur garde sa politique.
- Vérifié: Linux `pklab-app --lib` 57/57, clippy workspace et fmt OK; Windows 54/54 et `cargo check -p pklab-app` OK. Playwright `tests/playwright_rust_zoom.py` et pyflakes OK. Python suite: 813 réussis, 0 échec, 1 ignoré.
- NON vérifié: zoom réel dans WebKitGTK/une fenêtre Linux; le test Playwright vérifie les événements et les messages IPC simulés, pas le rendu natif. AppImage non reconstruite. La suite workspace Rust n'est pas entièrement verte: le test coop 3DS intermittent passe seul, mais a échoué deux fois dans le workspace complet.
- Prochaine action: coordonner le chantier SDL3 avant d'inspecter/modifier le focus manette Linux; ne pas éditer `rust/crates/pklab-app/src/pads*` tant que le chevauchement n'est pas levé.

## Etape precedente - maximisation Linux
- Commit local `d1fafb3`: la fenetre demande maintenant l'etat maximise sur tous les OS au lieu de Windows seul; test du `WindowBuilder` ajoute. Aucun changement SDL3.
- Verifie: fmt et clippy workspace Linux OK; `pklab-app --lib` Linux 56/56; Windows 53/53 et `cargo check -p pklab-app` OK. Python: 813 reussis, 0 echec, 1 ignore.
- NON verifie en vraie fenetre Linux: le gestionnaire de fenetres peut traiter la maximisation initiale comme une demande; aucun affichage Wayland/X11 reel.
- Probleme ouvert: `ctr::a_3ds_soul_link_lives_through_a_hunt_and_a_return` passe seul et dans le binaire coop entier, mais a echoue dans deux executions du workspace complet (avis attendu non trouve); cause inconnue. La suite complete n'est donc pas declaree verte sur cette etape.
- Prochaine action: examiner l'acceleration CPU 3DS Linux dans le code courant et choisir le prochain ecart independant, sans toucher au chantier manettes SDL3.

## Etape precedente - proxy et Discord Linux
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
- Commits locaux recents: `b269722`, `d1fafb3`, `9bbae1c`, `2015025`, `b86487d`, `fcfa812` (parite Linux), `3656376` (manettes SDL3/Game Bar), `21b5f78` (demo accueil), `521c0b9` (coop 3DS). Aucune publication.
- Build Windows de la tranche manettes: `_3dstest\rust_exe_115z\PKLab.exe`, SHA-256 `6ce822a75445...`, envoye; physique Bluetooth/Game Bar NON verifie.
- Travail a preserver: SDL3 dans `C:\pkmn\rust`; `rust_miroir\rust\crates\pklab-app\src\routes.rs`; correctif natif melonDS dans `app\app.py`, `app\shiny4.py`, `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip`. Ne pas toucher sans demande.
- Tranche RED: aucune. Exes construits pour cette etape: aucun. Probleme site ouvert: captures contenant des noms/chemins personnels, a reexaminer avant publication.
- Prochaine etape precise: coordonner la fin du chantier SDL3 avant toute modification des fichiers `pads*`.
