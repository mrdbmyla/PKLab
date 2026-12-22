# PKLab — 22/12/2026
Source : C:\pkmn ; dépôt C:\pkmn\github. Lire AGENTS.md.

## Dernière étape
- Randomizer, mode Hardcore (app/hardcore.py, data/strat_sets.json) de la 2G à la 7G : IV parfaits, set complet à tout niveau (attaques CT/CS comprises, objet, nature, talent), IA renforcée ; Champions et Ligue : équipes plus grandes. Sets Coup Critique (équipes + usages de la même génération), sinon Showdown. 2G : pas de nature ni de talent.
- Natures et talents : app/nature_gb.py, nature_ds.py, nature_ctr.py (patch du jeu, natif en 7G).
- Combats doubles 4G : figeaient Diamant/Platine ; make_doubles patche maintenant la création du combat (double si 2 Pokémon valides de chaque côté).
- Niveau maximum (app/level_cap_gb.py, level_cap_ds.py, level_cap_ctr.py) : expérience bloquée au plus haut niveau du prochain Champion, écrit dans la ROM. Coché avec Hardcore, décochable.
- app/nds_rebuild.py : en 5G, un fichier déplacé au-delà de la limite d'en-tête (0x90/0x92) faisait planter les combats de dresseurs (aussi avec « Pokémon en plus »). Les ROMs 5G déjà créées ainsi sont à recréer.
- 7G : sauvages en mode random, repli par zone quand la table ne rentre plus.
- Combat : encadré « Taux de capture » sous le nom du Pokémon sauvage ; taux d'une Poké Ball si le sac est vide ou non lu.

## Testé / NON testé
- 652 tests OK (1 ignoré), 43 Playwright OK, pyflakes et jscheck propres. 15 ROMs x 3 réglages générées sans échec.
- Hardcore complet : équipes adverses comparées en RAM en vrais combats sans affichage (5 jeux 3G, Cristal, Diamant, Platine, SoulSilver, Blanche, Noire 2, Blanche 2), table 2G exécutée (Or, Cristal), création d'équipe sous unicorn (X, Y, RO, SA, Lune, US, UL) : aucun écart.
- Niveau maximum exécuté dans de vrais combats sans affichage : 8 jeux GB/GBA, Diamant, Platine, SoulSilver, Blanche, Noire 2, Blanche 2. 3DS : code du jeu exécuté sous unicorn seulement (X, Y, RO, SA, Lune, US, UL).
- Combats de dresseurs hardcore joués quelques tours sans affichage : Blanche, Noire 2, Platine.
- NON vérifié (pas de ROM) : Perle, HeartGold, Noire, Soleil, ROMs non françaises.
- NON testé en jeu : 3DS dans Azahar, melonDS réel, partie complète hardcore (équilibrage), coop avec ROM plafonnée, encadré de capture, disposition autour d'un vrai émulateur, combats doubles réels, échelle Windows ≠ 100 %.
- Limites : début de partie bien plus dur (sets complets dès le niveau 5) ; EV 7G d'origine ; Super Bonbon et pension non bloqués ; 7G : plafond par grande épreuve (USUM : 54 avant Paulie, Ultra-Necrozma est plus haut).
- Réparateur NON testé : save réparée/restaurée/convertie chargée en jeu, vrais RetroArch/DeSmuME/NO$GBA, vrais .dsv/.duc/.sps/.gsv, vraie manette.

## Tranche en cours (pause pour redémarrage du PC, 22/12)
- Fait et commité : halo derrière les Pokémon (choix 6), sprites shiny locaux, fiches Coup Critique 1G-9G adaptées, mode hack retiré (données gardées dans engine.py).
- Chasse x4 : app/app.py, app/shiny4.py, app/melon_layout.py, tests/test_shiny4_exit.py NON commités. Détail et étape de reprise : _3dstest/REPRISE_X4.md. Agent à poursuivre : session ses_d622d64c5ffesfXNZLyTj1T3Ed.
- Reste dans l'ordre : 1) chasse x4 et vitesse mesurée sur melonDS, mGBA (GB/GBC/GBA) et Azahar ; 2) à la fin, revue du code, suppression du superflu, mesures avant/après des lags et chutes de FPS puis optimisation ; 3) suite, Playwright, notes de version, exe et AppImage dans exe_107v ; 4) demander avant tout push.

## Travail à préserver
Correctif natif melonDS NON validé : app/app.py (écart 13/1, modifier les deux copies par script, modèles _3dstest/save_fix_tools/patch_*.py), app/shiny4.py (écart 2 lignes), app/PKLab.spec, app/melonds_runtime.py, app/melonDS-1.1-state-rom.patch, app/melonds_bundle/melonds_guard.zip hors dépôt.


## Commits et exécutables
- `origin/main` = `362cd81`, CI verte. Commits suivants NON poussés (git log origin/main..HEAD).
- NE PAS PUBLIER exe_107u (périmé), remplacé par exe_107v à construire : _3dstest/exe_107u/, HEAD b83636c, PKLab.exe 502407042658, PKLab-x86_64.AppImage d7f631de211b, notes_1.0.7_en.md. exe_107t supprimé (ancien Hardcore).
- _3dstest/exe2m/cap_sram_* (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- Réparateur : à tester en vrai (save réellement abîmée, réparée par l'interface puis chargée en jeu). Émulateur externe désormais refusé (NON testé avec un vrai processus).
- L'utilisateur publiera la 1.0.7 depuis exe_107v (demander d'abord l'accord de Coup Critique, « Tous droits réservés ») puis check_release.py --online. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai .mlN.sav sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture _3dstest/diag_multi/diag.py requise.
