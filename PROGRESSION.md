# PKLab — État du projet (20/12/2026)
Règles : `AGENTS.md`. Source : `C:\pkmn` ; historique Git : `C:\pkmn\github`. Commits locaux uniquement.

## Dernière étape
Validation en émulateur, sans modification du code applicatif, des correctifs du 20/12. Banc : `_3dstest/exe2m/valid_20dec/` (`run.py`, `srv.py`, `ui.py`, `rando.py`, `mk_diag.py`). Le serveur source tourne sur 8732 dans un bureau caché, avec `PKLAB_TEST_DATA_DIR=…/donnees`, un profil social isolé et un relais social mort (`http://127.0.0.1:9`). Les DS tournent sur `melonds_bundle/melonDS.exe` (`melonds_runtime.install` neutralisé dans `srv.py`) : les résultats ne dépendent pas du correctif melonDS non commité. Journal : `resultats.jsonl` (+ `resultats_diag.jsonl`), captures `ui_0_accueil.png`, `ui_1_jeu.png`, `ui_2_carte.png`. Après coup : 78 tests OK.

## Testé en jeu (preuves dans `resultats.jsonl`)
- be936be/62041ff (mGBA) : pont 3G actif sur Rouge Feu et Rubis (équipe Kraknoix 5 / Poussifeu 5 en 0,6–1,3 s, position et carte lues). Instantanés à 2,6–2,8/s pour environ 37 images/s (vsync, bureau caché), soit 1 toutes les 15 images. Latence HTTP ≤ 25 ms. Triche Multi Exp appliquée en 0,33 s, puis relue (`expAll` true) et retirée ; triche Argent ok. Aucun `.tmp` ni `gen3_cheat_*` résiduel, mGBA vivant après les triches. 2G (Or) : pont actif (2,7 instantanés/s) et aller-retour requête/résultat atomique ok (« partie non chargée » : l'état du banc est avant la partie, équipe vide attendue). Même résultat avec l'ancien pont `be936be^` : pas de régression du cadencement.
- 6553f36/1d2177b (cartes) : carte 3G réelle (Labo du Bourg Palette, Route 101) et 4G (Route 202 Platine, zone 418 Diamant). 6 PNG et 12 JSON valides, 0 `.tmp`. Au deuxième affichage, après relance de l'émulateur : 0 fichier réécrit (mtime identiques), 0 nouveau. 5G et 3DS NON testés (voir problèmes).
- 4991ba9/6bd2cc1 : détection DS en ~12 s (Platine, Blanche, Diamant, équipes conformes). Redétection jusqu'à l'équipe : 0,22 s ; 3 rafales de redétection, latence max 23 ms, 0 erreur. Changement Platine→Blanche sans arrêt : 12 s, serveur réactif (max 21 ms). Scans adversaires 4G en combat NON testés (états de banc hors combat).
- 1a2718a : Multi Exp 3G et 5G appliqué tout de suite dans `/api/cheats` et dans `multi_exp.json`, retour à `[]`. Un nouveau processus serveur relit le fichier (Multi Exp déjà actif). `saison5.json` : `{"POKEMON W": 2}` puis `{}`. Effet visuel de la saison NON vu (pas de carte 5G).
- 0073dbd (page complète `pklab.html`, Chromium headless, 8732) : 0 erreur JS ou console. Recouvrement vrai sous l'accueil et la bibliothèque, faux en jeu. Carte ouverte → true en 14 ms, fermée → false en 15 ms. Couverture CSSOM → true/false en 43–112 ms. Aucun envoi pendant 5 s d'inactivité ; intervalle de 1 000 ms présent.

## NON testé
- 6 : échanges et coop (c96deed, ecda068, 3714d72, 3d96729) : il faudrait deux instances PKLab, mais un seul serveur de test est permis (8732 ; 8731 interdit) et le relais de production est exclu.
- Randomiseur 22f320a : banc `rando.py` prêt (deux randomisations sans nom sur `rf.gba`, attendre `X` et `X (2)`), pas lancé : l'utilisateur a commencé une partie de League of Legends. Chemins source 27b0f7f : seulement le test unitaire (clone déplacé non essayé).
- 3DS (cache `ctr_maps`) : ROMs de 2 à 4 Go, Azahar en bureau caché non éprouvé.

## Tranche en cours
Aucune ; aucun test RED.

## Travail à préserver
- Correctif natif melonDS NON validé : `app/app.py`, `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt. Ne pas copier ces fichiers entiers dans Git.

## Commits non poussés / exes
- 44 commits locaux au-dessus de `origin/main` avant ce relais. Aucun exe construit. Repères antérieurs NON revérifiés : `work/native-melonds-guard/pklab-dist/PKLab.exe` `da8f5be58a36…` ; 1.0.5 `FINAL/release-1.0.5/PKLab.exe` `85f7cef1f86c…`, AppImage `ae86e3c16f03…`.

## Problèmes ouverts
- Carte 5G absente sur l'état de banc de Blanche : `nds.read_location` renvoie `None` en continu (trace `DUMP` dans `valid_20dec/srv.log`). Aucun commit du jour ne touche ce lecteur. Cause NON cherchée.
- B12 (clé hôte-invité partagée avec les sièges 2–3) reste ouvert. Relais IONOS à jour au 20/12 (`check_105.sh`).
- 1.0.5 et correctif natif melonDS : à décider, ne rien construire ni publier sans demande.

## Prochaine étape précise
PC libre (60 s d'inactivité, pas de League) : `python _3dstest/exe2m/valid_20dec/rando.py`, puis vérifier deux sorties distinctes et l'empreinte de la première inchangée. Ensuite, chercher pourquoi `read_location` renvoie `None` sur `x4all/Blanche.ml1` avec `srv.py --dump` (phase `run.py ds5`).
