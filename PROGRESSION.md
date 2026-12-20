# PKLab — état du projet (20/12/2026)
Règles et commandes : `AGENTS.md`. État courant uniquement ; anciens essais : `_archive/PROGRESSION_detail_2026-12-17.md`.

## Dernière étape : optimisation des règles d'agents (Claude Opus, 20/12)
- `AGENTS.md` réécrit court (69 lignes, au lieu de 95) d'après la recherche : moins de 200 lignes, règles impératives et vérifiables, détails rares sortis dans `agents/emulateurs_tests.md` et `agents/build_publication.md`.
- Nouvel outil `relais_commit.py` : refuse un dépôt sale, copie seulement les chemins donnés (nouveaux fichiers compris), commite avec la bonne identité. Remplace `github_sync.py` + `git add -A`, qui écrasaient le travail melonDS. Vérifié : refus sans argument et sur chemin `..`, pyflakes OK, utilisé pour ce commit.
- Nouveau skill de projet `pklab-relais` (fin d'étape), reconnu par OpenCode. Superpowers et autres packs de méthode écartés (raisons dans `SKILLS_REGISTRE.md`).

## Étape précédente : revue du dépôt et règles d'agents (Claude Opus, documentaire)
- Revue de l'état réel : dépôt propre, suite `python -B -m unittest discover -s tests -v` = 11 tests, 9 OK, 2 RED attendus (tranche progression ci-dessous). Aucun code modifié, aucun build, aucun test en jeu.
- `AGENTS.md` : procédure « Synchroniser et commiter sans écraser » (github_sync recopie le travail en cours et ignore les nouveaux fichiers), table tâche → skills, répartition Codex/Claude, commande de la suite de tests, invariants du code issus de l'audit, règle des tranches RED non finies.
- Skills : aucun nouveau skill installé. Les besoins relevés (tests, sécurité, débogage, revue, CI, menace, docs) sont couverts par les skills présents ; anthropics/skills et openai/skills déjà examinés en entier (`SKILLS_REGISTRE.md`) ; aucun skill officiel pour pymem/Lua mGBA/PyInstaller. Playwright + Chromium installés avec accord (pour webapp-testing), vérifiés en headless ; jamais testés contre `pklab.html` pour l'instant. Dépendances du projet présentes sur ce PC (pymem, numpy, pywebview, pycaw, websockets, cryptography, Pillow, pyflakes) ; `cryptography`/`Pillow` toujours absents de `requirements.txt` (constat 6).

## Audit du 20/12 : avancement des 11 constats
- FAIT, commité, tests GREEN, NON testé en jeu : 1 sauvegarde atomique (`838bd75`), 3 rollback RAM multi-zones (`c286d24`), 2 échanges : `done`/journal retenus jusqu'à preuve disque (`b4b0b16`, l'égalité stricte peut laisser un échange en attente si le jeu modifie d'autres octets), 4+5 blocage bidirectionnel et révocation des flux à la suppression d'identité (`ede3c16`, réauth vidéo NON testée par réseau).
- EN COURS (tranche RED non finie) : 8 progression limitée aux jeux réels. Test écrit `tests/test_progress_safety.py` (seulement dans `C:\pkmn`, non commité), échoue car `app/social_progress.py:valid_game` n'accepte encore qu'une expression régulière. À faire : valider contre `rom_finder` (NDS/GBA/GBC/CTR) et purger les lignes hors catalogue dans `install`. Avant déploiement : vérifier que `rom_finder.py` est présent sur le relais IONOS (NON vérifié).
- À FAIRE : 6 `cryptography` et `Pillow` dans `app/requirements.txt` ; 7 updater transactionnel (`app/updater.py:80-95`) ; 9 `PKLab.spec` sans chemins `C:/pkmn` ; 10 CI qui lance la suite de tests ; 11 README fidèle aux transmissions sociales.

## Travail à préserver (ne pas synchroniser vers le dépôt)
- Correctif natif melonDS NON validé : `app/app.py`, `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` non suivis. Ne pas les intégrer avant validation de la compatibilité des states natifs. Exe expérimental `work/native-melonds-guard/pklab-dist/PKLab.exe` (sha256 `da8f5be58a36…`), F1/menu avec ancien state NON démontrés.

## État fonctionnel et livraison
- Version préparée 1.0.4 (`C:/pkmn/FINAL/release-1.0.4-final`, code `7e2b495`) ; publication et SHA-256 NON revérifiés.
- Coop en ligne GB/GBA/DS ; 3DS en pause (`COOP_PAUSED_GENS = 6, 7`). Victoires/histoire N2/B2 non partagées. IPv6 annulé (`fa63326`).
- Commits locaux non poussés : depuis `a63cf7f` jusqu'au HEAD de `C:\pkmn\github` (`git log origin/main..HEAD`).
- Vérifié auparavant en émulateur caché : lecture équipe 2G–7G, banc 10 jeux, coop/Soul Link sur un même PC, échanges sur Diamant, Noir, Vert Feuille, Or, X. NON testé : coop entre deux vrais PC, manette physique, échanges/combats sur tous les jeux.

## Prochaine étape précise
Codex (ou Claude si Codex est indisponible) : finir le constat 8 (rendre `tests/test_progress_safety.py` GREEN, copier ce test dans le dépôt, commit), puis 6, 7, 9, 10, 11, une tranche et un commit chacun, suite de tests complète avant chaque commit.
