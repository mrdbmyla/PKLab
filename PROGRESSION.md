# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — boutons d’état rapide
- Cause confirmée par Chromium : le badge de raccourci absolu recouvrait de 7 px la deuxième ligne du libellé FR. Le badge est maintenant dans le flux vertical normal; le libellé reste entier sur une ligne, a une priorité visuelle plus nette, et les boutons prennent leur largeur intrinsèque. Barre de 48 px, actions et raccourcis inchangés.
- Playwright `playwright_tuto` : **13/13**, 206,425 s; suite standard **813 tests, 0 échec, 1 ignoré**, 187,379 s; libellés, séparation et absence de débordement à 900/1024/1600/1701/1920 px vérifiés. Pyflakes OK.
- Détecteur Impeccable : aucune alerte sur les boutons; les avertissements sont dans d’autres zones du fichier.
- Commit code local : `959cb5b`; documentation et connaissance : `38cd9b4`. Pas de push/release.
- Build Rust isolé depuis HEAD `38cd9b4` avec `cargo build --release --locked --offline -p pklab-app` (**4 min 24 s**), staging `D:\\PKLabRustTarget\\build_959cb5b`. Archive ZIP : `testzip=None`, **3 803 entrées**.
- Exe `C:\\pkmn\\_3dstest\\rust_exe_114z\\PKLab.exe`, 57 211 202 octets, SHA-256 `7B63E09112A47F992B04F8BBE55CF98FDA52ECE2B96AE44D371ADDCB2A983BBF`; envoyé à Handsome Raspberry : **ENVOYÉ**.

## Testé / NON testé
- Testé dans Chromium : séparations libellé/badge, présence des libellés FR/EN/ES et absence de débordement à 900–1920 px; suite standard, Playwright et pyflakes.
- NON testé en exécution pywebview/jeu : deux processus PKLab utilisateur sont encore actifs; pas de test manuel.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- `C:\pkmn\_3dstest\rust_exe_114z\PKLab.exe` — SHA-256 court `7b63e09112a4`, archive validée et envoyé.

## Problèmes ouverts
- Exe non lancé en pywebview/jeu; aucun test manuel de manette.

## Prochaine étape
- Aucun travail de code restant. Si besoin d’une vérification pywebview, attendre la fermeture de la session utilisateur et appliquer `agents\emulateurs_tests.md`; ne fermer aucun processus utilisateur.
