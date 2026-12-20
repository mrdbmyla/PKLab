# PKLab — État du projet (20/12/2026)
Règles : `AGENTS.md`. Source : `C:\pkmn` ; historique Git : `C:\pkmn\github`. Commits locaux uniquement.

## Dernière étape
- Reprise après quota sur l’état disque réel : 69 tests au départ, 1 RED (`test_embed_overlap_polling`), 68 OK.
- `0073dbd` : dans `pklab.html`, polling de secours du recouvrement 150 → 1000 ms ; MutationObserver et événements click/keyup/transitionend/animationend conservés. Test structurel limité au script concerné, import inutilisé retiré.
- Vérification finale : `Ran 69 tests in 2.960s — OK`, pyflakes du test et du banc OK, `git diff --check` OK.
- Étapes précédentes retrouvées dans Git (ancien relais obsolète) : récupération updater au démarrage `d5e773b`, reprise échanges partiels `c96deed`, quotas/purge coop `ecda068`, signalements après retrait d’ami `3714d72`, cache transport `3d96729`, tests états/permissions `a1bd7f2`, pont mGBA atomique `62041ff`, cadence Lua par frames `be936be`, sorties randomiseur préservées `22f320a`, preuve durabilité `c4b596e`, limite scans RAM 4G `6bd2cc1`, verrou redétection `4991ba9`, caches saison/multi-exp `1a2718a`, nettoyage test `09f7ebf`.

## Testé / NON testé
- Chromium headless 161.0.8219.4 sur fixture isolant le vrai dernier script de `pklab.html`, serveur local 8732 : ouverture/fermeture par mutation DOM, chacun des quatre événements et polling de secours OK ; aucune erreur JavaScript.
- Banc local reproductible : `_3dstest/exe2m/embed_overlap_check.py` (non versionné). PC inactif 250 s avant lancement ; navigateur et serveur arrêtés à la fin.
- NON testé en jeu, dans un exe ni dans la page complète avec émulateur intégré. Audit WCAG complet et gain CPU NON vérifiés ; seule la fréquence de secours passe de ~6,7 à 1 contrôle/s.
- Aucun build, push, release ni déploiement. Copie source et copie Git du HTML et du test identiques avant commit.

## Tranche en cours
Aucune ; aucun test RED restant.

## Travail à préserver
- Correctif natif melonDS NON validé : `app/app.py`, `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py`, `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.
- Diff `app/app.py` vérifié à cette reprise : +13/−1 (import/install melonDS et gestion d’échec), inchangé par cette étape.
- Ne pas copier ces fichiers entiers dans Git. Pour les corriger : même modification dans les deux copies puis commit ciblé, selon `AGENTS.md`.

## Commits non poussés / exes
- 35 commits locaux au-dessus de `origin/main` après le commit de ce relais ; dernier code `0073dbd`. Aucun push.
- Aucun exe construit ici. Repères du relais précédent, NON revérifiés : expérimental `work/native-melonds-guard/pklab-dist/PKLab.exe` sha256 `da8f5be58a36…` ; 1.0.5 préparée dans `FINAL/release-1.0.5/`, `PKLab.exe` `85f7cef1f86c…`, AppImage `ae86e3c16f03…`, tag prévu `5b83b0d`. Ces binaires ne contiennent pas les nouveaux correctifs.

## Problèmes ouverts
- Restent à revalider depuis la revue : `app/paths.py:16`, cache de cartes non atomique, numpy absent de la CI ; B12 clé AES hôte-invité connue des sièges 2-3 (aucune intervention ici).
- Déploiement relais IONOS NON effectué dans cette reprise. Ancien état : serveur sans `4f88559`/`f99d3e3` ; empreinte actuelle NON vérifiée. Toute publication/déploiement exige autorisation et comparaison des modules relais à jour.
- Livraison 1.0.5 et correctif natif melonDS restent à décider/valider ; ne pas construire ni publier sans demande.

## Prochaine étape précise
Examiner le constat restant `app/paths.py:16`, le reproduire sur copie isolée et écrire un test RED avant tout correctif ; ne pas présumer que l’ancien constat est toujours valable. Relire ce relais, Git et lancer les tests avant reprise.
