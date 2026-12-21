# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Récupération melonDS après arrêt, sous verrou de lancement, contrôle des processus et des signatures, un seul candidat valide, dates non ambiguës, sauvegardes exclusives et erreurs d’archivage distinctes (`3b59666`, `b846180`, `f8cf2e2`). Une autre instance melonDS détectée bloque la récupération ; sans `.sav`, création sans écrasement par lien physique (échec signalé si non pris en charge).
- Pseudo Jersey 10 : cache des glyphes par police/pseudo, libération GDI sur exception (`4e01562`). Tests du lancement et de `shiny4.prepare` (`2bdbfe1`), HTML et Playwright hors réseau (`1da6ac3`).

## Testé / NON testé
- 339 tests OK dans les deux copies ; pyflakes propre sur les Python modifiés. Les trois contrôles HTML échouent sur `324cfc6` et passent sur la version actuelle. Écarts dépôt/source `app.py` 13/1, `shiny4.py` 2/0.
- NON testé en jeu : récupération réelle, coop, FPS et handles GDI réels. Tests de panne sur fichiers temporaires et API simulées. `tests/playwright_library.py` exécuté : 2 tests OK.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.


## Commits et exécutables
- Tout est poussé : `origin/main` = `bc872c8`, CI verte.
- Livrables 1.0.7 NON publiés : `_3dstest/exe_107l/` — HEAD `9430b16` (bouton Amis, pseudo coop Jersey 10, récupération .mlN.sav durcie + lecture seule), `PKLab.exe` `70ee7b16c633…`, `PKLab-x86_64.AppImage` `a776da25b4e4…`, `notes_1.0.7_en.md`. RELEASE OK, smoke AppImage OK, CI verte. Anciens exe_107b..k supprimés.
- `_3dstest/exe2m/cap_sram_*` (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- L'utilisateur publie la 1.0.7 depuis `exe_107l` puis `check_release.py --online`. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai `.mlN.sav` sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
