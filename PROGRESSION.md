# PKLab — 22/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Nouvelle interface de combat (maquette « 1 · Cartes » choisie par l'utilisateur) : `86a3a9c` (moteur) et `661ff66` (interface). Équipe à gauche du jeu, adversaire à droite, fiche ouverte d'office pour chaque Pokémon au combat (3 max par côté), survol/clic pour les autres, Échap pour fermer. Triches et Carte toujours dépliées. Nuzlocke déplacé de la colonne vers le journal de partie.
- La fenêtre de l'émulateur est réduite et centrée entre deux bandes : `pklab.html` `drawBands` calcule la largeur, l'envoie à `/api/sidebar` (`band`), `_resize_embedded_canvas` l'applique. Bandes à 0 : hors jeu, Chasse ×4, volet Amis ouvert (coop comprise).
- Qui est au combat : `_active_slots` (drapeau du jeu, sinon `TRACKER.fight()`), 5G par `_mark_mine5`. Adversaire de dresseur jamais dévoilé (`foeUnseen` = nombre seulement).
- `178e745`, demande utilisateur : badges de types et blocs Faiblesses ×4/×2, Résistances, Immunisé, Menace repris de l'ancienne interface ; types et bouton « Fiche technique » sur chaque bandeau (« Fiche » ou « i » si étroit). Manque de place : `lite` retire image, Puissance Cachée et Menace, `mini` retire aussi Résistances et Immunisé.
- La ligne « Capture » est dans la fiche de l'adversaire, pas sur l'image du jeu.

## Testé / NON testé
- 554 tests OK (1 ignoré), 40 Playwright OK dont `tests/playwright_cards.py` (7 tailles, 4 formats de jeu), pyflakes et jscheck propres. Pokémon actif 5G vérifié sur un vrai combat Noire 2 sans affichage (1 contre 1).
- NON testé en jeu : nouvelle disposition autour d'un vrai melonDS/mGBA/Azahar, combats doubles réels, échelle Windows ≠ 100 %, WebView2.
- Repli par suivi (2G, 3DS) : peut viser le mauvais Pokémon jusqu'à ce qu'il perde des PV ou des PP ; aucun affiché juste après un K.O.
- Réparateur NON testé : save réparée/restaurée/convertie chargée en jeu, vrais RetroArch/DeSmuME/NO$GBA, vrais `.dsv`/`.duc`/`.sps`/`.gsv`, vraie manette.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.


## Commits et exécutables
- `origin/main` = `53069d3`, CI verte. Tous les commits suivants sont NON poussés.
- Livrables 1.0.7 NON publiés : `_3dstest/exe_107s/`, HEAD `178e745`, `PKLab.exe` `81f8536e420a`, `PKLab-x86_64.AppImage` `9ea54541d8b5`, `notes_1.0.7_en.md`. `exe_107r` supprimé.
- `_3dstest/exe2m/cap_sram_*` (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- Réparateur : à tester en vrai (save réellement abîmée, réparée par l'interface puis chargée en jeu). Émulateur externe désormais refusé (NON testé avec un vrai processus).
- L'utilisateur publie la 1.0.7 depuis `exe_107s` puis `check_release.py --online`. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai `.mlN.sav` sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
