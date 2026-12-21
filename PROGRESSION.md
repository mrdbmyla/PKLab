# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Réserve Astra (verdict PUBLIABLE) : `bed2656` — save en lecture seule → toutes les commandes d'écriture de l'éditeur désactivées (disabled + aria-disabled, grisées, hors Tab/manette), Exporter/Diagnostiquer/Restaurer actifs ; `save_load` renvoie `readOnly`. 480 tests, 3 Playwright OK (dont `test_read_only_save_disables_every_write_control`, capture `_3dstest/ui_fix/editor_read_only.png` vue). NON testé dans WebView2 ni avec une vraie manette.
- Contre-revue Astra (5 constats), un commit chacun, poussés : `00349e0` (éditeur : save DS identifiée par sa structure, ROM contraire → lecture seule), `0be980a` (3G : famille croisée avec le titre de ROM GBA désormais transmis par `_save_rom` + disposition de l'équipe ; doute → lecture seule, réparateur refuse ; app.py deux copies), `931207c` (5G : table principale incohérente → édition refusée, table du secours reconstruite), `d1e77d7` (7G : signature memecrypto autorisée dans le contrôle d'intégrité), `75e5e86` (retrait d'objet inconnu jamais coché, moteur + UI), `b41dd44` (2 traductions).
- Avant : revue 1 (`92464fa`…`6148757`, `27bf2fe`), réparateur T0–T8, manette `04277f8`, EV/Puissance Cachée.

## Testé / NON testé
- 479 tests OK, pyflakes propre, jscheck 7 blocs OK, Playwright bibliothèque 2, manette 5, réparateur 2 OK ; écart `app.py` 13/1.
- Copies réelles : 45 saves ok/vierges sans correction ; 39 DS et 5 GBA modifiables avec la bonne ROM, lecture seule avec une ROM contraire ; 26 saves 5G : argent modifié → table du secours cohérente, table principale altérée → refus ; 3 vraies SM/USUM (`_3dstest/azahar`, copies) : octet 0x10 abîmé → `ctr_recalc` accepté, signature valide.
- NON testé : save modifiée ou réparée chargée en jeu/émulateur ; aucune vraie Émeraude dont la clé vaut 1 (cas synthétique seulement) ; Émeraude sans Pokémon dont la clé vaut 1 reste indiscernable d'un FRLG ; détection d'émulateur (exe renommé non détecté) ; UI avec /api simulée seulement.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.


## Commits et exécutables
- Poussés le 21/12 (réparateur) : `8de3dba` … `5578f36`, `d78a527`, `dda25be`, `0d7fb98`, revue `92464fa` … `6148757`, `27bf2fe`, contre-revue `00349e0` … `b41dd44`, `6c07961`, `bed2656` et ce commit de notes.
- Tout est poussé : `origin/main` = `bc872c8`, CI verte.
- Livrables 1.0.7 NON publiés : `_3dstest/exe_107o/` — HEAD `7e01f88` (carte « Réparateur de sauvegarde » dans Outils) (en plus de 9430b16 : EV + Puissance Cachée, navigation manette, réparateur de save relu 2× par Codex Astra = publiable, éditeur en lecture seule si save/ROM contradictoires), `PKLab.exe` `ada5691f4cf3…`, `PKLab-x86_64.AppImage` `b72986800aa5…`, `notes_1.0.7_en.md`. RELEASE OK, smoke AppImage OK, 480 tests + 3 Playwright OK. Poussé jusqu'à `53069d3`, CI verte ; `9abd7b0`, `7e01f88` et ce commit de notes NON poussés. `exe_107l`..`exe_107n` supprimés.
- `_3dstest/exe2m/cap_sram_*` (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- Réparateur : à tester en vrai (save réellement abîmée, réparée par l'interface puis chargée en jeu). Émulateur externe désormais refusé (NON testé avec un vrai processus).
- L'utilisateur publie la 1.0.7 depuis `exe_107o` puis `check_release.py --online`. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai `.mlN.sav` sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
