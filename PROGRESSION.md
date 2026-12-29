# PKLab — 29/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — nouvelle direction visuelle du concept 10
- Retravaillé uniquement le 10e article de `site_pklab\experience-10.html`, en s’inspirant à haut niveau du grand visuel d’ouverture et du bandeau lisible de TCG Pocket, sans reprendre ses illustrations, textes, marque ou composition exacte.
- L’image principale reste la capture réelle `assets/in-game.jpg`; identité PKLab, titre « À toi de jouer ! », bandeau bleu et liens d’aide/coop.
- Les articles 1–9, l’en-tête et le JavaScript sont déclarés inchangés par empreintes SHA-256. Prototype local non commité, non publié; site public intact.
- Vérifications statiques : 10 articles; capture/asset et alt présents; lien d’aide valide; `node --check` OK. Impeccable final : seul advisory `repeating-stripes-gradient` (préexistant).
- Suite complète : `python -B -m unittest discover -s tests -q` — 814 tests exécutés, 0 échec, 1 ignoré.
- NON vérifié : rendu navigateur, cadrage exact et comportement responsive/interactions; prévisualisation intégrée refusée par la politique. NON testé en jeu. Documentation antérieure : commit `36d24f7`.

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
- Quand l’aperçu local est autorisé, vérifier `site_pklab\experience-10.html` aux formats large et étroit et ajuster seulement le cadrage si nécessaire.
