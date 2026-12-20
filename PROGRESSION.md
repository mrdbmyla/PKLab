# PKLab - État du projet (20/12/2026)
Règles et commandes : `AGENTS.md`. État courant uniquement ; anciens essais : `_archive/PROGRESSION_detail_2026-12-17.md`.

## Dernière étape : revue complète du code et correctifs prouvés (Claude Opus, 20/12)
- Revue en 3 zones par sous-agents en lecture seule (A cœur/UI/Lua, B sauvegardes/échanges/relais/updater, C lecteurs/randomiseurs/shiny4/build), chaque constat revérifié avant correction. Suite : 46 tests OK (20 au départ), pyflakes OK.
- Commits (locaux, non poussés), chacun avec un test qui échouait avant sauf mention :
  - `ebdc56c` Shiny ×4 : la référence ignore l'équipe lue avant le chargement du jeu.
  - `b241d6a` Shiny ×4 : poignées de processus melonDS fermées (`nds_mem.close`), relances espacées pendant le chargement.
  - `b9d864a` Talent 5G : bit 16 du PID + indicateur de talent caché (octet 0x42 bit 0) ; 4G inchangée.
  - `21e86a9` Échange B2/W2 : Pokémon de taille ≠ 136 refusé ; `write_mon` refuse toute taille fausse (avant : un pk de 232 octets décalait la sauvegarde). Vérifié aussi sur copies Blanche/Platine/Diamant/Rubis : édition de niveau, taille intacte.
  - `2cb3f7a` Échange en RAM générique : terminé dès que le jeu réécrit sa sauvegarde (mtime plus récent et contenu ≠ avant), au lieu d'exiger l'empreinte exacte (jamais atteinte en jeu).
  - `85d9f61` Profil Amis : `fsync` à l'écriture ; fichier illisible mis de côté en `.corrompu`.
  - `6991a5b` Updater : `fsync` de l'exe téléchargé et des fichiers de mise à jour légère. Banc `maj_simulee.py` : 9 interruptions toutes cohérentes, mise à jour 0,9 s → 4,3 s.
  - `fa1d397` Lancement : l'ancien émulateur est arrêté et la détection réinitialisée AVANT que la nouvelle ROM devienne courante (avant : équipe de l'ancien jeu dans le journal de la nouvelle ROM, déverrouillage avec la clé du nouveau moteur). Test structurel (ast).
  - `4f88559` Relais : lecture du corps bornée à 10 s au total. Essai réel local : requête normale OK, client lent coupé à 12 s.
  - `f99d3e3` Relais : vérification d'accès coop hors du verrou des paquets (avant : `publish` bloqué 5 s, donc toute la boucle asyncio), revérification après abonnement.
  - `a4072e6` −131 lignes : mode d'invitation directe inutilisé de `coop_direct.py`. `99e8c49` −13 lignes : `read_uchar`, `move_pp_rom`, `initials`.
  - `92f4009` `/api/minimap` lit l'état une seule fois (course avec le fil de lecture). Sans test unitaire.

## Testé / NON testé
- Rien de cette étape n'a été testé en jeu ni dans un exe. Relais : seulement en local.
- La 1.0.5 préparée (`5b83b0d`) ne contient AUCUN de ces correctifs.
- Le relais IONOS n'a PAS reçu `4f88559` ni `f99d3e3` (`social_relay.py` local sha256 `41f813e28417…`, serveur `faac55c9a522…`). Syntaxe Python 3.10 vérifiée. Déploiement = action publique : demander à l'utilisateur.

## Tranche en cours
Aucune.

## Travail à préserver (ne pas commiter tel quel)
- Correctif natif melonDS NON validé : `app/app.py` (13 lignes), `app/shiny4.py` (2), `app/PKLab.spec` (3 lignes `melonds_guard.zip`) diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` non suivis. Exe expérimental `work/native-melonds-guard/pklab-dist/PKLab.exe` (sha256 `da8f5be58a36…`).
- Pour corriger `app.py`/`shiny4.py` : même modification dans les deux copies (`_3dstest\verif_20dec\patch_both.py <spec.json>`, gère LF/CRLF), puis `git add` + commit avec l'identité d'`AGENTS.md`.

## Livraison
- 1.0.4 publiée ; `main` poussé jusqu'à `ac6507d` (CI verte). 18 commits locaux non poussés (`f1e627e` … `92f4009`).
- 1.0.5 PRÊTE, NON publiée : `C:\pkmn\FINAL\release-1.0.5\` (`PKLab.exe` `85f7cef1f86c…`, AppImage `ae86e3c16f03…`, consignes `PUBLIER_v1.0.5.txt`, tag prévu sur `5b83b0d`).

## Problèmes ouverts (revue du 20/12, vérifiés en lecture, non corrigés)
- A2 `request_redetect` sans verrou contre `poll_loop` ; A3 ponts Lua : `os.clock` = temps CPU sous Linux (écritures espacées) ; A5/A6 `saison5.json` et `multi_exp.json` relus à chaque tour ; A7 verrou Lua ouvert à chaque image ; A8 fichiers de triche mGBA non atomiques ; A9 contrôle de recouvrement toutes les 150 ms.
- B6 pas de plafond coop_create/échanges ni purge des sessions fermées ; B7 retrait d'ami efface les preuves avant signalement ; B9 mise à jour légère interrompue restaurée seulement à la suivante (pas de `recover()` au démarrage) ; B11 relais HTTPS de secours : une connexion SQLite par paquet ; B12 clé AES hôte-invité connue des sièges 2-3 ; B13 rejouer un échange RAM partiellement appliqué ; B16 aucun test de la machine à états des échanges.
- C : nom de ROM aléatoire par défaut écrasé si même graine ; `live_miss` 4G sans plafond ; `paths.py:16` ; cache de cartes non atomique ; numpy absent de la CI.

## Prochaine étape précise
1. Utilisateur : décider 1.0.5 telle quelle ou rebuild avec ces correctifs (alors 1.0.6 : `prep_build.py` sur un clone propre de `92f4009`), et autoriser ou non le déploiement de `social_relay.py` (`_3dstest\deploy\deploy_105.sh`).
2. Agent : B9 — ajouter `updater.recover()` (restaure `_maj_bak` s'il existe) et l'appeler au démarrage, avec test dans `tests/test_updater_safety.py`.
