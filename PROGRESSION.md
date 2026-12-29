# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — reconstruction exe (29/12)
- Reconstruit depuis le clone propre `C:\pkmn\_3dstest\build_03a3e3e_20261229`, HEAD `06791b8` (inclut le menu Controls and screens de `03a3e3e`), avec le venv dédié Python 3.11.9 / PyInstaller 6.22.3. Les 17 fichiers suivis divergents de `C:\pkmn` n’ont pas été modifiés.
- Exe de test : `C:\pkmn\_3dstest\exe_909facb\PKLab.exe`, 100 170 826 octets, SHA-256 `909facbfcf2e`.
- Validation archive : version 1.0.7; contrôles `social_progress`, `updater`, `save_editor`, `coop_trade_live` OK; HTML embarqué contient `.dsm-menu-label` et la taille 13 px. `melonds_runtime` et `melonds_guard.zip` absents comme attendu du code commité.
- Essai réel de l’exe en bureau caché et sur copies muettes `_3dstest` : `essai_exe.py` → **9/9 conformes**, DS et mGBA, journal 15 lignes sans erreurs. Un premier essai n’était pas valide : le port 8732 était pris par l’aperçu statique; serveur de test identifié et arrêté, puis nouvel essai concluant.
- Suite source : 814 tests OK, 1 ignoré. Build avec avertissements non bloquants sur sous-module Android optionnel et tables `pycparser`.
- Exe envoyé par LocalSend : `ENVOYÉ` à Handsome Raspberry, hash court `909facbfcf2e`. Aucun exe placé dans `FINAL`; aucun push/release.
- NON vérifié : apparence visuelle du menu dans une vraie fenêtre pywebview/jeu; le test exe valide le lancement et la lecture des équipes, pas ce rendu.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- `C:\pkmn\_3dstest\exe_909facb\PKLab.exe` — SHA-256 court `909facbfcf2e`, testé et envoyé.

## Problèmes ouverts
- Rendu visuel du menu dans l’exe/pywebview non vérifié.

## Prochaine étape
- Tester le rendu du menu en fenêtre pywebview avec un jeu actif, sans toucher à l’exe installé dans `FINAL`.
