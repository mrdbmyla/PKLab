# PKLab — état du projet (20/12/2026)
Règles et commandes : `AGENTS.md`. État courant uniquement ; anciens essais : `_archive/PROGRESSION_detail_2026-12-17.md`.

## Dernière étape : les 11 constats de l'audit corrigés (Claude Opus, 20/12)
- Suite : 20 tests, tous OK, aussi depuis un clone propre du dépôt ; pyflakes OK sur les 100+ fichiers Python suivis. Aucun test en jeu, aucun build, aucun déploiement.
- 1 sauvegarde atomique `838bd75` · 2 échanges retenus jusqu'à preuve disque `b4b0b16` · 3 rollback RAM `c286d24` · 4+5 blocage bidirectionnel et révocation des flux `ede3c16` (étapes précédentes).
- 8 progression limitée aux 25 jeux réels (`social_progress.GAMES`, égal au catalogue `rom_finder`, vérifié par test) et purge des lignes hors catalogue au démarrage du relais : `5899bde`.
- 6 dépendances déclarées (`cryptography`, `Pillow`, `pywin32`, `comtypes`) : `76cc31d`. `qtpy` non déclaré : simple secours quand Pillow manque.
- 7 mise à jour légère transactionnelle : originaux mis de côté dans `_maj_bak`, tout restauré si une étape échoue, reprise d'une mise à jour interrompue, verrou contre deux mises à jour simultanées, fichier `maj_installee.json` malformé toléré : `25fa845`, `1d83e7b` (5 tests).
- 9 `PKLab.spec` calcule ses chemins depuis son emplacement (`SPECPATH`), plus de `C:/pkmn` : `718c18b`. Même modification faite dans la copie de travail melonDS. Chemins vérifiés depuis les deux dossiers ; build NON lancé.
- 10 CI `.github/workflows/tests.yml` (tests + pyflakes, Windows, Python 3.11) : `5b6f501`. NON exécutée sur GitHub (rien n'est poussé).
- 11 README anglais/français/espagnol : description exacte de ce que Amis/coop envoient, conservation et suppression : `0243c86`. Le site `docs/` était déjà juste, inchangé.
- `relais_commit.py` corrigé (fichiers créés directement dans le dépôt ; une régression de copie introduite puis corrigée pendant la session, sans commit erroné) et couvert par 4 tests : `70fa78a`.

## NON testé / à faire par l'utilisateur
- Rien de tout cela n'a été testé en jeu ni dans un exe construit.
- Relais IONOS : NON redéployé. Pour activer les points 4, 5 et 8 côté serveur, recopier `app/social_progress.py`, `app/social_coop.py`, `app/social_relay.py` à jour (au premier démarrage, les lignes de progression de jeux inconnus sont supprimées).
- Échanges (point 2) : l'égalité stricte disque/état attendu peut laisser un échange en attente si le jeu modifie d'autres octets de la sauvegarde ; à observer en jeu.
- Coop entre deux vrais PC, manette physique, tous les jeux en échange/combat : NON testés.

## Tranche en cours
Aucune.

## Travail à préserver (ne pas commiter tel quel)
- Correctif natif melonDS NON validé : `app/app.py` (13 lignes), `app/shiny4.py` (2), `app/PKLab.spec` (3 lignes `melonds_guard.zip`) diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` non suivis. Exe expérimental `work/native-melonds-guard/pklab-dist/PKLab.exe` (sha256 `da8f5be58a36…`), F1/menu avec ancien state NON démontrés.

## Livraison
- 1.0.4 PUBLIÉE (vérifié le 20/12) le 19/12 02:29 UTC : `PKLab.exe` sha256 `0284baf159e3…` et AppImage `819c8dfa7c51…`, identiques à `C:/pkmn/FINAL/release-1.0.4-final`. VirusTotal 0/63 (commit robot `9ac7ad3`). Elle ne contient AUCUN des correctifs ci-dessus.
- Écart : le tag `v1.0.4` pointe sur `94413d5`, mais l'exe contient le code de `7e2b495` (vérifié dans l'exe : `social.js` ouvre les issues GitHub). Seules différences : 2 lignes (lien de signalement) + le site. Correction possible par l'utilisateur : `git tag -f v1.0.4 7e2b495` puis `git push -f origin v1.0.4`.
- Commit robot `9ac7ad3` intégré par merge `73ca0e9` (pages recopiées dans `site_pklab`). Dépôt local en avance seulement : `git -C C:\pkmn\github log origin/main..HEAD --oneline`.
- Coop GB/GBA/DS ; 3DS en pause (`COOP_PAUSED_GENS = 6, 7`). IPv6 annulé.

## Exe de test (20/12, merge `73ca0e9`)
- `C:\pkmn\_3dstest\exe_73ca0e9\PKLab.exe` sha256 `c06e883f435c…`, construit depuis un clone propre (sans melonDS en cours ; contenu vérifié dans l'archive).
- Vérifié : démarre en bureau caché (port 8732, données jetables), sert l'interface ; lance melonDS muet et lit Blanche (Gruikui 6) et Platine (Tortipouss 100, Mewtwo 100) = `banc/attendu.json` ; `detection.log` sans erreur.
- Vérifié hors émulateur avec le code de ce build : édition d'argent + réouverture sur copies Blanche, Platine, Diamant, Rubis (`.bak` créé, taille et équipe intactes, aucun temporaire). `em.sav`/`rf.sav` du banc sont vides (0xFF), pas un bug.
- Mise à jour légère, code de `c99518d` dans un dossier jetable (vrai zip de 1341 fichiers servi en HTTP local) : empreinte fausse refusée sans écriture ; 1.0.5 puis 1.0.6 exactes (fichiers retirés supprimés, aucun `_maj*` restant) ; version incohérente refusée ; processus tué à 5 instants : au redémarrage ancienne version intacte ou ressources de l'exe, jamais un mélange, reprise exacte à chaque fois. L'exe lui-même ne peut pas la faire en mode test (`UPDATABLE` faux).
- Échange en RAM 5G (point 3) sur Blanche réelle dans melonDS caché et muet, code de `c99518d` : panne simulée en pleine écriture → erreur + RAM identique (Gruikui 6) ; application → RAM exacte, jeu affiche Gruikui 9 ; réapplication refusée (`coop_trade_changed`).
- En mode test, l'exe n'accepte que les ROMs de `<PKLAB_TEST_DATA_DIR>\roms`. Lancer le code source en mode test demande `PKLAB_RES_DIR=<clone>` (sinon `data` introuvable ; l'exe n'est pas concerné). Scripts : `C:\pkmn\_3dstest\verif_20dec\` (`game_exe.py`, `maj_simulee.py`, `outer.py` + `inner.py`).
- Observé hors exe : `/api/volume` répond `available: False` (CoInitialize) quand le serveur tourne depuis le code source ; dans l'exe il marche. Le son reste coupé par `Volume = 0`. Non corrigé (pas reproduit dans le produit).
- NON testé : échange complet en ligne entre deux PKLab (relais + dialogue en jeu), sauvegarde disque après échange en jeu (point 2), jeux GBA/GBC dans cet exe, coop entre deux PC.

## Prochaine étape précise
1. Utilisateur : corriger le tag (`git tag -f v1.0.4 7e2b495`, `git push -f origin v1.0.4`), puis pousser `main` et vérifier que la CI GitHub passe au vert.
2. Utilisateur : recopier `app/social_progress.py`, `app/social_coop.py`, `app/social_relay.py` sur le relais IONOS et le redémarrer.
3. Un vrai échange 5G entre deux PKLab (l'utilisateur et un ami, ou deux PC) avec l'exe de test, en vérifiant la sauvegarde après « Sauvegarder » en jeu.
4. Si tout passe : monter `APP_VERSION` à 1.0.5, construire, publier.
