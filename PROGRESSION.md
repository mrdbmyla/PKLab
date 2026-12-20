# PKLab — État au 20/12/2026
Source : `C:\pkmn` ; historique local : `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
B12 — `e2ad209` : `app/social_coop.py` crée et migre le lien privé hôte–invité dans `coop_links`. Toutes les paires utilisent désormais un identifiant aléatoire distinct de la session. Le relais annonce `transport_version=2`. `app/social_client.py` refuse un état de transport ancien ou mal formé ; `app/coop_direct.py` rejette un rejeu avant toute modification de l’adresse UDP. Tests : `tests/test_coop_pair_keys.py` ; `cryptography` ajouté à la CI, déjà déclaré côté appli.

## Testé / NON testé
- Avant : 78 OK. RED : sièges 2 et 3 capables de lire le drapeau de combat synthétique ; rejeu relais→UDP modifiant l’adresse ; autres cas de migration, validation et permutation de sièges. Après : `Ran 85 tests in 4.634s`, `OK` ; pyflakes propre ; syntaxe Python 3.10 des 7 modules relais OK.
- Code `AutomaticMovement` du tag `v1.0.4` face au client actuel en mémoire, deux rôles et deux sens : 4/4 OK. Le client 1.0.4 sait déjà consommer `links[].id`. Aucun repli sur la clé commune. Le relais reste de confiance. La protection antirejeu porte sur la durée de vie du canal.
- `deploy_relais.sh check` sur copie : `social_coop.py` 8db597324fd824a6, `quick_check ok`, HTTP 401 attendu, rien installé ; dossier distant `/root/pklab-relais.UwY01g`. **Aucun déploiement**. NON testé en jeu, sur deux PC, en réseau réel entre clients ou en CI distante.

## Tranche en cours
Aucune ; aucun test RED restant.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 1/13 vers Git), `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt. Ne pas copier ces fichiers entiers dans Git.

## Commits et exécutables
46 commits locaux au-dessus de `origin/main` avant ce relais documentaire. Aucun exe construit. Repères NON revérifiés : `work/native-melonds-guard/pklab-dist/PKLab.exe` `da8f5be58a36…` ; 1.0.5 `FINAL/release-1.0.5/PKLab.exe` `85f7cef1f86c…`, AppImage `ae86e3c16f03…`.

## Problèmes ouverts et prochaine étape
- Décision utilisateur sur le relais : le mettre à jour avant toute diffusion du nouveau client. Les anciens canaux déjà ouverts doivent se reconfigurer ou être relancés. B12 reste ouvert en production jusque-là. Aucun push, build ou déploiement sans demande.
- Banc précédent `_3dstest/exe2m/valid_20dec/` : `resultats.jsonl` et `resultats_diag.jsonl`. Randomiseur `rando.py` en attente ; carte 5G absente (`nds.read_location` renvoie `None` sur `x4all/Blanche.ml1`). 3DS, échanges et coop en jeu restent à vérifier.
