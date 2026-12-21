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
- Release v1.0.6 PUBLIÉE par l'utilisateur le 20/12 22:43 UTC (tag sur `7805e8b`), asset `PKLab.exe` = `_3dstest/exe_106_release/PKLab.exe` sha256 `d9f9170e0226…` (sans le crochet JIT). AppImage `exe_106_release/PKLab-x86_64.AppImage` `9b91d4a4ccd3…` pas encore jointe. Code poussé jusqu'à `fa3ed6c` (contient `b771672` crochet JIT, NON testé en jeu, et le retour arrière Soul Link). Exe de test JIT : `_3dstest/exe_106_test/PKLab.exe` `ee3e6954620d…`.
- `131d8b9` (ex-`53ee333`) : Soul Link — tout joueur prêt peut lier son Pokémon à un groupe existant (même arrivé tard, sauf groupe perdu/complet), « Ajouter un groupe » manuel (clé `m####`), l'espèce liée suit l'évolution (K.O. après évolution compté). `tests/test_soul_fix.py` (8 tests). Relais redéployé le 20/12 (`coop_soul_link` `ac6dbddf2de6…`, 71 profils, sauvegarde `/root/pklab-relais.9sYAL2`). NON testé en jeu. À livrer en 1.0.6.
- ROM B2 de l'utilisateur avec évolutions aléatoires (légendaires compris, sans filtre de force) : `_3dstest/evo_b2/out/` (script `run_evo.py`), copiée par l'utilisateur dans `Desktop\rom` ; fiche `.pklab.json` ajoutée à côté.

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

- `4357544` : retour arri�re de `08e716f` � la demande de l'utilisateur (chacun ne corrige que SON Pok�mon). Relais red�ploy� (`coop_soul_link` `d60c83cbcc94�`, sauvegarde `/root/pklab-relais.qkLtUV`) ; la table `coop_soul_party` et la colonne `edit` restent en base, ignor�es.
- Release 1.0.7 pr?te, NON publi?e, NON test?e en jeu : HEAD `d5a1603` (crochet JIT BW2 `b771672`, VSync Azahar coup?e `e6a9758`, conversion des anciens ?tats rapides coop BW2 `cf14562` avec copie `.ml1.avant_jit`, Soul Link pendant le ?4 coop `ee66fa1`). `_3dstest/exe_107b/` : `PKLab.exe` sha256 `a0aaa6d8131b?`, `PKLab-x86_64.AppImage` `14ec0bbd0ed3?` (essai sans fen?tre OK, 1.0.7), notes `notes_1.0.7_en.md`. Commits non pouss?s : depuis `e6a9758` jusqu'? HEAD.
- Mises ? jour (`d5a1603`) : maj l?g?re (zip `PKLab-maj.zip` via `app/make_update.py`) = rechargement de page sur la biblioth?que, sans red?marrage ; maj exe = red?marrage diff?r? tant qu'un jeu tourne (`_game_busy` : ?mulateur vivant, shiny4, chasse coop), donc melonDS n'est plus ferm?. Test `tests/test_update_restart.py`. NON test? en r?el. HUD 2 dresseurs BW2 : non corrig?, attente d'un dump via `_3dstest/diag_multi/diag.py` pendant un tel combat.
- Cimeti?re : n'importe quel joueur supprime un groupe perdu (`306d2ca`, table relais `coop_soul_buried`, tombe locale `st=buried`). Relais D?PLOY? le 21/12 (`coop_soul_link` `3301d9587806?`, sauvegarde `/root/pklab-relais.YyMOH8`). Pouss? jusqu'? `09a70c4`, CI verte. Captures au PC reconnues en direct (`3ff22e8`, lecture RAM des bo?tes BW/BW2/DP/Pt/HGSS, sources Real96 PokeLua + PKHeX, r?f. au d?but du combat puis toutes les 400 ms) + 2e adversaire en double sauvage. NON test? en jeu.
- Carte ? Ta derni?re partie ? retir?e de la biblioth?que (`20a66d5`, HTML/CSS/JS supprim?s, fond ? derni?re capture ? conserv?). Livrables ? jour dans `_3dstest/exe_107b/` (exe_107/PKLab.exe verrouill? car lanc? par l'utilisateur). NON v?rifi? visuellement.
- Panneau ? Lier mon ?quipe / Place n ? retir? de l'UI Soul Link (`f04a04d`), ? la demande de l'utilisateur. Le code tracker/soul_link `soul_team` reste (inutilis? par l'UI, test?). NON test? dans l'UI r?elle.
- Cimeti?re Soul Link (`4a3e236`) : boutons ? Faire revivre ? (si ma ligne est `dead`) et ? Supprimer ? (efface ma ligne) sur mes propres Pok?mon uniquement ; `tracker.soul_revived` emp?che la re-mort tant que PV = 0, lev?e d?s PV > 0. Test `tests/test_soul_revive.py`. NON test? en jeu ni dans l'UI r?elle. i18n : `python app\build_i18n.py C:\pkmn\_pokeapi_csv`.
- Revue ind?pendante Codex Astra (21/12) des commits 1.0.7 + contre-v?rification : corrig?s `e36133f`, `5781598`, `4f1c5ec`, `12630f5` (?change invit?s non amis r?ellement visible, K.O. ?4 par fen?tre avec snapshot, re-scellement s?r + r?cup?ration si conversion interrompue (m?me taille/date), en-t?te MELN, PID en double ignor?s, chat priv? r?serv? aux amis accept?s). ?cart assum? : deux Pok?mon distincts au m?me PID (?1/2^32 ou clone) ? si l'un part au PC, l'autre peut ?tre mis K.O. ; identit? projet = PID.
- Mise ? jour auto V?RIFI?E de bout en bout le 21/12 (`_3dstest/maj_test_tools/maj_e2e.py`, bureau cach?, port 8732, LOCALAPPDATA du bac ? sable) : 1.0.5 ? 1.0.6 en 2 s, red?marrage OK, `.old` supprim?. Release v1.0.6 en ligne : exe REMPLAC? par l'utilisateur par `exe_106_test` (`ee3e6954620d?`, m?me num?ro 1.0.6 ? les joueurs d?j? en 1.0.6 ne le re?oivent pas) + AppImage `9b91d4a4ccd3?` ; ses notes citent encore ? any player can change any player's Pok?mon ? (retir?). `4bce022` : nouvel essai auto au lancement suivant si le t?l?chargement a ?chou? (hors `needExe`).
- `e3bf58c` : ?changes coop entre invit?s non amis autoris?s c?t? relais (avant : `is_friend` exig? ? `coop_trade_unavailable`), blocage toujours v?rifi? dans les deux sens. Relais D?PLOY? (`social_coop` `063a975e3036?`, sauvegarde `/root/pklab-relais.Awq5VI`). `b395116` : la fiche d'?change s'affiche pour un membre de la coop non ami (avant : cach?e dans la fiche ami). NON test? en jeu ni ? l'?cran.
- `ee66fa1` : Soul Link gardé actif pendant le ×4 coop BW2 (avant : fermé pendant la veille coop → morts non partagées, K.O. non appliqués) ; K.O. appliqué dans les 4 fenêtres ; un Pokémon « dead » (le sien) est aussi remis K.O. après soin. NON testé en jeu. Inclus dans exe_107.
