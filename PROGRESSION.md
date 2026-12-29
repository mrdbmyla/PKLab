# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — boutons d’état rapide
- Cause confirmée par Chromium : le badge de raccourci absolu recouvrait de 7 px la deuxième ligne du libellé FR. Le badge est maintenant dans le flux vertical normal; le libellé reste entier sur une ligne, a une priorité visuelle plus nette, et les boutons prennent leur largeur intrinsèque. Barre de 48 px, actions et raccourcis inchangés.
- Playwright `playwright_tuto` : **13/13**, 209,138 s; suite standard **813 tests, 0 échec, 1 ignoré**, 187,379 s; test ciblé après ajout de contrôles 900/1024/1600/1701/1920 px : OK. Pyflakes OK.
- Détecteur Impeccable : aucune alerte sur les boutons; avertissements globaux existants hors zone, notamment éléments du tutoriel et `social-box`.
- Le nouvel exe n’est pas encore construit. Pas de push/release.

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
- `C:\pkmn\_3dstest\rust_exe_113z\PKLab.exe` — SHA-256 court `7135b9fa36e7`, archive validée et envoyé.

## Problèmes ouverts
- Exe non lancé en pywebview/jeu; aucun test manuel de manette.

## Prochaine étape
- Committer le correctif et, si nécessaire, reconstruire/envoyer l’exe sans lancer de test pywebview tant que les processus utilisateur tournent.
