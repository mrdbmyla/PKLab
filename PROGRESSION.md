# PKLab — 23/12/2026
Source : C:\pkmn ; dépôt C:\pkmn\github. Lire AGENTS.md.

## Dernière étape
- Randomizer, mode Hardcore (app/hardcore.py, data/strat_sets.json) de la 2G à la 7G : IV progressifs (trainer_iv : nv 5 = 1, nv 12 = 6, nv 50+ = 31 ; 31 pour le meilleur Pokémon d'un Boss ; jamais sous l'original ; 2G par classe), set complet à tout niveau (attaques CT/CS comprises, objet, nature, talent), IA renforcée ; Champions et Ligue : équipes plus grandes. Sets Coup Critique (équipes + usages de la même génération), sinon Showdown. 2G : pas de nature ni de talent.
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
- NON vérifié (pas de ROM) : HeartGold, Noire, ROMs non françaises.
- Essais du 23/12 dans les vrais émulateurs avec l'exe 1.0.7 (copies, bureau caché) : 9 parties DS/GBA/GBC lues ; 10 ROMs Hardcore créées par l'exe et reprises (Platine, Diamant, Perle, Argent, Blanche, Blanche 2, Y, Rubis Oméga, Soleil, Ultra-Soleil) ; combat de dresseur Hardcore gagné en entier (Blanche 2) ; plafond d'expérience vérifié (Blanche 2 à 5 et 6 badges, Rubis Oméga) ; encadré de capture lu en 5G et 6G ; sauvegardes Blanche, Argent, Platine abîmées, réparées par l'exe, rechargées en jeu.
- Écran noir au chargement de Rubis Oméga dans Azahar : 3 sur 18 avec PKLab (1 Hardcore, 2 ROM d'origine), 2 sur 20 sans PKLab. Existe donc sans PKLab ni Hardcore ; trop peu d'essais pour comparer les taux. Le PC était chargé par d'autres travaux lors des écrans noirs : lien possible, NON vérifié. Cause dans Azahar ou le jeu NON trouvée. Bancs : _3dstest/verif_20dec/serie3ds.py, journaux exe2m/noir_*.txt.
- NON testé en jeu : combat de dresseur 3DS, combats dans Y, Soleil et Ultra-Soleil, partie complète hardcore (équilibrage), coop avec ROM plafonnée, disposition autour d'un vrai émulateur visible, combats doubles 4G dans melonDS, échelle Windows ≠ 100 %.
- Limites : début de partie bien plus dur (sets complets dès le niveau 5) ; EV 7G d'origine ; Super Bonbon et pension non bloqués ; 7G : plafond par grande épreuve (USUM : 54 avant Paulie, Ultra-Necrozma est plus haut).
- Réparateur NON testé : save restaurée ou convertie chargée en jeu, vrais RetroArch/DeSmuME/NO$GBA, vrais .dsv/.duc/.sps/.gsv, vraie manette.

## Tranche en cours
Aucune, aucun test RED. Corrigé le 23/12, inclus dans exe_107za : barre du haut hors écran sous 1700 px, fiche adverse coupée, boutons d'état rapide et nature Calme non traduits, message du réparateur, liste de dossier sur le serveur local (404). 777 tests OK (1 ignoré), Playwright OK.
- Maquettes rebrand6 (311 à 320, outils de motion design de _3dstest/motion_libs) : finies, regardées, essayées depuis l'archive extraite (Chromium : ouverture, Reprendre, outils, galerie), archive Maquettes_PKLab_mouvement_311-320.zip ; attente du choix de l'utilisateur. NON testé : pywebview, tactile, lecteur d'écran, échelle Windows ≠ 100 %, vraie molette. Reconstruire 319 : source/construire.cmd ; 313, 317, 318 : dossier source. rebrand5 (301 à 310) réservé à Astra, en attente de quota.
- Maquette 321 (rebrand7/321_dpm, « à la DPM.lol », demande du 23/12) : profil, jeux, combat, outils ; données d'exemple, essayée dans Chromium et depuis l'archive Maquette_PKLab_DPM_321.zip ; avis de l'utilisateur attendu, pklab.html inchangé. DPM.lol bloque les robots : style repris de sa description écrite, pas d'une capture. Historique des séances, courbe de niveau et calendrier d'activité : présence de ces données dans PKLab NON vérifiée. Essai : rebrand7/essai.py <chemin absolu>.
- Fait le 22/12 : chasse x4 et vitesse sur melonDS, mGBA (GBA/GBC) et Azahar (app/shiny4*.py) ; halo derrière les Pokémon, sprites shiny locaux ; fiches Coup Critique 1G-9G ; mode hack retiré (données gardées dans engine.py) ; cartes dessinées en arrière-plan (app/map_worker.py) ; interface allégée.
- 775 tests OK (1 ignoré), 47 Playwright OK. Exe final essayé en bureau caché : Blanche et Platine lus, x4 complet sur VertFeuille (x5 = 300 i/s par fenêtre). Le x4 melonDS et Azahar est prouvé depuis les sources, pas depuis l'exe (touche rapide impossible en bureau caché).
- NON testé : clavier, manette et son réels en x4, coop en x4, session x4 longue, X/Blanche/Or avec le code optimisé en jeu, Y/ROSA/Soleil/Ultra-Lune en x4.
- Bancs : _3dstest/REPRISE_X4.md, _3dstest/exe2m/x4_exit, verif_20dec/game_exe*.py.

- Design (23/12) : rien en cours ; ne pas reprendre les séries 1 à 3 sans accord de l'utilisateur. Maquettes d'accueil cliquables, ouvrir index.html : _3dstest/rebrand (1 à 100, jugées trop épurées), rebrand2 (101 à 140 faites, 141 à 200 abandonnées), rebrand3 (sobres : 201 à 210 et 246 à 250 finies et regardées ; 211, 212, 213, 216 à 219, 221, 222, 223, 226 à 230 écrites mais interrompues, NON relues ; 214, 215, 220, 224, 225 et 231 à 245 non faites). Consignes : BRIEF.md et DIRECTIONS.md de chaque dossier. Envoyé à l'ordi principal : rebrand, rebrand2 et les 15 finies de rebrand3 (archive_maquettes.py puis envoi_exe.js). rebrand4 (Astra, idées et code) : 251 à 260 et 271 à 290 et 296 à 300 finies ; 261 à 270 et 291 à 295 non faites (crédits Codex presque vides, 5 ; quota ChatGPT de retour le 27/12 à 00 h 41 ; relance : `node _3dstest/astra_lots.mjs C:\pkmn\_3dstest\rebrand4 lot3 lot9 lot4`, ou Claude si l'utilisateur le demande). Recommandées : 296, 256, 278, 300, 271, puis 250, 204, 201 ; aucun choix de l'utilisateur. Chromium seulement ; pywebview, manette, lecteur d'écran et contraste mesuré NON testés. Droits des sprites PokeAPI et Showdown NON vérifiés. pklab.html inchangé.

## Travail à préserver
Correctif natif melonDS NON validé : app/app.py (écart 13/1, modifier les deux copies par script, modèles _3dstest/save_fix_tools/patch_*.py), app/shiny4.py (écart 2 lignes), app/PKLab.spec, app/melonds_runtime.py, app/melonDS-1.1-state-rom.patch, app/melonds_bundle/melonds_guard.zip hors dépôt.


## Commits et exécutables
- `origin/main` = 1f541c9, CI verte. Commits suivants locaux, NON poussés (`git log origin/main..`) : l'utilisateur pousse et publie lui-même (23/12), ne pas le faire à sa place. Release 1.0.7 NON publiée : gh absent de ce PC, l'utilisateur dépose les fichiers d'exe_107z sur GitHub.
- Exe 1.0.7 actuel : _3dstest/exe_107za/PKLab.exe 6af9df133121 (code HEAD c2598a4, construit dans _3dstest/build_107 avec _3dstest/venv_build). Essayé en bureau caché : 9 parties DS/GBA/GBC lues, dossiers en 404, page et traductions identiques au code, aucun débordement de 1000 à 1920 px ; 777 tests et 51 Playwright OK. NON testé avec cet exe : 3DS, x4, coop, disposition melonDS visible. exe_107z (et w, x, y) périmé, ne pas publier.
- AppImage NON reconstruite : la distribution WSL Ubuntu-24.04 est absente de ce PC (seul docker-desktop reste) ; celle d'exe_107z (845f2d1d44df) n'a pas les correctifs du 23/12.
- Envoi des exe à l'ordi principal : envoi_exe.js (LocalSend, voir agents/build_publication.md). exe_107z/PKLab.exe envoyé le 23/12, accepté sans clic. Injoignable : mis en attente, tâche Windows « PKLab envoi exe » toutes les 5 min (vérifiée avec un faux récepteur, et avec l'ordi principal réellement injoignable : le fichier reste en attente). NON vérifié : départ automatique à son retour (test_reprise_PKLab.txt en attente, voir _3dstest/envoi_exe.log), changement de son adresse IP.
- Choix « Jeu normal » du mode simple : rien de mélangé, Hardcore et niveau maximum cochés, ROM nommée « (Hardcore n) ». Fichiers comparés à l'original sur 13 jeux (2G à 7G) : seuls dresseurs et code du mode changent ; Champions et Ligue gardent leurs Pokémon et en gagnent. NON testé en jeu. Banc : _3dstest/hardcore/t_normal.py.
- _3dstest/exe2m/cap_sram_* (~256 Mo chacun) : restes des essais casquette, supprimables.

## Problèmes ouverts et prochaine étape
- Réparateur : émulateur externe désormais refusé (NON testé avec un vrai processus).
- L'utilisateur publiera la 1.0.7 depuis exe_107za (demander d'abord l'accord de Coup Critique, « Tous droits réservés ») puis check_release.py --online. Tests en jeu à faire : vraie partie coop (pseudo Jersey 10, mGBA/Azahar, échelle Windows ≠100 %), récupération d'un vrai .mlN.sav sur copie isolée, exe lui-même.
- Restes de l'audit : Exp. Share DS et JIT, fermeture lente, recherches RAM périodiques, restauration des entrées après crash. HUD BW2 contre 2 dresseurs : capture _3dstest/diag_multi/diag.py requise.
