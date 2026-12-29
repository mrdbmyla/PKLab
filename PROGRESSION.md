# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — exe Rust envoyé
- Correctifs tutoriel, thème et commandes manette committés localement : `1d5bc4f`; validation/handoff : `0ee1f6f`. Pas de push/release.
- En fin de tutoriel, « Touches et écrans » est visible et ouvre le panneau Rust en FR/EN/ES quand une partie est active; sinon le bouton indique où le retrouver. « À toi » est masqué sans consigne. Le fond neuf est bleu, sans remplacer les préférences enregistrées. Les commandes manette utilisent des pictogrammes accessibles Xbox/PlayStation.
- Suite standard : **813 tests, 0 échec, 1 ignoré**, 186,891 s. Playwright ciblés : `playwright_tuto` **12/12**, `playwright_library` **7/7**, `playwright_order` **12/12**. Captures Tuto/ordre redirigées en temporaire. Pyflakes et `node --check` sur les scripts modifiés : OK.
- Paquet reconstruit de façon isolée depuis HEAD `0ee1f6f` avec `cargo build --release --locked --offline -p pklab-app` (**4 min 24 s**). ZIP : `testzip=None`, **3 803 entrées**; seules ressources attendues modifiées (`pklab.html`, `data/tuto.css`, `data/tuto.js`, `manifest.json`).
- Exe `C:\pkmn\_3dstest\rust_exe_111z\PKLab.exe`, 57 209 313 octets, SHA-256 court `dc1041556c27`, envoyé par LocalSend : **ENVOYÉ** à Handsome Raspberry.

## Testé / NON testé
- Testé : comportement du tutoriel, bouton/panneau réel dans Chromium, petites tailles, langues FR/EN/ES, thème neuf et préférences, symboles manette Xbox/PlayStation, suite standard, lint, syntaxe JS, compilation Rust et intégrité ZIP du nouvel exe.
- NON testé à l’exécution dans une fenêtre pywebview ou en jeu; pas de test avec manette physique. `page_fen.py` et `demandes_fen.py` non lancés : deux processus PKLab de l’utilisateur (anciens `exe_909facb`) tournaient; les règles interdisent de lancer le nouvel exe pendant ce temps.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- `C:\pkmn\_3dstest\rust_exe_111z\PKLab.exe` — SHA-256 court `dc1041556c27`, archive validée et envoyé.

## Problèmes ouverts
- Le nouvel exe n’a pas été lancé dans pywebview, car les deux processus PKLab de l’utilisateur étaient actifs pendant l’étape.

## Prochaine étape
- Quand les anciens processus PKLab ne tournent plus, vérifier le rendu du panneau dans le nouvel exe avec `page_fen.py` (et jeu seulement si requis), après contrôle 60 s d’inactivité, sans fermer ni remplacer un exe utilisateur.
