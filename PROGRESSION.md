# PKLab — État du projet (20/12/2026)
Règles : `AGENTS.md`. Source : `C:\pkmn` ; historique Git : `C:\pkmn\github`. Commits locaux uniquement.

## Dernière étape
- `b373f5d` : le workflow Windows installe `numpy` et `pymem` avant les tests. NumPy seul bloqué : 73 entrées exécutées, 1 erreur de découverte, 0 saut ; sans paquets tiers : 69 entrées, 3 erreurs (NumPy et deux imports de `pymem`). Après installation en venv Python 3.11 : 76 tests OK, pyflakes OK sur 119 fichiers.
- `1d2177b` : caches de rendu 4G, 5G et 3DS avec temporaires voisins distincts par processus/thread, `os.replace` et nettoyage. La 4G et la 5G publient le JSON atomique avant le PNG. Dans `tests/test_map_cache_atomic.py`, deux threads rendent la même carte synthétique ; avant correctif, 3 `FileNotFoundError` et 3 fuites de temporaires en cas d'échec injecté. Après correctif : 78 tests OK, pyflakes OK sur les 4 fichiers modifiés et sur les 119 fichiers du workflow en venv.

## Testé / NON testé
- Validé sous Windows, sur cartes synthétiques avec concurrence contrôlée et échecs d'écriture simulés. Vrai runner GitHub Actions, processus distincts et Linux NON vérifiés.
- NON testé en jeu, sur des cartes de ROM réelles ou dans un exe. Aucun build, push, release, déploiement.

## Tranche en cours
Aucune ; aucun test RED restant.

## Travail à préserver
- Correctif natif melonDS NON validé : `app/app.py`, `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.
- Ne pas copier ces fichiers entiers dans Git ; correctif ciblé dans les deux copies selon `AGENTS.md`.

## Commits non poussés / exes
- 42 commits locaux au-dessus de `origin/main` avant ce relais, 43 après. Départ : 40 (le commit `2fe0805` suivait le relais compté à 39).
- Aucun exe construit ici. Repères antérieurs NON revérifiés : `work/native-melonds-guard/pklab-dist/PKLab.exe` sha256 `da8f5be58a36…` ; 1.0.5 dans `FINAL/release-1.0.5/`, `PKLab.exe` `85f7cef1f86c…`, AppImage `ae86e3c16f03…`, tag prévu `5b83b0d`. Ces binaires ne contiennent pas les nouveaux correctifs.

## Problèmes ouverts
- Reste ouvert depuis la revue : B12, partage de la clé hôte-invité avec les sièges 2–3.
- Relais IONOS à jour (vérifié le 20/12 par `_3dstest/deploy/check_105.sh`, via `wsl -d Ubuntu-24.04`) : les 7 modules relais du dépôt et du serveur ont la même empreinte (`social_relay` `9ad446bc…`), service actif depuis le 20/12 10:58 UTC, `POST {}` public → 401. Sauvegarde du déploiement : `/root/pklab-relais.ZZxHZF`. Redéployer seulement si un des 7 modules change (`deploy_relais.sh check` puis `deploy`).
- Livraison 1.0.5 et correctif natif melonDS restent à décider/valider ; ne pas construire ni publier sans demande.

## Prochaine étape précise
Lors de la prochaine exécution autorisée sur GitHub Actions, vérifier que `.github/workflows/tests.yml` installe `numpy` et `pymem` et que les 78 tests sont découverts. En local, reprendre le correctif natif melonDS à partir de `app/melonDS-1.1-state-rom.patch` et `app/melonds_runtime.py` si demandé.
