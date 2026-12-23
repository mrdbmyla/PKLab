# Registre des skills tiers installés (audit / retrait)
Dossiers : `C:\Users\xKiiN\.config\opencode\portable-skills\<nom>` + jonction `C:\Users\xKiiN\.claude\skills\<nom>`. Retrait : supprimer la jonction puis le dossier. Candidats examinés : `%TEMP%\opencode\skills_candidats\`.

## Installés (20/12/2026)
| Skill | Source | Commit | Verdict |
|---|---|---|---|
| webapp-testing | github.com/anthropics/skills, `skills/webapp-testing` | c82f95bc | OK : SKILL.md, 3 exemples et `with_server.py` lus en entier ; pas de réseau externe ; `shell=True` sur la commande donnée par l'appelant (usage normal). Nécessite Playwright (NON installé). |
| security-threat-model | github.com/openai/skills, `skills/.curated/security-threat-model` | 49f948fa | OK : SKILL.md + 2 références + openai.yaml lus en entier ; texte seul, aucun script. |

| pklab-relais | écrit pour ce projet (20/12) | — | Fin d'étape : tests, `relais_commit.py`, `PROGRESSION.md`. Idée du « /close » cité sur r/ClaudeCode. Aucun script, texte seul. |

## Rejetés
- obra/superpowers (le pack le plus cité sur Reddit) : doublon d'agent-skills déjà installé ; deux frameworks de méthode dans le même contexte se concurrencent ; conflits signalés sous OpenCode ; environ deux fois plus de tokens selon les retours (skillcritic, mcp.directory, 12/2026). get-shit-done, BMAD, Everything Claude Code : même raison. Caveman : économie de tokens réfutée par la communauté.
- anthropics/skills : discernment-nudge (ajoute des questions parasites, hors besoin), academy-guide, algorithmic-art, brand-guidelines, canvas-design, claude-api, doc-coauthoring, docx/pdf/pptx/xlsx (doublons de skills installés), frontend-design, internal-comms, mcp-builder, slack-gif-creator, theme-factory, web-artifacts-builder, skill-creator (doublon) : hors besoin ou déjà couverts.
- openai/skills : security-best-practices (frameworks Flask/Django/React absents, doublon de security-and-hardening, ~400 Ko de références non relues), playwright / playwright-interactive / screenshot (téléchargements npx ou capture d'écran entière : contraire à AGENTS.md), figma*, notion*, linear, sentry, deploy*, cloudflare/netlify/vercel/render, aspnet-core, winui-app, jupyter, transcribe, hatch-pet, yeet : hors projet ; openai-docs, pdf, speech, imagegen, skill-* : déjà installés.
- Revue du 20/12 (Claude Opus) : aucun manque démontré. Tests, sécurité, débogage, revue, CI, modèle de menace et docs sont couverts. Aucun skill officiel pour pymem, Lua mGBA ou PyInstaller ; les skills communautaires non officiels ne sont pas installés (risque d'injection pour un gain nul). Playwright installé avec l'accord de l'utilisateur (20/12) : `pip install --user playwright` (PyPI) + `python -m playwright install chromium` dans `%LOCALAPPDATA%\ms-playwright`. Vérifié : Chromium headless ouvre et lit une page. Retrait : `python -m playwright uninstall --all` puis `pip uninstall playwright`.
- Déjà installés (non dupliqués) : addyosmani agent-skills (tests, sécurité, débogage, revue, CI…), ponytail, remotion, graphify, etc.

- 20/12/2026 : Graphify existant, index local code-only du dépôt C:\pkmn\github (aucun coût API), dossier ~/.config/opencode/project-graphs/pklab. Plugin LSP OpenCode V2 commit e055c985c4aeef9a557093832bf2c36fbe99a549 (https://github.com/christensenjairus/opencode-v2-lsp-support), serveurs Pyright 1.1.414, TypeScript Language Server 6.1.0, TypeScript 5.9.3 installés localement. Retrait : retirer l'entrée lsp-support-e055c985 et les clés lsp de opencode.jsonc, redémarrer ; le graphe peut être ignoré ou archivé. Apprentissage Auto dans quota-router 0.2.0 local, module learning.ts et commande routing-learning ; rollback par sauvegarde index.ts.backup-learning et opencode.jsonc.backup-learning. Aucun changement de code PKLab.

- 20/12/2026 : suite de tests LSP Windows corrigée, 33/33 PASS (jonctions NTFS, URI et chemins). Apprentissage Auto renforcé avec rapprochement différé des quotas et vérifications indépendantes, testé dans un projet isolé. Aucun fichier de code PKLab modifié.

- 21/12/2026 : lua5.4 (5.4.6, paquet officiel Ubuntu 24.04 via apt) installé dans WSL Ubuntu-24.04 pour vérifier la syntaxe des scripts mGBA : `_3dstest/verif_20dec/lua_check.sh` (`luac5.4 -p`). Retrait : `apt-get remove lua5.4` dans WSL.

- 22/12/2026 : PyBoy (PyPI) dans `_3dstest/hardcore/venv` et unicorn (PyPI) dans `_3dstest/levelcap_ctr/venv`, bancs d'essai sans affichage du mode Hardcore et du niveau maximum. Données : sets de combats aléatoires Pokémon Showdown (data.pkmn.cc, licence MIT), compilés dans `data/strat_sets.json` par `app/build_strat_sets.py`. Retrait : supprimer ces dossiers venv.

- 22/12/2026 : `_3dstest/levelcap_gb` : pyboy 2.9.1, capstone, unicorn, lupa, pillow (PyPI) et `mgba_libretro.dll` (buildbot officiel libretro), essais sans affichage du niveau maximum GB/GBA. Retrait : supprimer le dossier.

- 23/12/2026 : skill impeccable 4.13.20 (github.com/pbakaus/impeccable, commit e5dff61e, Apache 2.0), design d'interface et détecteur de « look IA » sans modèle. Lus : SKILL.md, lanceur Windows, références craft-floor/operate/hooks, télémétrie ; le reste des références et du moteur Rust NON relu en entier. Moteur 0.1.55 téléchargé des releases GitHub dans ~/.impeccable/bin, sha256 bc89110b conforme, signature valide. Télémétrie : rien n'est envoyé sans accord explicite ; coupée pour PKLab par C:\pkmn\.impeccable\config.json. Hook automatique et compte NON activés. Écartés : taste-skill (plutôt sites vitrines), hallmark, frontend-design (pas de contrôle du résultat) ; un seul skill de goût à la fois, leurs règles se contredisent. Retrait : jonction ~/.claude/skills/impeccable, puis ~/.config/opencode/portable-skills/impeccable, ~/.impeccable/bin et C:\pkmn\.impeccable.
