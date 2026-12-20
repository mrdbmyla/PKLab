# PKLab — État au 20/12/2026
Source : `C:\pkmn` ; historique local : `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
- `17c618c` : garde-fou de lecture de la position de Pokémon Blanche sur 4 Mio de RAM synthétique ; zone 317, x 788, y 722 à partir de l’équipe `0x02234954` ; zone 0 rejetée.
- `14b5ca8` : `_load_state1_when_ready` journalise dans `detection.log` les abandons avant l’envoi : fenêtre absente après 40 s, processus terminé ou remplacé, état 1 inutilisable.

## Testé / NON testé
- Source au départ : `Ran 85 tests in 4.712s`, `OK`. Tranche position GREEN d’emblée : `Ran 87 tests in 4.912s`, `OK`. Tranche journal : 5 échecs RED sur journal vide, puis 5 cas GREEN. Suite complète du dépôt : `Ran 92 tests in 5.309s`, `OK`. Pyflakes propre ; écart `app.py` maintenu à `1	13`.
- Source en parallèle : `Ran 93 tests in 5.308s`, `OK`, puis `Ran 94 tests in 6.630s`, `FAILED (failures=1)` après apparition d’un test de blocage social hors dépôt. La reprise et la carte 5G sont **NON testées en jeu**.

## Tranche en cours
Aucun test RED sur la reprise de l’état 1. Tranche sociale concurrente : `tests/test_social_blocks.py` (blocage des messages et shinies dans les deux sens) observé RED dans la source ; préserver ce travail et les ajouts de tests dans `tests/test_social_safety.py`.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 1/13 vers Git), `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt. Ne pas copier ces fichiers entiers dans Git.

## Commits et exécutables
49 commits locaux au-dessus de `origin/main` avant ce relais documentaire. Aucun exe construit. Repères NON revérifiés : `work/native-melonds-guard/pklab-dist/PKLab.exe` `da8f5be58a36…` ; 1.0.5 `FINAL/release-1.0.5/PKLab.exe` `85f7cef1f86c…`, AppImage `ae86e3c16f03…`.

## Problèmes ouverts et prochaine étape
- Au prochain essai autorisé sur copie de Pokémon Blanche, déclencher la reprise et lire `detection.log` (`[State 1]`), puis vérifier la zone effective. Banc précédent `_3dstest/exe2m/valid_20dec/` : `resultats.jsonl` et `resultats_diag.jsonl`. Le chargement de l’état lors de ce banc reste à confirmer.
- B12 (`e2ad209`) en attente de décision utilisateur : mettre à jour le relais avant toute diffusion du nouveau client, puis reconfigurer ou relancer les canaux déjà ouverts. Aucun push, build ou déploiement sans demande. Randomiseur `rando.py` en attente ; 3DS, échanges et coop en jeu restent à vérifier.
