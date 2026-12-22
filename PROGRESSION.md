# PKLab — 22/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- Randomizer, mode Hardcore (`app/hardcore.py`, sets dans `data/strat_sets.json`) de la 2G à la 7G : IV parfaits, attaques choisies selon les types réels, IA renforcée pour tous ; Champions et Ligue : équipes plus grandes et objets.
- Niveau maximum (`app/level_cap_gb.py`, `level_cap_ds.py`, `level_cap_ctr.py`) : expérience bloquée au plus haut niveau du prochain Champion, écrit dans la ROM. Coché avec Hardcore, décochable.
- `app/nds_rebuild.py` : en 5G, un fichier déplacé au-delà de la limite d'en-tête (0x90/0x92) faisait planter les combats de dresseurs (aussi avec « Pokémon en plus »). Les ROMs 5G déjà créées ainsi sont à recréer.
- 7G : sauvages en mode `random`, repli par zone quand la table ne rentre plus.
- Combat : encadré « Taux de capture » sous le nom du Pokémon sauvage ; taux d'une Poké Ball si le sac est vide ou non lu.

## Testé / NON testé
- 618 tests OK (1 ignoré), 43 Playwright OK, pyflakes et jscheck propres. 15 ROMs × 3 réglages générées sans échec.
- Niveau maximum exécuté dans de vrais combats sans affichage : 8 jeux GB/GBA, Diamant, Platine, SoulSilver, Blanche, Noire 2, Blanche 2. 3DS : code du jeu exécuté sous unicorn seulement (X, Y, RO, SA, Lune, US, UL).
- Combats de dresseurs hardcore joués quelques tours sans affichage : Blanche, Noire 2, Platine.
- NON vérifié (pas de ROM) : Perle, HeartGold, Noire, Soleil, ROMs non françaises.
- NON testé en jeu : 3DS dans Azahar, melonDS réel, partie complète hardcore (équilibrage), coop avec ROM plafonnée, encadré de capture, disposition autour d'un vrai émulateur, combats doubles réels, échelle Windows ≠ 100 %.
- Limites : natures réglables en 7G seulement ; Super Bonbon et pension non bloqués ; 7G : plafond par grande épreuve (USUM : 54 avant Paulie, Ultra-Necrozma est plus haut).
- Réparateur NON testé : save réparée/restaurée/convertie chargée en jeu, vrais RetroArch/DeSmuME/NO$GBA, vrais `.dsv`/`.duc`/`.sps`/`.gsv`, vraie manette.

## Tranche en cours
Aucune, aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 13/1, modifier les deux copies par script, modèles `_3dstest/save_fix_tools/patch_*.py`), `app/shiny4.py` (écart 2 lignes), `app/PKLab.spec`, `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.


## Commits et exécutables
- `origin/main` = `53069d3`, CI verte. Tous les commits suivants sont NON poussés.
- Livrables 1.0.7 NON publiés : `_3dstest/exe_107t/`, HEAD `580717d`, `PKLab.exe` `7c4d875ad94a`, `PKLab-x86_64.AppImage` `09b3758cb2b9`, `notes_1.0.7_en.md`. `exe_107s` supprimé.
- `_3dstest/exe2m/cap_sram_*` (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- Réparateur : à tester en vrai (save réellement abîmée, réparée par l'interface puis chargée en jeu). Émulateur externe désormais refusé (NON testé avec un vrai processus).
- L'utilisateur publie la 1.0.7 depuis `exe_107t` puis `check_release.py --online`. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai `.mlN.sav` sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture `_3dstest/diag_multi/diag.py` requise.
