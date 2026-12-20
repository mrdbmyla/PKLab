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
- Relais IONOS DÉPLOYÉ par l'agent le 20/12 03:04 UTC (`_3dstest\deploy\deploy_105.sh`, accès via `ionos.sh` du pilote) : avant, le serveur avait encore les anciennes versions (= commits `1747625`, `fa63326`, `6d4efe5`, `dda1cef`, copies dans `_3dstest\deploy\serveur_avant_105\`). Essai préalable sur copie de la base (port 8799) : 0 ligne de progression purgée sur 6, 69 profils, `quick_check` ok. Après : service actif, `401 identity` en local et via `https://social.pklab.fr`, empreintes `social_relay.py` `faac55c9a522`, `social_coop.py` `5fc3e20eb16a`, `social_progress.py` `558ae847347b`, `social_messages.py` `7fb9c68536aa`. Sauvegarde base + anciens fichiers : `/root/pklab-105.YRvcd3` sur le serveur (retour arrière = réinstaller `previous/*` puis `systemctl restart pklab-social`). Deux dossiers d'essai `/root/pklab-105.*` (copies de base) laissés sur le serveur.
- Échanges (point 2) : l'égalité stricte disque/état attendu peut laisser un échange en attente si le jeu modifie d'autres octets de la sauvegarde ; à observer en jeu.
- Coop entre deux vrais PC, manette physique, tous les jeux en échange/combat : NON testés.

## Tranche en cours
Aucune.

## Travail à préserver (ne pas commiter tel quel)
- Correctif natif melonDS NON validé : `app/app.py` (13 lignes), `app/shiny4.py` (2), `app/PKLab.spec` (3 lignes `melonds_guard.zip`) diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` non suivis. Exe expérimental `work/native-melonds-guard/pklab-dist/PKLab.exe` (sha256 `da8f5be58a36…`), F1/menu avec ancien state NON démontrés.

## Livraison
- 1.0.4 PUBLIÉE (vérifié le 20/12) le 19/12 02:29 UTC : `PKLab.exe` sha256 `0284baf159e3…` et AppImage `819c8dfa7c51…`, identiques à `C:/pkmn/FINAL/release-1.0.4-final`. VirusTotal 0/63 (commit robot `9ac7ad3`). Elle ne contient AUCUN des correctifs ci-dessus.
- Tag `v1.0.4` corrigé sur `7e2b495` (code exact de l'exe), vérifié le 20/12.
- `main` poussé jusqu'à `ac6507d` ; CI « Tests » verte sur GitHub pour ce commit (première exécution).
- Coop GB/GBA/DS ; 3DS en pause (`COOP_PAUSED_GENS = 6, 7`). IPv6 annulé.
- 1.0.5 PRÊTE, NON publiée : `C:\pkmn\FINAL\release-1.0.5\` (consignes + notes anglaises dans `PUBLIER_v1.0.5.txt`). Code `5b83b0d` (`APP_VERSION = "1.0.5"`). `PKLab.exe` sha256 `85f7cef1f86c…` (clone propre, sans melonDS en cours, contenu vérifié ; lit Blanche et Platine en bureau caché). `PKLab-x86_64.AppImage` sha256 `ae86e3c16f03…` (WSL Ubuntu 24.04, hors ligne, Python 3.12.16 et émulateurs repris tels quels de l'AppImage 1.0.4 ; démarre sans fenêtre, annonce 1.0.5, sert l'interface, sans erreur). Scripts : `verif_20dec\prep_build.py`, `appimage_105.sh`, `appimage_smoke.sh`, `check_exe.py`.
- Échange 5G réel entre deux PKLab avec l'exe de test : réussi d'après l'utilisateur (20/12).

## Exe de test (20/12, merge `73ca0e9`)
- `C:\pkmn\_3dstest\exe_73ca0e9\PKLab.exe` sha256 `c06e883f435c…`, construit depuis un clone propre (sans melonDS en cours ; contenu vérifié dans l'archive).
- Vérifié : démarre en bureau caché (port 8732, données jetables), sert l'interface ; lance melonDS muet et lit Blanche (Gruikui 6) et Platine (Tortipouss 100, Mewtwo 100) = `banc/attendu.json` ; `detection.log` sans erreur.
- Vérifié hors émulateur avec le code de ce build : édition d'argent + réouverture sur copies Blanche, Platine, Diamant, Rubis (`.bak` créé, taille et équipe intactes, aucun temporaire). `em.sav`/`rf.sav` du banc sont vides (0xFF), pas un bug.
- Mise à jour légère, code de `c99518d` dans un dossier jetable (vrai zip de 1341 fichiers servi en HTTP local) : empreinte fausse refusée sans écriture ; 1.0.5 puis 1.0.6 exactes (fichiers retirés supprimés, aucun `_maj*` restant) ; version incohérente refusée ; processus tué à 5 instants : au redémarrage ancienne version intacte ou ressources de l'exe, jamais un mélange, reprise exacte à chaque fois. L'exe lui-même ne peut pas la faire en mode test (`UPDATABLE` faux).
- Échange en RAM 5G (point 3) sur Blanche réelle dans melonDS caché et muet, code de `c99518d` : panne simulée en pleine écriture → erreur + RAM identique (Gruikui 6) ; application → RAM exacte, jeu affiche Gruikui 9 ; réapplication refusée (`coop_trade_changed`).
- En mode test, l'exe n'accepte que les ROMs de `<PKLAB_TEST_DATA_DIR>\roms`. Lancer le code source en mode test demande `PKLAB_RES_DIR=<clone>` (sinon `data` introuvable ; l'exe n'est pas concerné). Scripts : `C:\pkmn\_3dstest\verif_20dec\` (`game_exe.py`, `maj_simulee.py`, `outer.py` + `inner.py`).
- Observé hors exe : `/api/volume` répond `available: False` (CoInitialize) quand le serveur tourne depuis le code source ; dans l'exe il marche. Le son reste coupé par `Volume = 0`. Non corrigé (pas reproduit dans le produit).
- NON testé par un agent : jeux GBA/GBC dans ces exes, coop entre deux PC sur deux réseaux, AppImage sur un vrai bureau Linux.

## Prochaine étape précise
1. Utilisateur : publier la 1.0.5 en suivant `C:\pkmn\FINAL\release-1.0.5\PUBLIER_v1.0.5.txt` (push, tag `v1.0.5` sur `5b83b0d`, release avec les deux fichiers).
2. Agent, après publication : vérifier la release (empreintes des fichiers en ligne = dossier local), la CI et le commit VirusTotal du robot, puis l'intégrer par merge.
