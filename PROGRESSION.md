# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape - visite guidée enrichie (29/12)
- L'utilisateur a choisi la visite guidée; ajouté 5 situations jouables : réordonner les bannières (drag natif + raccourci accessible), ouvrir une fiche, appliquer une triche simulée, régler la vitesse simulée, revoir clavier/manette. Le récap final est conservé. FR/EN/ES.
- Modifiés : `data/tuto.js`, `data/tuto.css`, `tests/playwright_tuto.py`; commit local `a7d8ad5`.
- Vérifié : `python -B -m unittest discover -s tests -q` → 814 tests OK, 1 ignoré ; Playwright tutoriel → 6 tests OK (dont 3 langues, glisser-déposer, toutes situations aux tailles/fonds couverts); `node --check data/tuto.js`; pyflakes du test OK.
- NON vérifié : comportement de vraies triches/vitesse dans un jeu (exemples du tuto seulement), fenêtre pywebview, manette physique, exe (aucun construit).
- Maquettes comparatives, archivées sous `_3dstest/tuto_alternatives/index.html`, restent indépendantes et inchangées.
- Après retour utilisateur, les 5 scènes ont été harmonisées avec des captures de jeu et des panneaux PKLab en surimpression; rendu Chromium vérifié à 1366 px et au format étroit. Commit local `1219d80`; Playwright tuto 6/6, JS et pyflakes OK. Le détecteur Impeccable ne trouve plus que le warning ancien de la bordure du dialogue, hors périmètre.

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
- Aucune sur le tutoriel; l'utilisateur peut le relancer via « ? » en bibliothèque.
- Quand l’aperçu local est autorisé, vérifier `site_pklab\experience-10.html` aux formats large et étroit et ajuster seulement le cadrage si nécessaire.
