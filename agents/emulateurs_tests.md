# Tests en émulateur et en interface (lire avant d'en lancer un)

## Avant tout lancement
- Vérifier que l'utilisateur n'utilise pas le PC : `python C:\pkmn\_3dstest\shiny4\idle.py` (ou `user_idle_seconds()` de `_3dstest\banc\banc.py`), au moins 60 s, et qu'il ne joue pas (League of Legends). Sinon arrêter.
- Travailler sur des copies dans `C:\pkmn\_3dstest\exe2m\` uniquement.
- Couper le son de chaque instance : mGBA `mute=1` dans le `config.ini` portable (avec `portable.ini` à côté), melonDS `Volume = 0` dans `[Instance0.Audio]` du `melonDS.toml` de la copie, Azahar volume 0 dans sa config de test. Ne jamais toucher au volume système ni aux émulateurs de l'utilisateur.

## Bureau caché
- Lancer l'émulateur dans un bureau Windows caché : `win32service.CreateDesktop` + `STARTUPINFO.lpDesktop` ; les fenêtres de test sont créées dans un thread après `SetThreadDesktop`.
- Image du jeu : `emu:screenshot` depuis un script Lua (PrintWindow donne du blanc avec OpenGL).
- Touches/clics seulement si la fenêtre « PKLab test 8732 » est au premier plan. Captures : seulement cette fenêtre (`_3dstest\shiny4\capt.py`), jamais l'écran entier. Une capture avant chaque choix en combat.

## Serveur de test et banc
- Serveur : depuis `C:\pkmn\_3dstest\shiny4`, `python -u ../scripts/serve8732.py --fenetre` (port 8732, JAMAIS 8731). Arrêt : `powershell -File C:\pkmn\_3dstest\shiny4\restart.ps1`, puis `Get-NetTCPConnection -LocalPort 8732` (un python peut rester).
- L'exe ne s'ouvre qu'une fois : pas de test d'exe pendant que le PKLab de l'utilisateur est ouvert (`PKLAB_PORT=8732` pour un exe de test).
- Banc : `python C:\pkmn\_3dstest\banc\banc.py [morceau de nom]` (10 jeux, attend que le PC soit libre).
- Interface `pklab.html` avec Playwright (skill webapp-testing) : Chromium headless uniquement, contre le serveur 8732 uniquement.

## Pièges connus
- mGBA Lua sur Cristal (GBC) : sprites possibles en VRAM banque 1 (attribut OAM 0x08) ; `emu.memory.vram` ne lit que la banque courante → basculer VBK (0xFF4F) le temps de la lecture puis remettre. `emu:setKeys(k)` reste appuyé jusqu'à `setKeys(0)`.
- API Lua mGBA 0.11 : `canvas:newLayer(w,h)` (clés : setPosition, update, image, x, y ; cacher = position hors écran). Lire `layer.image` une seule fois et garder la référence (la relire à chaque image fait planter mGBA). `image.load` exige un chemin `C:/...`.
- Coop DS (`app/coop_ds_walk.py`) : la position tuile de `read_location` change au DÉBUT du pas ; caméra fluide = position fine ((tuile*16+8)*4096 en x, z à +8) retardée de 40 ms. Projection en perspective (`VIEW` par génération : X0, Y0, pas x, pas y, profondeur, décalage sprite) : ne pas revenir à un pas linéaire. Banc : `_3dstest/exe2m/ds_walk/` (flèches postées avec drapeau étendu + scan code dans lParam).
