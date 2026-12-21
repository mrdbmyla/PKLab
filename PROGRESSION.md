# PKLab — 21/12/2026
Source : `C:\pkmn` ; dépôt `C:\pkmn\github`. Lire `AGENTS.md`.

## Dernière étape
`c400232` : rapports Python et JS facultatifs, désactivés par défaut. Réglage atomique `crash-setting.json`, interface FR/EN/ES, profil enregistré requis. Nettoyage avant envoi ; 10 signatures/session, intervalle 10 s. Relais authentifié : 20 rapports/profil/24 h, 5 000 signatures, expiration après 30 jours sans occurrence. Lien par joueur pendant 30 jours après son dernier signalement, suppression en cascade. Commande développeur `crashes` en lecture seule.

## Testé / NON testé
263 tests OK dans la source (17.492 s) et le dépôt (15.949 s), dont 15 nouveaux. Pyflakes sans sortie ; 7 scripts inline validés avec Node, consentement et événements simulés hors réseau. Syntaxe Bash locale et distante et Python embarqué OK.
NON testé en jeu, dans la vraie fenêtre, sur le relais distant ou en conditions de déploiement. Ni `deploy` ni `crashes` exécutés. Un arrêt immédiat peut interrompre l’envoi en arrière-plan.

## Tranche en cours
Aucune, aucun test RED. Ne pas intervenir sur le test WSL en arrière-plan, `/tmp/pk_guard` ou le port 8732.

## Travail à préserver
Correctif natif melonDS NON validé : `app/app.py` (écart 1/13), `app/shiny4.py`, `app/PKLab.spec` diffèrent du dépôt ; `app/melonds_runtime.py` (corrigé le 20/12 : TOML du runtime courant, anciens `pklab-*` nettoyés ; test hors dépôt `_3dstest/melonds_runtime_test/`), `app/melonDS-1.1-state-rom.patch`, `app/melonds_bundle/melonds_guard.zip` hors dépôt.
Écart vérifié dépôt → source pour `app/app.py` : 13 ajouts, 1 suppression. Ne pas recopier le fichier entier.

## Commits et exécutables
Locaux depuis `origin/main` : `c9d4608`, `196578d`, `53a478e`, `d9144ea`, `de2bdb1`, `b021e2a` (retour arrière de mise à jour et progression), `c400232` et ce relais documentaire. Aucun push, build, déploiement ou publication à cette étape.
Derniers livrables consignés, NON revérifiés : `_3dstest/exe_107d/PKLab.exe` `a0aaa6d8131b…`, `PKLab-x86_64.AppImage` `14ec0bbd0ed3…` (`d9144ea`, sans les rapports). Version publiée précédemment : 1.0.6.

## Problèmes ouverts et prochaine étape
Sur autorisation distincte, vérifier sur une copie isolée la migration 9 → 10 modules et la restauration des journaux v1/v2, puis le parcours de consentement en fenêtre réelle. Le relais doit intégrer `social_crash.py` avant diffusion des clients. Ne pas publier sans accord.
Restent à valider sur copies : JIT BW2, Soul Link ×4, reprise d’état Blanche et carte 5G, échanges directs et coop B12, mise à jour réelle et correctif melonDS.
Relais de confiance (peut dériver les clés coop) ; rejeu possible après reconnexion (< 60 ms) ; adresse UDP non vérifiée ; faux positif d'échange par coïncidence de crédit ; combattant au chat entièrement filtré garde l'ancien affichage jusqu'au message suivant ; `block_version` global ; après un retour arrière du relais, liens coop en double pour les duos ouverts (non vérifié sur 1.0.4).
