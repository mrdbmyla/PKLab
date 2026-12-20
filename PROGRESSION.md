# PKLab — État au 20/12/2026 (soir)
Source : `C:\pkmn` ; historique local : `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape : tout ce qui se corrige sans contrôle du PC est corrigé
- B12 : clé coop par paire, transport v2, anti-rejeu, compatibilité 1.0.4 testée sur le code du tag (`e2ad209`, `20708c2` retire le repli sur l'id de session).
- Audit complet (13 constats) traité, chaque correctif relu par une session ou un fournisseur différent de l'auteur :
  - Relais : purge DM par compteur non réutilisable (`9f212e2`), blocage dans les deux sens dans les salons (`9bc421d`) et le chat de combat (`238be99`, `103b53f`, `ecda481` version de blocage, `449a493`, `9ffcb73`, `997a999`, `d5c424b`, `7cc3c10` index inverse).
  - Échanges directs : preuve disque par comptage d'identités stables, soldes en delta, réapplication après soft reset, sortie explicite confirmée par le joueur et refusée si la sauvegarde ne contient pas l'échange (`70e058c` … `c71f6a9`, `1c85607`, `abe2688`, `27e5d36`).
  - Updater : zip sans sha256 refusé (`3690b9f`, `db5d699`), validation par placement de `maj_installee.json`, liste fsyncée des nouveaux fichiers, nettoyage des restes de l'ancien updater (`29e562a`, `1faeea9`). 571 + 723 cas de double crash simulés sans incohérence.
  - Tracker : journal illisible gardé en `.corrompu` numéroté, fsync, PermissionError signalée une fois (`c592ac9`, `a5c9683`).
  - Suppression de compte quand le relais ne connaît plus l'identité (`2461a2b`). Écritures atomiques INI/`melonDS.toml` (`88449f7`) et extraction d'émulateur (`cb599d7`). Journal des abandons de reprise d'état (`14b5ca8`).
- Relais IONOS DÉPLOYÉ le 20/12 16:49 UTC par `_3dstest/deploy/deploy_relais.sh deploy` : 9 modules (avec `coop_stream`, `coop_battle_stream`), empreintes serveur = dépôt (`social_relay` `e454897321ad…`, `social_messages` `8ffad09fee6e…`, `coop_battle_stream` `181e58f90e04…`), service actif, `POST {}` public → 401, flux 8791 refus propre 1008, 69 profils, `quick_check ok`. Sauvegarde et anciens fichiers : `/root/pklab-relais.O2SJIj`.
- Fichiers `.bak`/`.orig`/`.avant_ortho` de `app/` déplacés (réversible) dans `_3dstest/archive_bak_20dec/app/`.

- Soul Link équipe (`906b319`) : jusqu'à 6 Pokémon d'équipe liés par place (`t1`–`t6`) entre 2 à 4 joueurs, soit automatiquement dans l'ordre de l'équipe (« Lier mon équipe dans l’ordre »), soit par choix manuel ordonné (« Lier ces Pokémon ») ; starter et liens par zone inchangés. `tests/test_soul_team.py` (8 tests, RED puis GREEN). Relais redéployé le 20/12 21:54 (`coop_soul_link` `f7ba4e2263d0…`, 71 profils, `quick_check ok`, public 401 ; sauvegarde `/root/pklab-relais.upwZfC`). Clients 1.0.4 : les groupes `t*` leur apparaissent « En attente » (ils ne les envoient pas). NON testé en jeu.

- Exe de test pour l'utilisateur (20/12 22:57), construit depuis un clone propre de `c662e67` (`prep_build.py`, sans le correctif melonDS) : `_3dstest/exe_c662e67/PKLab.exe` sha256 `b1ee12cd7615…`, version affichée 1.0.5 (non montée). `check_exe.py` OK, `social.js` avec le Soul Link d'équipe embarqué.

- `8a8f6c8` : grille « Place 1..6 » du Soul Link d'équipe ; `autoUpdate()` installe au démarrage une mise à jour légère vérifiée (sha256), une seule tentative par version (`pklab.majAutoTried`). Poussé sur `origin/main` le 20/12 (`ac6507d..8a8f6c8`), CI « Tests » n°2 verte.
- Release 1.0.5 prête, NON publiée (pas de tag) : `_3dstest/exe_8a8f6c8/` (clone propre de `8a8f6c8`) — `PKLab.exe` sha256 `0433e6983559…`, `PKLab-x86_64.AppImage` `c6ead5d34b6f…` (essai sans fenêtre OK, version 1.0.5), notes `notes_1.0.5.md`. Pas de zip léger : les 1.0.4 ont besoin du nouvel exe. L'utilisateur publie la release `v1.0.5` sur GitHub.

- Release v1.0.5 publiée par l'utilisateur le 20/12 22:09 UTC (exe + AppImage).
- Release 1.0.6 prête, NON publiée : `APP_VERSION` 1.0.6, poussé jusqu'à `2025e27` (confirmations navigateur retirées pour corbeille ROM, préréglage, Pokédex, retrait Pokémon, corrections Soul Link ; gardées pour compte, blocage, don, fermeture du jeu, modifications non enregistrées). Assets à publier : `_3dstest/exe_106c/` (clone propre de `2025e27`) — `PKLab.exe` sha256 `19dab9d18ccc…`, `PKLab-x86_64.AppImage` `fb483f3fc069…` (essai sans fenêtre OK, 1.0.6), notes `notes_1.0.6_en.md`. `_3dstest/exe_106/` et `exe_106b/` = builds précédents (`2606a3a`), ouvert par l'utilisateur, à NE PAS publier.
- `08e716f` : Soul Link — tout joueur prêt peut changer le Pokémon de n'importe quel joueur d'un groupe (choix dans l'équipe réelle partagée `coop_soul_party`, K.O./raté/en vie), compteur `edit` par ligne : le client corrigé adopte (`Tracker.soul_adopt`), une synchro avec `edit` plus ancien ne peut pas écraser (sauf K.O.) ; effacer la ligne d'un autre interdit. `tests/test_soul_edit_others.py` (7). Relais redéployé (`coop_soul_link` `556aa722d825…`, colonne `edit` ajoutée, sauvegarde `/root/pklab-relais.T10YDE`). NON testé en jeu.
- `131d8b9` (ex-`53ee333`) : Soul Link — tout joueur prêt peut lier son Pokémon à un groupe existant (même arrivé tard, sauf groupe perdu/complet), « Ajouter un groupe » manuel (clé `m####`), l'espèce liée suit l'évolution (K.O. après évolution compté). `tests/test_soul_fix.py` (8 tests). Relais redéployé le 20/12 (`coop_soul_link` `ac6dbddf2de6…`, 71 profils, sauvegarde `/root/pklab-relais.9sYAL2`). NON testé en jeu. À livrer en 1.0.6.
- ROM B2 de l'utilisateur avec évolutions aléatoires (légendaires compris, sans filtre de force) : `_3dstest/evo_b2/out/` (script `run_evo.py`), copiée par l'utilisateur dans `Desktop\rom` ; fiche `.pklab.json` ajoutée à côté.

- Exe de test avec le crochet statique : `_3dstest/exe_106d/PKLab.exe` (clone propre de `4341ffb`, sha256 `b3641d6e00a8…`, version 1.0.6) — pour l'utilisateur, PAS pour la release.
- `b771672` (NON poussé, NON inclus dans exe_106c) : JIT gardé en coop B2/N2 grâce au crochet statique (`app/bw2_coop_patch.py`, `tests/test_bw2_jit.py`, 10 tests). Préparation vérifiée hors émulateur sur une copie de la ROM B2 randomisée de l'utilisateur (seul l'ARM9 change, FRAME_CALL redirigé). NON testé en jeu. Plan de test (PC inactif, bureau caché, melonDS de test sous `C:\pkmn\melonds`, relais local, jamais le port 8731) : 1) lancer B2 vanilla puis randomisée en solo via la copie patchée → démarrage, sauvegarde écrite à côté de la ROM d'origine ; 2) coop à 2 instances → partenaire visible, déplacements, `[JIT] Enable = true` dans le toml ; 3) ×20/×100 : FPS du titre nettement > sans JIT ; 4) synchro Tcheren (compare-and-store) ; 5) état rapide 1 chargé avec et sans patch (refus attendu si incohérent) ; 6) Chasse ×4 coop. Si échec : `PKLAB_BW2_JIT=0` ou retour arrière de `b771672`.

## Testé / NON testé
- `Ran 151 tests in 12.340s — OK` ; pyflakes `app tests` sans sortie ; dépôt propre ; écart `app.py` `1	13`.
- Test en émulateur du 20/12 (avant ces correctifs) : pont mGBA, cartes 3G/4G, détection DS, saison/Multi Exp, embed validés (`_3dstest/exe2m/valid_20dec/`).
- NON testé en jeu / entre deux PC : B12 réel (NAT, client 1.0.4 + nouveau), échanges directs et boutons de résolution, chat de combat après blocage, randomiseur, carte 5G (reprise d'état à confirmer via `[State 1]` dans `detection.log`), 3DS, mise à jour réelle de l'exe, correctif melonDS.

## Tranche en cours
Aucune ; aucun test RED.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 1/13), `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py` (corrigé le 20/12 : TOML du runtime courant, anciens `pklab-*` nettoyés ; test hors dépôt `_3dstest/melonds_runtime_test/`), `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.

## Commits et exécutables
90 commits locaux au-dessus de `origin/main` avant ce relais. Aucun push, aucun exe construit. La CI GitHub (numpy, pymem, cryptography, websockets) n'a pas encore tourné.

## Limites acceptées (documentées dans `agents/connaissances.md`)
Relais de confiance (peut dériver les clés coop) ; rejeu possible après reconnexion (< 60 ms) ; adresse UDP non vérifiée ; faux positif d'échange par coïncidence de crédit ; combattant au chat entièrement filtré garde l'ancien affichage jusqu'au message suivant ; `block_version` global ; après un retour arrière du relais, liens coop en double pour les duos ouverts (non vérifié sur 1.0.4).

## Prochaine étape (exige le contrôle du PC ou une décision)
1. Tests en jeu sur copies (PC inactif 60 s) : `python _3dstest\exe2m\valid_20dec\rando.py`, reprise d'état Blanche + carte 5G, échanges directs, coop B12 entre deux instances.
2. Valider ou abandonner le correctif melonDS.
3. Sur décision de l'utilisateur : push (CI réelle), build et release 1.0.6.
