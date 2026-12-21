# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape (couleur de la casquette, fin de la revue)
- Réglages → Couleur de la casquette : Origine par défaut, 10 couleurs, FR/EN/ES. Au lancement solo normal GBC/GBA/DS seulement (hors état rapide, coop, ×4, 3DS). mGBA : patch BPS ; melonDS : copie privée homonyme `$pklab-cap-*`, `SaveFilePath` = dossier d'origine.
- Corrections de la revue : `clean_recent` retire les copies de `RecentROM` (1e4b98c) ; `recover_orphans` enfin appelé au démarrage (9a04584) ; toute erreur de préparation → lancement sans couleur + copie supprimée si la config melonDS échoue (0f5deb3) ; `SaveFilePath` personnalisé → lancement sans couleur (1d4fa37) ; message « Couleur non appliquée pour ce lancement » et aide « seul l'accent du couvre-chef change » FR/EN/ES (50c47c0) ; harnais de tests complétés (06744de).
- C2 (dossier non ASCII) : PAS désactivé, réfuté par l'essai réel ci-dessous.

## Testé / NON testé
- 342 tests OK (source et dépôt), pyflakes propre, jscheck 7 blocs sans erreur. Écart `app/app.py` dépôt/source toujours 13/1.
- RÉEL, banc caché 8732, melonDS 1.1, Blanche : `_3dstest/caps/sram3.py` puis `--accent` (dossier `roms\été`) → `ALL OK` les deux fois. Avec couleur, le chargement d'état réécrit la SRAM : `.sav` d'origine `8eee93b1…` → `267d4b8f…` (attendu), mtime avancé, aucun `.sav` dans la copie, dossier supprimé à l'arrêt ; relance Origine : `SaveFilePath` vide, `RecentROM` nettoyé, `.sav` d'origine réécrit.
- Aperçu `_3dstest/caps/gba_moves.png` (`gba_moves.py`) : marche, vélos, surf et pêche GBA partagent la palette et changent de façon cohérente.
- NON testé : sauvegarde par le menu du jeu (seule l'écriture SRAM par chargement d'état est prouvée), rendu sur carte et transitions, autres jeux DS en réel, `BASE_DIR` non ASCII, Linux, exe.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèle `%TEMP%\opencode\capfix\lib.py` ou `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.

## Commits non poussés
`5dca17f`…`06744de` (casquettes, revue, correctifs). Aucun push, aucun build.

## Exécutables
Livrables 1.0.7 NON publiés : `_3dstest/exe_107h/` — HEAD `22c5c0b` (casquettes + bouton Amis), `PKLab.exe` `3497363aa9b8…`, `PKLab-x86_64.AppImage` `d3a70580fde2…`, `notes_1.0.7_en.md`. `check_release.py` = RELEASE OK, smoke AppImage OK. `exe_107g` et antérieurs périmés. Commits `5dca17f`..`22c5c0b` locaux, NON poussés.

## Problèmes ouverts et prochaine étape
- Remarque non corrigée : si le `.sav` d'origine n'existe pas (nouvelle partie) et que melonDS écrivait quand même dans la copie, `CapFolder.cleanup` range ce fichier en `.casquette-recuperee` au lieu de l'adopter (cas non observé en réel).
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
