# PKLab — état du projet (20/12/2026)
Règles et commandes : `AGENTS.md`. État courant uniquement ; anciens essais : `_archive/PROGRESSION_detail_2026-12-17.md`.

## Dernière étape : skills + règles d'agents (20/12, documentaire uniquement)
- Skills installés après revue complète : `webapp-testing` (anthropics/skills) et `security-threat-model` (openai/skills) ; le reste rejeté ou déjà présent. Détail, commits sources et retrait : `SKILLS_REGISTRE.md`. Playwright NON installé. `AGENTS.md` : sections « Méthode de travail » et « Contenus externes et skills » ajoutées. Aucun code, build ni test en jeu.
- NON FAIT : la tâche « corriger les 11 constats de l'audit » (sauvegarde atomique, échanges, RAM rollback, blocage coop, révocation de flux, requirements, updater transactionnel, progression whitelist, PKLab.spec, tests versionnés, README) n'a pas été menée à terme : Codex a atteint sa limite (reprise possible après 2026-12-20 02:25 UTC, ou par Claude). Les 4 premiers points ci-dessous sont commités ; restent : requirements (Pillow/Cryptography), updater transactionnel, progression limitée aux jeux canoniques, PKLab.spec, tests versionnés, README.
- Prochaine étape précise : progression whitelist (jeux canoniques) dans le code social/relais avec test RED/GREEN, puis requirements, updater, spec, README. Chantier melonDS non commité toujours à préserver (voir plus bas).

## Étape précédente : audit, correction en cours
- Autorisations sociales : `ede3c16`, blocage bidirectionnel des liens invités, auth/réauth/chat et fermeture des flux coop existants ; suppression identité ferme les deux côtés et nettoie demandes de visionnage. 2 tests SQLite isolés RED/GREEN, pyflakes OK. Vidéo : réauth existante toutes les 2 s, NON testée par réseau. Prochaine tranche : limiter progression aux jeux canoniques.
- Échanges génériques : `b4b0b16`, accusé `done` et suppression journal interdits tant que le fichier disque n'est pas strictement identique à l'état attendu et fsync réussi. Journaux anciens sans preuve conservés fail-closed. 2 tests GREEN dont reproduction RED de l'accusé prématuré, pyflakes OK. NON testé en jeu ; égalité stricte peut laisser l'échange en attente si le jeu fait évoluer d'autres octets. Prochaine tranche : autorisations sociales et révocation.
- Écritures RAM multi-zones : validation des plages/tailles/recouvrements, rollback y compris écriture partielle, erreur explicite si restauration impossible ; pont Python Lua réutilise le même chemin. `c286d24`, 3 tests RED/GREEN, pyflakes OK. NON testé en jeu. Prochaine tranche : attente de preuve disque des échanges génériques.
- Écriture et restauration atomiques des sauvegardes : `838bd75`, tests unittest RED puis GREEN (2), pyflakes OK. Aucun jeu/exe lancé. Suite sous `tests/`. Suite de l'audit 2–11 EN COURS, NON corrigée à ce stade.
- Délégation imbriquée indisponible (limite du harnais) : exécution directe par GPT-6.1 Sol, abonnement existant, raisonnement medium. Protection explicite de `app.py`, `PKLab.spec`, `shiny4.py` pendant sync ; seuls correctifs propres reportés au dépôt.
- Clarification de la règle durable : sélection automatique explicite de l'agent ET du meilleur modèle IA disponible/optimisé pour chaque tâche, skills pertinents, repli si indisponible, abonnements existants uniquement sans autre fournisseur ni coût API supplémentaire, raisonnement medium (`AGENTS.md`, commit local `2773403`). Aucun changement fonctionnel.
- Vérification documentaire uniquement : diff relu et `git diff --check` sans erreur. Aucun test en jeu ni build effectué pendant cette étape ; aucun push ni publication.
- La synchronisation générale recopie aussi du travail melonDS en cours : les versions préexistantes du dépôt de `app/PKLab.spec`, `app/app.py` et `app/shiny4.py` ont été préservées à l'identique après synchronisation, sans toucher aux sources de travail. Seuls les deux fichiers documentaires sont concernés par les commits de cette étape.

## État fonctionnel et livraison
- Version préparée : 1.0.4. Dernière préparation signalée : `C:/pkmn/FINAL/release-1.0.4-final` (19/12, code `7e2b495`). Publication actuelle et SHA-256 de ces binaires NON revérifiés pendant cette étape.
- Coop en ligne GB/GBA/DS ; 3DS désactivée (`COOP_PAUSED_GENS = 6, 7`), code conservé. Partage des victoires/histoire N2/B2 désactivé pour homogénéiser les jeux. Bandeau coop « encore en chantier », lien de signalement vers GitHub.
- IPv6 annulé : `fa63326` annule `a63cf7f`, code applicatif identique à `7e2b495`. Selon le relais précédent, IONOS remis à l'ancien `social_coop.py`, sain (69 profils, 33 sessions) ; NON revérifié aujourd'hui.
- Commits locaux non poussés selon la référence distante locale (sans fetch) : `a63cf7f`, `fa63326`, `6d8b97d`, `61f8ee1`, `2773403`, puis le commit documentaire qui enregistre cette page (HEAD à consulter dans git).

## Vérifications acquises et limites
- Relais antérieurs : lecture équipe/adversaire 2G–7G, banc 10 jeux, coop/Soul Link sur deux clients du même PC ; mouvements/collisions/dialogues vérifiés dans des émulateurs cachés et muets. Échanges en jeu vérifiés notamment sur Diamant, Noir, Vert Feuille, Or et X ; couverture incomplète sur les autres jeux.
- NON testé : coop entre deux vrais PC/réseaux, manette physique, couverture complète des échanges/combats par jeu. Les résultats historiques ne constituent pas une validation des binaires actuels.
- Revue du 20/12 sur `fa63326` : pyflakes et syntaxe Python/JS OK, reproductions isolées des risques ci-dessous ; aucun test réel supplémentaire. Rapport : `C:/Users/xKiiN/Documents/Codex/2026-12-13/c-pkmn/review-graph/PKLab-revue-2026-12-20.md`, graphe voisin `graphify-out/graph.html`.

## Problèmes ouverts et travail à préserver
- Priorité : `save_editor.write_save` peut tronquer la sauvegarde si l'écriture est interrompue ; `_coop_trade_resume_live` accuse réception/efface le journal avant sauvegarde ; écritures RAM partielles possibles dans `LiveSave.apply`.
- Blocage contournable entre deux invités d'une coop à trois (`social_coop._links`, `social_relay.battle_chat`) ; progression sans borne observée (120 jeux fictifs pour une identité). Dépendances Pillow/Cryptography manquantes dans `requirements.txt` selon la revue.
- Correctif natif melonDS NON validé : `app/melonDS-1.1-state-rom.patch`, `app/melonds_runtime.py`, `app/melonds_bundle/melonds_guard.zip` ; retouches `app.py`, `shiny4.py`, `PKLab.spec` non intégrées au dépôt. Ne pas les synchroniser avec HEAD avant validation de la compatibilité des states natifs.
- Exe expérimental existant : `work/native-melonds-guard/pklab-dist/PKLab.exe`, SHA-256 court `da8f5be58a36…` (relais précédent : démarré muet sur copie ; F1/menu avec ancien state compatible NON démontrés). Aucun nouvel exe construit ici.

## Prochaine étape précise
Corriger l'écriture atomique des sauvegardes avec tests de non-régression sur copies isolées, puis sécuriser la validation/sauvegarde des échanges. Préserver le travail melonDS en cours ; aucun push ni publication automatique.
