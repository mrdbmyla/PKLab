# PKLab - relais du 30/12/2026
Source: `C:\pkmn`; depot: `C:\pkmn\github`. Repondre en francais. Aucun push ni release.

## Derniere etape - focus manette Linux
- Commit local `2ea29e2`: la fenêtre Tao fournit l'état initial et les événements `Focused`; `Stage` le partage avec le thread pads. Les masques manette sont à zéro hors focus et les raccourcis sont aussi bloqués. Aucun changement dans `pads/native.rs` ni `pads/sdl.rs`.
- Tests: Linux conteneur `pklab-app --lib` 58/58, `cargo clippy --workspace --all-targets -D warnings` et fmt OK; Windows `pklab-app --lib` 55/55. Python: 813 réussis, 0 échec, 1 ignoré.
- NON vérifié: vraie fenêtre WebKitGTK/Wayland/X11, manette physique et comportement en jeu; pas de build AppImage ni de test Rust workspace complet.
- Coordination SDL3: status git propre avant commit, empreintes source/dépôt identiques et aucun worktree additionnel listé; les sessions actives ne sont pas consultables par les outils disponibles. La demande « continue » a été suivie; rester vigilant au prochain changement partagé.
- Prochaine étape: valider l'aller-retour de focus dans une session Linux graphique avec une manette, puis lancer la suite Rust workspace séquentielle.

## Etape precedente - zoom Linux et politique CPU
- Commit local `b269722`: Wry ne prend pas en charge les raccourcis natifs zoom sur Linux; `zoom.js` les implémente avec Ctrl+plus/moins/0 et Ctrl+molette via `WebView::zoom`, échelle 50–200 %, mémorisée dans le profil WebView. Le message IPC est validé côté Rust.
- L'optimisation `fast_cores` est propre à Windows (efficiency class + power throttling). Pas de pinning Linux ajouté: `sched_setaffinity` est par thread et l'affinité réelle peut être réduite par les cgroups; le planificateur garde sa politique.
- Vérifié: Linux `pklab-app --lib` 57/57, clippy workspace et fmt OK; Windows 54/54 et `cargo check -p pklab-app` OK. Playwright `tests/playwright_rust_zoom.py` et pyflakes OK. Python suite: 813 réussis, 0 échec, 1 ignoré.
- NON vérifié: zoom réel dans WebKitGTK/une fenêtre Linux; le test Playwright vérifie les événements et les messages IPC simulés, pas le rendu natif. AppImage non reconstruite. La suite workspace Rust n'est pas entièrement verte: le test coop 3DS intermittent passe seul, mais a échoué deux fois dans le workspace complet.
- Prochaine action: focus manette repris dans le commit `2ea29e2`; vérifier avec une fenêtre Linux réelle.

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
- Commits locaux recents: `2ea29e2`, `b8761cb`, `b269722`, `d1fafb3`, `9bbae1c`, `2015025`, `b86487d`, `fcfa812` (parite Linux), `3656376` (manettes SDL3/Game Bar), `21b5f78` (demo accueil), `521c0b9` (coop 3DS). Aucune publication.
- Build Windows de la tranche manettes: `_3dstest\rust_exe_115z\PKLab.exe`, SHA-256 `6ce822a75445...`, envoye; physique Bluetooth/Game Bar NON verifie.
- Travail a preserver: SDL3 dans `C:\pkmn\rust`; `rust_miroir\rust\crates\pklab-app\src\routes.rs`; correctif natif melonDS dans `app\app.py`, `app\shiny4.py`, `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip`. Ne pas toucher sans demande.
- Tranche RED: aucune. Exes construits pour cette etape: aucun. Probleme site ouvert: captures contenant des noms/chemins personnels, a reexaminer avant publication.
- Prochaine etape precise: tester la perte et la reprise de focus avec une manette sous Linux graphique, puis suite Rust workspace sequentielle.
