# PKLab — 28/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — centrage horizontal des pseudos Coop 3DS
- Corrigé dans `d1b613f` (local, NON poussé). La projection utilisait la demi-hauteur comme focale horizontale puis divisait encore par l’aspect caméra : l’écart horizontal était trop comprimé vers le centre. La conversion utilise désormais la largeur du viewport et le ratio caméra une seule fois.
- `Herald::labels` centre X sur la projection du point de l’avatar, et conserve Y projeté après le décalage vertical `+145`; la caméra inclinée ne décale plus le pseudo latéralement.
- TDD : le test caméra échouait avant le correctif (`228.59` au lieu d’environ `247.8`); GREEN après. Test de régression de l’ancre avec caméra roulée GREEN.
- Vérifié : `python C:\pkmn\rust\cargo.py check` — fmt OK, Clippy strict OK, 880 tests Rust passés, 0 échec, 27 ignorés. Python : 813 passés, 0 échec, 1 ignoré. `demandes_fen.py or` démarre l’exe sans `PKLAB_RES_DIR`; `page_fen.py playwright_ctr_soul` : 6/6.
- Vu en jeu sur deux copies et deux fenêtres : Soleil et Ultra-Soleil; captures `exe2m\ctr23\duo\captures_S\01-marche.png` et `captures_US_centered\01-marche.png`. ROMs et sauvegardes sources non touchées.
- Exe empaqueté depuis `d1b613f` et testé : `_3dstest\rust_exe_110w\PKLab.exe`, SHA-256 `71E3B7CD1ACA…`; LocalSend confirmé vers Handsome Raspberry.
- NON vérifié : autres éditions que S/US pour le centrage des pseudos; aucun profil caméra 6G ajouté. Décalage vertical `+145` toujours heuristique.

## État Coop 3DS et prochaine étape
- Les huit éditions RO/AS/Y/X/S/M/US/UM ont profils, boîtes et lecteurs de position. Coop réelle à deux vue sur RO, Y, S et US. X, AS, M et UM restent NON testées en Coop réelle.
- Caméra et pseudos projetés actuellement limités à Soleil et Ultra-Soleil. Ne pas extrapoler à X/AS/M/UM ou aux caméras 6G.
- Étape suivante si reprise de cette branche : étudier/calibrer les autres chaînes caméra sur copies avant de les activer; ne pas retoucher la hauteur sans preuve visuelle.
- NON testé : deux vrais PC par Internet, 3/4 joueurs, sessions longues, autres jeux 3DS et relai en ligne.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Le commit `d1b613f` et les commits antérieurs sont locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.
