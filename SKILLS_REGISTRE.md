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
