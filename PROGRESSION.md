# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Carte « Réparateur de sauvegarde », trois fonctions, un commit chacune, NON poussés : `5e8c65d` (Tout vérifier : problèmes d'abord, lecture seule), `040b043` (Anciennes copies : revenir à une copie faite par PKLab, copie datée `.avant_retour-` d'abord), `682f47f` (Vérifier la taille : copie convertie `.converti-date.sav` à côté, original intact).
- Avant : éditeur en lecture seule si save et ROM se contredisent (`bed2656`), réparateur T0-T8 et ses deux revues, manette, EV/Puissance Cachée.

## Testé / NON testé
- 527 tests OK (1 ignoré : lien symbolique, droits Windows), pyflakes propre, jscheck 7 blocs OK, Playwright bibliothèque 2, manette 5, réparateur 21 OK ; écart `app.py` 13/1. Captures vues : `_3dstest/ui_fix/repair_all.png`, `repair_copies.png`, `repair_copies_confirm.png`, `repair_size.png`, `repair_size_done.png`.
- Copies réelles 2G à 7G (63 contenus distincts) : aucune taille saine signalée ; 74 mises en conteneur puis conversions identiques à l'original ; 98 surplus retirés à l'identique.
- NON testé : vrai fichier `.dsv`/`.duc`/`.sps`/`.gsv` (conteneurs fabriqués d'après les sources) ; save restaurée, convertie ou réparée chargée en jeu ; WebView2 et sa fenêtre de choix de fichier ; vraie manette ; vrai émulateur ouvert pendant un retour ; aucune revue indépendante de ces trois commits.
- Limites : les fichiers choisis à la main et les copies converties sortent de la liste à la fermeture de PKLab ; `.avant_restauration` reste écrasée à chaque « Restaurer l'original ».

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.


## Commits et exécutables
- Poussés le 21/12 (réparateur) : `8de3dba` … `5578f36`, `d78a527`, `dda25be`, `0d7fb98`, revue `92464fa` … `6148757`, `27bf2fe`, contre-revue `00349e0` … `b41dd44`, `6c07961`, `bed2656` et ce commit de notes.
- Tout est poussé : `origin/main` = `bc872c8`, CI verte.
- Livrables 1.0.7 NON publiés : `_3dstest/exe_107o/` — HEAD `7e01f88` (carte « Réparateur de sauvegarde » dans Outils) (en plus de 9430b16 : EV + Puissance Cachée, navigation manette, réparateur de save relu 2× par Codex Astra = publiable, éditeur en lecture seule si save/ROM contradictoires), `PKLab.exe` `ada5691f4cf3…`, `PKLab-x86_64.AppImage` `b72986800aa5…`, `notes_1.0.7_en.md`. RELEASE OK, smoke AppImage OK, 480 tests + 3 Playwright OK. Poussé jusqu'à `53069d3`, CI verte ; `9abd7b0`, `7e01f88` et ce commit de notes NON poussés. `exe_107l`..`exe_107n` supprimés.
- L'exe 107o ne contient PAS `5e8c65d`, `040b043`, `682f47f` : refaire un build pour les inclure.
- `_3dstest/exe2m/cap_sram_*` (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- Réparateur : à tester en vrai (save réellement abîmée, réparée par l'interface puis chargée en jeu). Émulateur externe désormais refusé (NON testé avec un vrai processus).
- L'utilisateur publie la 1.0.7 depuis `exe_107o` puis `check_release.py --online`. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai `.mlN.sav` sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
