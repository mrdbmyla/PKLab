# PKLab — État du projet (20/12/2026)
Règles : `AGENTS.md`. Source : `C:\pkmn` ; historique Git : `C:\pkmn\github`. Commits locaux uniquement.

## Dernière étape
- `27b0f7f` : problème `app/paths.py:16` démontré sur copie isolée : sous Windows, un clone déplacé gardait `BASE_DIR`/`RES_DIR = C:/pkmn`, donc ressources et état local visaient une autre copie. Correctif minimal : retourner `_SRC_DIR` en mode source, comme sous Linux.
- Ajout de `tests/test_paths.py` : vrai module copié dans un dossier avec espace/accents ; chemins source et interface locale, priorité du dossier de test 8732 et surcharge de ressources vérifiés. RED initial : 3 tests, 1 échec Windows ; GREEN : 3 tests OK.
- État de départ : dépôt Git propre, 69 tests OK. Vérification finale : `Ran 72 tests in 2.973s — OK`, pyflakes `app/paths.py tests/test_paths.py` OK ; diff relu, `git diff HEAD^ HEAD --check` OK ; copies source/Git des deux fichiers identiques.

## Testé / NON testé
- Exécution isolée du vrai `paths.py`, sans démarrer PKLab ni serveur. Branche Windows exécutée sur Windows ; branche Linux simulée par `sys.platform` (Linux natif NON vérifié).
- Surcharges `PKLAB_TEST_DATA_DIR` avec port 8732 et `PKLAB_RES_DIR` vérifiées ; chemin habituel `C:\pkmn` inchangé par construction du parent de `app`.
- NON testé en jeu, dans un exe, ni démarrage complet de l'application ; branches frozen non exécutées ici et non modifiées. Aucun build, push, release, déploiement, accès aux sauvegardes/ROMs/émulateurs.
- Étape précédente conservée : `0073dbd` + relais `a541702`, polling embed 1000 ms et événements validés dans Chromium headless sur fixture isolée ; page complète/émulateur NON testés.

## Tranche en cours
Aucune ; aucun test RED restant.

## Travail à préserver
- Correctif natif melonDS NON validé : `app/app.py`, `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.
- Aucun de ces fichiers modifié ici. Ne pas les copier entiers dans Git ; correctif ciblé dans les deux copies selon `AGENTS.md`.

## Commits non poussés / exes
- 37 commits locaux au-dessus de `origin/main` après le commit de ce relais (36 mesurés après `27b0f7f`, puis ce relais). Aucun push.
- Aucun exe construit ici. Repères antérieurs NON revérifiés : `work/native-melonds-guard/pklab-dist/PKLab.exe` sha256 `da8f5be58a36…` ; 1.0.5 dans `FINAL/release-1.0.5/`, `PKLab.exe` `85f7cef1f86c…`, AppImage `ae86e3c16f03…`, tag prévu `5b83b0d`. Ces binaires ne contiennent pas les nouveaux correctifs.

## Problèmes ouverts
- Restent à revalider depuis la revue : cache de cartes non atomique, numpy absent de la CI ; B12 clé AES hôte-invité connue des sièges 2-3 (aucune intervention ici).
- Déploiement relais IONOS NON effectué. Ancien état : serveur sans `4f88559`/`f99d3e3` ; empreinte actuelle NON vérifiée. Publication/déploiement exige autorisation et comparaison des modules relais à jour.
- Livraison 1.0.5 et correctif natif melonDS restent à décider/valider ; ne pas construire ni publier sans demande.

## Prochaine étape précise
Examiner les écritures des caches dans `app/gen3_maps.py`, `app/gen4_maps.py`, `app/gen5_maps.py` et `app/ctr_maps.py` pour identifier le constat « cache de cartes non atomique » ; reproduire sur copie isolée et écrire un test RED avant tout correctif, sans présumer que l'ancien constat est encore valable.
