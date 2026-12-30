# PKLab — relais du 30/12/2026
Source : `C:\pkmn` ; dépôt : `C:\pkmn\github`. Répondre en français. Lire `AGENTS.md`.

## Dernière étape — accueil bleu nuit, inspiration Store
- Refonte locale des trois pages d’accueil : `site_pklab\index.html`, `site_pklab\fr\index.html`, `site_pklab\es\index.html`, à la demande de l’utilisateur. Inspiration : navigation claire, collections à parcourir et mise en scène éditoriale de l’Apple Store; aucun texte/visuel Apple repris.
- Suite demandée le 30/12 : le titre « Ce que PKLab fait pour toi » est remplacé par « Juste PKLab. Rien d'autre à installer. » (et traductions EN/ES); la section du rail suivant a un titre distinct. Les cinq mentions demandées sont en gras sur les trois pages.
- Les trois accueils utilisent les 11 nouvelles captures réelles du dossier `site_pklab\assets\captures-rust` (JPEG 2000×1070). Le carrousel présente les 11; le rail des fonctions associe les captures combat, carte, historique, fiche, randomizer, shiny et éditeur aux bons onglets, avec écrans amis/groupes pour amis, coop et Soul Link.
- Ajout de `site_pklab\css\home.css`, chargé seulement par les accueils; `site_pklab\DESIGN.md` consigne le nouveau système. Brief interne : `site_pklab\.impeccable\surfaces\index-html.md`.
- Dernière demande : bouton VirusTotal déplacé dans le groupe des CTA du premier écran en FR/EN/ES. La démo « Essaie » affiche désormais la capture Rust `pasted-image-8.jpg`; cadrage élargi pour la montrer entière, transitions et bouton Rejouer conservés. Le jeu et la fenêtre Triches gardent leurs séquences existantes.
- Retour utilisateur : le montage 3D superposé ne rendait pas la nouvelle interface lisible. Correction : crop authentique `assets\captures-rust\demo-interface.jpg` (1400×800) extrait de `pasted-image-8.jpg` sans ajout graphique; la capture occupe la première ligne pleine largeur et les vues interactives jeu/triches passent en dessous, en grille simple sur desktop et une colonne sur mobile. Les étapes, événements et Rejouer restent branchés.
- Les pages d’aide, `site_pklab\css\site.css`, `PRODUCT.md` et `experience-30.html` n’ont pas été modifiés. Pas de publication ni de déploiement.
- Style nuit bleu, nav compacte et téléchargement persistant, capture large, rail de 11 onglets avec aperçu réel, démonstration existante, jeux par console, second rail éditorial, étapes/aide, FAQ et téléchargement final. Flèches des rails gérées par script inline; défilement natif au toucher/clavier.
- Vérification statique finale indépendante : trois HTML, IDs uniques, images avec alt, 11 onglets, 9 FAQ, 11 captures par carrousel, dimensions exactes, chemins locaux et ancres résolus; fins de ligne CRLF conservées. Suite PKLab au début de cette étape : 813 tests, 0 échec, 1 ignoré; seule la présentation HTML a changé ensuite.
- Demande VirusTotal/démo : `node --check site_pklab\js\site.js` passe; contrôles Python confirment les CTA dans `.actions`, 8 étapes/9 événements préservés, capture Rust présente, tous les chemins locaux résolus, IDs uniques et CRLF. Suite PKLab au début de cette demande : 813 tests, 0 échec, 1 ignoré.
- Correction d’affichage : mêmes contrôles statiques, image dérivée validée à 1400×800 (180890 octets); suite complète relancée : 813 tests, 0 échec, 1 ignoré. Pas d’aperçu navigateur.
- Impeccable lancé une fois : alertes initiales d’interlignage et de marge corrigées ensuite; pas de second passage. Contrastes ont été calculés statiquement par l’agent (minimum annoncé 4,8:1), pas mesurés sur rendu.
- Aucun aperçu navigateur/serveur lancé. Aspect, responsive, cadrage, comportement visuel des rails et interactions navigateur : NON vérifiés.
- Limitation visuelle connue des captures existantes : étagère DS montre 8 vignettes pour 9 titres (la dernière montre « Resume » à la place de Platine); 3DS montre 7 vignettes pour 8 titres. Les listes textuelles restent complètes et factuelles.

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
- Rendu visuel, responsive et interactions navigateur NON vérifiés (pas d’aperçu autorisé). Le panneau principal montre une capture réelle de Pokémon Black 2; les images de l’histoire interactive Pokémon Sapphire restent les captures antérieures, faute d’états Rust correspondants fournis.
- Les captures du save editor et des amis contiennent respectivement un chemin Windows avec le nom de profil et un nom/identifiant de compte; elles sont utilisées telles quelles à la demande de l’utilisateur. À considérer avant publication.
- Le détecteur Impeccable n’a pas été relancé après ses corrections.
- Revoir les vignettes de l’étagère DS/3DS uniquement si de meilleures captures réelles existent; ne pas fabriquer de jaquettes.

## Prochaine étape
- Attendre le retour de l’utilisateur; si aperçu local autorisé, contrôler le rendu large/étroit de la démo avant publication.
