# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — libellés de barre
- Le projecteur de l’étape 13/14 reste cadré sur les raccourcis `Maj + F1` et `F1`. Pour éviter le texte tassé constaté en anglais, les boutons affichent maintenant « Save state » / « Load state » (ES : « Guardar estado » / « Cargar estado »); leurs noms français et actions restent inchangés. Largeur des boutons fixe; les touches gardent leur place.
- Playwright `playwright_tuto` : **13/13**, 204,047 s; suite standard **813 tests, 0 échec, 1 ignoré**, 187,562 s; vérification ciblée dimensions/libellés FR/EN/ES, pyflakes et syntaxe JS : OK.
- Commit code local : `236a45e`. Pas de push/release.
- Build Rust isolé depuis `236a45e` avec `cargo build --release --locked --offline -p pklab-app` (**4 min 24 s**), staging neuf `D:\PKLabRustTarget\build_236a45e`. ZIP : `testzip=None`, **3 803 entrées**.
- Exe `C:\pkmn\_3dstest\rust_exe_113z\PKLab.exe`, 57 211 995 octets, SHA-256 `7135B9FA36E7EFF1E51A8F1EEE2BBF30117F3C60BAD7AB29B69BF9E946F0B9C7`; envoyé par LocalSend : **ENVOYÉ** à Handsome Raspberry.

## Testé / NON testé
- Testé dans Chromium : spotlight, raccourcis, libellés FR/EN/ES, largeur fixe et non-débordement; suite standard, Playwright, pyflakes, syntaxe JS et archive.
- NON testé en exécution pywebview/jeu : l’exe n’a pas été lancé afin de ne pas gêner la session PKLab de l’utilisateur. Pas de test manette physique.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- `C:\pkmn\_3dstest\rust_exe_113z\PKLab.exe` — SHA-256 court `7135b9fa36e7`, archive validée et envoyé.

## Problèmes ouverts
- Exe non lancé en pywebview/jeu; aucun test manuel de manette.

## Prochaine étape
- Quand la session utilisateur sera terminée et le PC inactif selon `agents\emulateurs_tests.md`, vérifier l’exe avec `page_fen.py`; ne fermer ni remplacer aucun exe utilisateur.
