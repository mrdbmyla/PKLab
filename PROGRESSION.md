# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — tutoriel et commandes manette
- Correctifs tutoriel, thème et commandes manette committés localement : `1d5bc4f`. Pas de push/release.
- En fin de tutoriel, « Touches et écrans » est visible et ouvre le panneau Rust en FR/EN/ES quand une partie est active; sinon le bouton indique où le retrouver. « À toi » est masqué sans consigne. Le fond neuf est bleu, sans remplacer les préférences enregistrées. Les commandes manette utilisent des pictogrammes accessibles Xbox/PlayStation.
- Suite standard : **813 tests, 0 échec, 1 ignoré**, 186,891 s. Playwright ciblés : `playwright_tuto` **12/12**, `playwright_library` **7/7**, `playwright_order` **12/12**. Captures Tuto/ordre redirigées en temporaire. Pyflakes et `node --check` sur les scripts modifiés : OK.
- `cargo build --release --locked --offline -p pklab-app` réussi depuis `C:\pkmn\github\rust` en 4 min 46 s; `rust/target` retiré ensuite. Premier essai depuis la racine échoué avant compilation (pas de `Cargo.toml`).
- Aucun paquet nouvellement construit ou envoyé : `_3dstest\propre_d.py` supprime les répertoires staging fixes `D:\PKLabRustTarget\propre_src` et `propre_res`, déjà présents. Le paquet `rust_exe_110z` est antérieur à `1d5bc4f`.

## Testé / NON testé
- Testé : comportement du tutoriel, bouton/panneau réel dans Chromium, petites tailles, langues FR/EN/ES, thème neuf et préférences, symboles manette Xbox/PlayStation, suite standard, lint, syntaxe JS et compilation Rust.
- NON testé dans un paquet Rust reconstruit, une fenêtre pywebview ou en jeu; pas de test avec manette physique.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- Dernier paquet antérieur : `C:\pkmn\_3dstest\rust_exe_110z\PKLab.exe` — SHA-256 court `9874481b815d`, testé et envoyé avant `1d5bc4f`. Aucun nouvel exe final.

## Problèmes ouverts
- Le panneau modifié n’a pas encore été testé dans un paquet Rust autonome. Le staging de `propre_d.py` doit être isolé sans effacer les dossiers préexistants.

## Prochaine étape
- Préparer un staging dédié non destructif pour empaqueter le commit `1d5bc4f`, puis vérifier `page_fen.py`/`demandes_fen.py` sur l’exe empaqueté sans `PKLAB_RES_DIR`; émulateur seulement selon `agents\emulateurs_tests.md`.
