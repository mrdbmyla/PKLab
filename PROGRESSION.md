# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape - tuto dans PKLab, puis 5 alternatives (29/12)
- Tuto intégré : `data/tuto.js`, `data/tuto.css`, 4 points de branchement dans `pklab.html` (boutons de l'accueil, feuille, script, focus rendu après `majGate`). 7 situations jouables + récap, FR/EN/ES, passable à tout moment, revu par « ? ».
- Testé : 814 tests Python (1 ignoré) ; `tests/playwright_tuto.py` 4/4 (5 tailles, 3 langues, 3 fonds, clavier) ; library, gamepad, fit, idle, modules OK. NON testé : vraie fenêtre, manette physique, exe (aucun construit).
- L'utilisateur a demandé 5 alternatives pour choisir : `_3dstest/tuto_alternatives/index.html` (1 visite guidée, 2 dialogue, 3 aventure, 4 stories, 5 missions). Maquettes en français, sur captures de la vraie page (`_essais/captures.py`), essayées dans Chromium à 3 tailles (`_essais/essai.py [dossier]`). NON testé : pywebview, manette, lecteur d'écran.

## Étape précédente - concept 10 du site
- `site_pklab/experience-10.html`, 10e article seulement, prototype local non commité et non publié ; rendu navigateur NON vérifié.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- Aucun pour cette étape.

## Problèmes ouverts
- Le rendu et le cadrage de `in-game.jpg` ne peuvent pas être confirmés avant qu’une prévisualisation locale autorisée soit disponible.

## Prochaine étape
- Attendre le choix de l'utilisateur entre le tuto intégré et les 5 alternatives, puis intégrer le choix dans `data/tuto.js` / `data/tuto.css` (3 langues, adapter `tests/playwright_tuto.py`).
- Quand l’aperçu local est autorisé, vérifier `site_pklab\experience-10.html` aux formats large et étroit et ajuster seulement le cadrage si nécessaire.
