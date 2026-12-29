# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — paquet Rust Controls and screens
- Rebuild Rust release depuis `2a864bc` avec `cargo build --release --locked --offline -p pklab-app` (3 min 06 s); paquet corrigé `C:\pkmn\_3dstest\rust_exe_110z\PKLab.exe`.
- Ajout au paquet des ressources suivies absentes de l’ancien exe de base : `data/tuto.css`, `data/tuto.js`, `data/tuto/biblio.png`, `data/tuto/jeu.png`. Archive valide, 57 203 817 octets, SHA-256 court `9874481b815d`.
- Fixture Playwright réparé : `playwright_order.py` initialise le marqueur de session avant le chargement pour que le thème explicitement demandé ne soit pas randomisé.
- Tests Rust embarqués via `page_fen.py` : **118/118**, zéro échec/erreur; aucun fichier absent signalé. Suite standard : **814 tests OK, 1 ignoré**. Pyflakes sur le fichier modifié : OK.
- Exe Rust envoyé par LocalSend à Handsome Raspberry, hash court `9874481b815d`. L’exe Python précédent `exe_909facb` avait été envoyé par erreur dans l’étape antérieure.
- Commit du fixture : `15bddee`. Pas de push/release.

## Testé / NON testé
- Testé : archive ZIP, ressources du tutoriel et présence de `.dsm-menu-label`; interface Rust complète sur l’exe empaqueté, sans `PKLAB_RES_DIR`; suite Python.
- NON testé en jeu : rendu visuel du menu dans une vraie fenêtre pywebview avec jeu actif; `demandes_fen.py` non exécuté.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- `C:\pkmn\_3dstest\rust_exe_110z\PKLab.exe` — SHA-256 court `9874481b815d`, testé et envoyé.

## Problèmes ouverts
- Rendu visuel du menu dans l’exe/pywebview avec un jeu actif non vérifié.

## Prochaine étape
- Tester le rendu du menu Controls and screens dans l’exe Rust sur une copie de jeu, via `_3dstest\rust_proto\app\demandes_fen.py`, sans toucher à `FINAL`.
