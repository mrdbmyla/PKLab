# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — bouton Controls and screens (29/12)
- Amélioré `.dsm-menu-label` dans `pklab.html` : fond et bordure visibles, texte contrasté en gras, taille/hauteur accrues, états survol/actif et focus clavier. Transition limitée à la bordure pour éviter une baisse passagère du contraste.
- Ajout du test Playwright `test_embedded_game_menu_control_is_visible_and_contrasting` pour la visibilité, le contraste WCAG 4.5:1 et le poids du texte sur les trois thèmes; il vérifie aussi l’état actif. Commit local `03a3e3e`.
- Vérifié : `python -B -m unittest playwright_library -q` → 7 tests, OK; `python -m pyflakes tests\playwright_library.py` → aucune sortie; `python -B -m unittest discover -s tests -q` → 814 tests, OK, 1 ignoré.
- Aperçu Chromium : styles calculés vérifiés en thème sombre; contrôle rendu à 147 × 34 px avec texte #f5f5f5 et fond #19191c. Le menu réel requiert un jeu actif, donc son rendu dans l’émulateur n’a pas été vérifié.
- NON testé en jeu ni dans la fenêtre pywebview. Aucun exe construit; l’exe existant ne contient pas ce changement.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- Aucun.

## Problèmes ouverts
- Rendu dans un jeu actif, pywebview et exe non validé.

## Prochaine étape
- Au prochain essai UI avec jeu actif, vérifier le menu « Controls and screens » et ses états clavier/survol.
