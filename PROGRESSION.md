# PKLab — relais du 30/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — refonte des 30 directions visuelles
- Après rejet explicite de la planche précédente, remplacement complet de `C:\pkmn\site_pklab\experience-30.html`; aucune page publique, autre maquette ou autre fichier produit modifié.
- Nouvelle structure : 30 premiers écrans pleine taille empilés, index et navigation de planche; directions et compositions réécrites, pas un recoloriage des vignettes antérieures.
- Pistes (noms/références consignés dans les légendes du HTML) : Alphabet machine/Stedelijk; Stratifié/Memphis; Compté à la main/Dear Data; Page blanche/Brodovitch; Acide/Designers Republic; Photocopie/Sniffin’ Glue; Grand bazar/Donki; Bloc à bloc/Messenger; Bleu unique/Yves Klein; Couloir rapide/Lando Norris; Aluminium/teenage engineering; Partition libre/Cardew; Grande gueule/Tomaszewski; Ligne d’horizon/Kenya Hara; Étui déplié/Geigy; Paquebot/Cassandre; Fillmore/Wes Wilson; Courbes de niveau/swisstopo; Deux encres/Hato Press; Salle verte/Rijksmuseum; Aqua 2006/Frutiger Aero; Index brut/Brutalist Websites; Petit objet/Think Small; Largeur variable/Exat; Pièces emboîtées/Enzo Mari; Enseigne du désert/Neon Museum; Béton banché/Barbican; Pavillons/Code international des signaux; Alphabet plastique/Vasarely; Figures noires/Exékias.
- Contrôles finaux : 30 articles et IDs uniques; 42 images avec alt; 23 ressources image/SVG locales; cibles locales/fragments valides; JavaScript validé par Node. Suite `python -B -m unittest discover -s tests -q` : 813 tests, 0 échec, 1 ignoré.
- Détecteur Impeccable exécuté une fois; corrections manuelles postérieures non rescannées. Restent signalées : 2 alertes de contraste direction 28, 15 alertes de marges serrées (compositions fond perdu en partie intentionnelles), 5 effets intentionnels.
- Aucun navigateur/aperçu lancé (interdit). Rendu, responsive réel, cadrage et interactions visuelles : NON vérifiés. Polices Google Fonts distantes : apparence typographique dégradée hors connexion.
- Cette planche locale est non commitée/non publiée. Le précédent relais documentaire `8a7e855`/`f08043b` concernait l’ancienne planche et est dépassé.

## Tranche en cours
- Aucune.

## Travail à préserver / contraintes
- Travail étranger : `rust_miroir\rust\crates\pklab-app\src\routes.rs`; ne pas modifier. Ne pas lancer `_3dstest\rust_proto\lot.py`.
- Correctif natif melonDS NON validé : `app\app.py` (écart 13/1, modifier les deux copies par script), `app\shiny4.py` (écart 2 lignes), `app\PKLab.spec`, `app\melonds_runtime.py`, `app\melonDS-1.1-state-rom.patch`, `app\melonds_bundle\melonds_guard.zip` hors dépôt.
- Pas de push/release. Commits locaux seulement; l’utilisateur publie lui-même.
- Tests émulateur exclusivement sur copies dans `_3dstest`, audio muet, bureau caché et PC inactif 60 s. Port 8731 réservé à l’utilisateur.

## Exes construits
- Aucun.

## Problèmes ouverts
- Qualité visuelle non confirmée dans un rendu réel; corriger seulement après aperçu explicitement autorisé.
- Contrastes et marges des directions 28 et fond perdu à réexaminer visuellement; les corrections après Impeccable n’ont pas été rescannées.

## Prochaine étape
- Attendre le retour de l’utilisateur sur ces 30 directions. Ne pas lancer d’aperçu local ni publier sans autorisation explicite.
