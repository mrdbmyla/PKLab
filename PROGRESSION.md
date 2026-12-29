# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — spotlight raccourcis
- Le projecteur de l’étape 13/14 cible maintenant uniquement la ligne des touches des deux boutons d’état rapide (`Maj + F1` et `F1`), pas leurs libellés d’action. Les boutons conservent leurs actions; les raccourcis sont visibles, exposés par `aria-keyshortcuts` et traduits FR/EN/ES. Capture du tuto mise à jour.
- Suite standard : **813 tests, 0 échec, 1 ignoré**, 188,384 s. Playwright `playwright_tuto` : **13/13**, 204,848 s; test ciblé et contrôle du rectangle après transition également OK. Pyflakes et `node --check` : OK.
- Commit code local : `86e3c9a`. Pas de push/release.
- L’illustration statique `data/tuto/jeu.png` affiche les deux badges dans la zone éclairée. L’image du test après la transition confirme que le projecteur tombe sur la ligne de touches.
- Build Rust isolé depuis `86e3c9a` avec `cargo build --release --locked --offline -p pklab-app` (**4 min 25 s**), staging neuf `D:\PKLabRustTarget\build_86e3c9a` pour préserver `propre_src`/`propre_res`. ZIP : `testzip=None`, **3 803 entrées**; ressources attendues actualisées.
- Exe `C:\pkmn\_3dstest\rust_exe_112z\PKLab.exe`, 57 211 289 octets, SHA-256 `EB6B2E84E4F1A07EEEE575716D4469330F61C66A82F229AA675CF9FB3E78B94B`; envoyé par LocalSend : **ENVOYÉ** à Handsome Raspberry.

## Testé / NON testé
- Testé : spotlight et bornes réelles de ses touches dans Chromium; raccourcis et attributs accessibles; traduction FR/EN/ES; suite standard, Playwright, pyflakes et syntaxe JS.
- NON testé dans pywebview ou en jeu : deux processus PKLab utilisateur (`exe_909facb`) sont actifs; ne pas lancer d’exe d’essai avant leur fermeture. Pas de test manette physique.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- `C:\pkmn\_3dstest\rust_exe_112z\PKLab.exe` — SHA-256 court `eb6b2e84e4f1`, archive validée et envoyé.

## Problèmes ouverts
- L’exe n’a pas été lancé dans pywebview : deux processus PKLab utilisateur `exe_909facb` sont encore actifs.

## Prochaine étape
- Quand les processus PKLab utilisateur ne tournent plus, vérifier l’exe avec `page_fen.py` après le contrôle d’inactivité exigé; ne fermer ni remplacer aucun exe utilisateur.
