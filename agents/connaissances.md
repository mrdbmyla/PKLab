# PKLab — connaissances vérifiées (relire avant tests, builds, déploiements)
Une ligne par leçon : constat → solution, avec la date. Générales (Windows, SSH, PyInstaller) : `C:\Users\xKiiN\.config\opencode\CONNAISSANCES.md`.

## Tests en émulateur / exe
- Exe de test : `PKLAB_PORT=8732` + `PKLAB_TEST_DATA_DIR=<dossier>` ; il n'accepte que les ROMs de `<dossier>\roms` (« Choisis une copie de la ROM… »). Son coupé : créer `<dossier>\melonds\melonDS.toml` avec `[Instance0.Audio]` `Volume = 0` avant le lancement (conservé par PKLab), puis `POST /api/volume {"muted": true}`. Bureau caché : `win32service.CreateDesktop` + `STARTUPINFO.lpDesktop` ; les melonDS enfants en héritent. Script : `_3dstest\verif_20dec\game_exe.py` (exe choisi par `PKLAB_TEST_EXE`). (20/12/2026)
- Code source en mode test : ajouter `PKLAB_RES_DIR=<clone>`, sinon `data` est cherché dans le dossier de test (`FileNotFoundError base_stats.json`) ; l'exe n'est pas concerné. Depuis le source, `/api/volume` répond `available: False` (CoInitialize) ; dans l'exe il marche. (20/12/2026)
- Équipes de référence du banc : `_3dstest\banc\attendu.json` (Blanche : Gruikui 6 ; Platine : Tortipouss 100, Mewtwo 100). `banc/roms/em.sav` et `rf.sav` sont vides (0xFF). (20/12/2026)
- Échange RAM 5G testable sans réseau : `coop_trade_live.ds_live(STATE.nds, STATE.nds_party_addr, disque, jeu)`, `snapshot` → `save_editor.edit_mon` → `changes` → `apply`. Script : `_3dstest\verif_20dec\outer.py` + `inner.py`. (20/12/2026)
- Mise à jour légère : impossible depuis l'exe en mode test (`UPDATABLE` faux). Banc réel : `_3dstest\verif_20dec\maj_simulee.py` (vrai zip, HTTP local, processus tué en cours). (20/12/2026)

## Build et publication
- Construire depuis un clone propre : `_3dstest\verif_20dec\prep_build.py <dossier>` (copie data/boxart/bundles non suivis, exclut `melonds_guard.zip`), puis PyInstaller dans `<dossier>\app` ; contrôle du contenu : `check_exe.py`. (20/12/2026)
- AppImage sans téléchargement : extraire l'AppImage précédente (`--appimage-extract`) et la passer en `RUNTIME_APPDIR` + `EMU=<extrait>/usr/share/pklab/emulators` à `build_appimage.sh` (`TOOL_CACHE=/root/pkbuild/dl`). Script : `_3dstest\verif_20dec\appimage_105.sh` ; essai sans fenêtre : `appimage_smoke.sh` (`/api/check-update?local=1` donne la version). (20/12/2026)
- La version n'est que dans `app/paths.py` (`APP_VERSION`) ; les pages du site sont mises à jour par le robot VirusTotal après la release. (20/12/2026)

## Relais social (IONOS)
- Accès : `ionos.sh` du pilote (`C:\Users\xKiiN\Documents\Codex\2026-12-13\c-pkmn\work\pklab-social-pilot\`), service `pklab-social`, code `/opt/pklab-social`, base `/var/lib/pklab-social/social.sqlite3`, Python 3.10 (vérifier la syntaxe avec `ast.parse(..., feature_version=(3, 10))`). Lecture des empreintes : `_3dstest\deploy\check_105.sh` ; déploiement avec essai et retour arrière : `deploy_105.sh check|deploy`. (20/12/2026)
- Fichiers du relais : `social_relay`, `social_coop`, `social_progress`, `social_messages`, `coop_spectate_store`, `coop_soul_link`, `coop_trade_store`. Un changement dans l'un exige souvent les autres (`social_coop` importe `is_blocked` de `social_messages`) : toujours comparer les 7 empreintes. Santé : `POST {}` anonyme → `401 identity`. (20/12/2026)
