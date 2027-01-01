(() => {
    const T = {
        fr: {
            name: "Tuto", start: "Voir le tuto (2 min)", pass: "Passer le tuto", skip: "Passer", prev: "Précédent", next: "Suivant", end: "Commencer à jouer", todo: "À toi", step: "Étape",
            controlsUnavailable: "Lance un jeu depuis la bibliothèque, puis ouvre « Touches et écrans » dans la barre du jeu.",
            foe: "Rival", weak: "Faiblesses", team: "Ton équipe", got: "déjà capturé", zone: "Dans cette zone", you: "Toi", lv: "Nv.",
            resume: "Reprendre", normal: "Partie normale", save: "Créer un état rapide", load: "Charger l'état rapide", attack: "Attaquer", shift: "Maj + F1",
            hunt: "Chasse", closed: "Fermée", accept: "Accepter", refuse: "Refuser", invite: "Léa t'invite à jouer", coop: "Coop", joined: "Tu joues avec Léa",
            together: ["Marcher à deux", "Échanger", "Regarder un combat", "Soul Link"],
            tools: { rando: "Randomizer & Hardcore", shiny: "Chance de shiny", edit: "Éditeur de sauvegarde", fix: "Réparateur de sauvegarde" },
            steps: [
                { nav: "Jouer", title: "Reprends ta partie", text: "Tes ROM sont dans Téléchargements ou sur le Bureau ? PKLab les trouve tout seul.", todo: "Clique sur Pokémon Rubis.",
                  fb: { autre: "Presque ! Cette jaquette lancerait un autre jeu. Clique sur Platine.", choix: "Tu as un état rapide : reprends pile où tu étais, ou lance le jeu normalement.", ok: "C'est reparti, exactement où tu t'étais arrêté." } },
                { nav: "Combat", title: "Ton rival sort Gobou", text: "Pendant un combat, PKLab affiche les faiblesses de l'adversaire.", todo: "Repère les faiblesses de Gobou.",
                  fb: { ok: "Bien vu : Plante fait ×2 sur Eau. Le bouton « Fiche » donne encore plus de détails." } },
                { nav: "Équipe", title: "Qui envoies-tu ?", text: "Poussifeu est mal en point. Ton équipe reste visible à gauche pendant le combat.", todo: "Choisis Grainipiot.",
                  fb: { zi: "Zigzaton n'a pas d'avantage. Essaie Grainipiot.", ch: "Chenipotte n'a pas d'avantage. Essaie Grainipiot.", ok: "Bien choisi : Plante est efficace contre Eau." } },
                { nav: "Carte", title: "Il te manque qui, ici ?", text: "La carte te suit et liste les Pokémon de la zone. Ceux que tu as déjà sont grisés.", todo: "Clique sur celui qu'il te manque.",
                  fb: { deja: "Celui-là est grisé : tu l'as déjà. Cherche l'image bien visible.", ok: "Tarsal ! Rare, mais tu sais qu'il est là. Clique sur la carte en jeu pour la voir en grand." } },
                { nav: "État", title: "Rayquaza est devant toi", text: "Une seule chance ? Pas avec un état rapide : il enregistre l'instant présent.", todo: "Crée un état avant d'attaquer.",
                  fb: { cree: "C'est enregistré. Maintenant, attaque sans stress.", ko: "Aïe, coup critique : Rayquaza est K.O. ! Charge ton état.", ok: "Comme si de rien n'était. Pense quand même à sauvegarder aussi dans le jeu." } },
                { nav: "Shiny", title: "Tu veux un Arcko shiny", text: "La Chasse ×4 ouvre ta partie dans 4 fenêtres. Tu joues les 4 en même temps.", todo: "Pas de shiny ? Appuie sur Reset ×4.",
                  fb: { un: "Toujours rien. Un reset, c'est 4 nouvelles chances : recommence.", ok: "Shiny ! PKLab garde cette fenêtre et ferme les 3 autres." } },
                { nav: "Outils", title: "Tu connais Émeraude par cœur", text: "Les outils sont à gauche de la bibliothèque. Ta ROM d'origine n'est jamais modifiée.", todo: "Lequel rend le jeu surprenant ?",
                  fb: { shiny: "Lui, c'est pour croiser plus de shiny, jusqu'à 100 %. Essaie un autre outil.", edit: "Lui change ton argent, ton sac ou tes Pokémon. Essaie un autre outil.", fix: "Lui, c'est quand une sauvegarde ne marche plus. Essaie un autre outil.", ok: "Voilà tes nouveaux starters ! Le mode Hardcore, lui, rend les dresseurs plus forts." } },
                { nav: "Amis", title: "Léa t'envoie une invitation", text: "Crée ton profil dans « Amis », puis ajoute tes amis avec leur code.", todo: "Rejoins sa partie.",
                  fb: { non: "Pas de souci, tu peux refuser. Ici, accepte pour voir la suite.", ok: "Chacun joue avec sa ROM et garde sa sauvegarde. Les activités dépendent du jeu." } },
                { nav: "Équipe", title: "Réorganise ton équipe", text: "Fais glisser une bannière pour changer l'ordre. Tu peux aussi utiliser Alt + ↑ ou ↓.", todo: "Repère les bannières de ton équipe." },
                { nav: "Fiche", title: "Ouvre la fiche technique", text: "Le bouton « Fiche » sur une bannière affiche stats, talent, nature, objet tenu et types.", todo: "Repère le bouton « Fiche »." },
                { nav: "Triches", title: "Utilise une triche", text: "Dans PKLab, le panneau Triches propose des objets comme Super Bonbon. Cette visite montre où les trouver; elle n'applique rien au jeu.", todo: "Repère le Super Bonbon." },
                { nav: "Vitesse", title: "Règle la vitesse", text: "Le curseur en haut accélère les passages lents. Cette visite ne change pas la vitesse du jeu.", todo: "Repère le curseur et le retour à ×1." },
                { nav: "Touches", title: "Touches et manette", text: "Les raccourcis clavier sont près des boutons d'état rapide. Le bouton « ? » permet de revoir cette aide.", todo: "Repère les touches près de « Créer un état rapide »." },
                { nav: "Fin", title: "À toi de jouer !", text: "Tu connais l'essentiel. Pour revoir ce tuto : bouton « ? » en haut de la bibliothèque.",
                  more: [["speed", "Vitesse", "Accélère les passages lents, de x1 à Max."], ["rare_candy", "Triches", "Super Bonbon, Master Ball, soin en un clic."], ["pad", "Touches et écrans", "Règle ton clavier, ta manette et l'affichage."], ["x_attack", "Historique", "Relis tes combats, tour par tour."]] }
            ]
        },
        en: {
            name: "Tutorial", start: "Take the tour (2 min)", pass: "Skip the tour", skip: "Skip", prev: "Back", next: "Next", end: "Start playing", todo: "Your turn", step: "Step",
            controlsUnavailable: "Start a game from the library, then open “Controls and screens” in the game toolbar.",
            foe: "Rival", weak: "Weaknesses", team: "Your team", got: "already caught", zone: "In this area", you: "You", lv: "Lv.",
            resume: "Resume", normal: "Normal start", save: "Create a quick save state", load: "Load the quick save state", attack: "Attack", shift: "Shift + F1",
            hunt: "Hunt", closed: "Closed", accept: "Accept", refuse: "Decline", invite: "Léa invites you to play", coop: "Co-op", joined: "You are playing with Léa",
            together: ["Walk together", "Trade", "Watch a battle", "Soul Link"],
            tools: { rando: "Randomizer & Hardcore", shiny: "Shiny odds", edit: "Save editor", fix: "Save repairer" },
            steps: [
                { nav: "Play", title: "Pick up your game", text: "Are your ROMs in Downloads or on the Desktop? PKLab finds them on its own.", todo: "Click Pokémon Ruby.",
                  fb: { autre: "Almost! That cover would start another game. Click Platinum.", choix: "You have a quick save state: resume right where you were, or start the game normally.", ok: "And you're back, exactly where you stopped." } },
                { nav: "Battle", title: "Your rival sends out Mudkip", text: "During a battle, PKLab shows the opponent's weaknesses.", todo: "Look at Mudkip's weaknesses.",
                  fb: { ok: "Well spotted: Grass deals ×2 to Water. The “Info sheet” button gives even more details." } },
                { nav: "Team", title: "Who do you send out?", text: "Torchic is in trouble. Your team stays visible on the left during battle.", todo: "Choose Seedot.",
                  fb: { zi: "Zigzagoon has no advantage. Try Seedot.", ch: "Wurmple has no advantage. Try Seedot.", ok: "Good choice: Grass is strong against Water." } },
                { nav: "Map", title: "Who are you missing here?", text: "The map follows you and lists the Pokémon of the area. The ones you own are greyed out.", todo: "Click the one you're missing.",
                  fb: { deja: "That one is greyed out: you already have it. Look for the bright picture.", ok: "Ralts! Rare, but you know it's here. In game, click the map to enlarge it." } },
                { nav: "Save", title: "Rayquaza is right in front of you", text: "Only one chance? Not with a quick save state: it records this very moment.", todo: "Create a state before you attack.",
                  fb: { cree: "Saved. Now attack without stress.", ko: "Ouch, a critical hit: Rayquaza fainted! Load your state.", ok: "As if nothing happened. Remember to save inside the game too." } },
                { nav: "Shiny", title: "You want a shiny Treecko", text: "The ×4 hunt opens your game in 4 windows. You play all 4 at the same time.", todo: "No shiny? Press Reset ×4.",
                  fb: { un: "Still nothing. One reset is 4 new chances: go again.", ok: "Shiny! PKLab keeps this window and closes the other 3." } },
                { nav: "Tools", title: "You know Emerald by heart", text: "The tools are on the left of the library. Your original ROM is never modified.", todo: "Which one makes the game surprising?",
                  fb: { shiny: "That one makes shinies more common, up to 100%. Try another tool.", edit: "That one changes your money, bag or Pokémon. Try another tool.", fix: "That one is for a save that no longer works. Try another tool.", ok: "Meet your new starters! Hardcore mode makes trainers stronger instead." } },
                { nav: "Friends", title: "Léa sends you an invitation", text: "Create your profile in “Friends”, then add your friends with their code.", todo: "Join her game.",
                  fb: { non: "No problem, you can decline. Here, accept to see what comes next.", ok: "Everyone plays with their own ROM and keeps their own save. Activities depend on the game." } },
                { nav: "Team", title: "Reorder your team", text: "Drag a banner to change the order. You can also use Alt + ↑ or ↓.", todo: "Find the team banners." },
                { nav: "Info", title: "Open the info sheet", text: "The “Info” button on a banner shows stats, ability, nature, held item and types.", todo: "Find the “Info” button." },
                { nav: "Cheats", title: "Use a cheat", text: "PKLab's Cheats panel offers items such as Rare Candy. This tour shows where they are; it does not apply anything to the game.", todo: "Find Rare Candy." },
                { nav: "Speed", title: "Set the speed", text: "The slider at the top speeds up slow parts. This tour does not change the game's speed.", todo: "Find the slider and the ×1 setting." },
                { nav: "Controls", title: "Keyboard and gamepad", text: "Keyboard shortcuts are beside the quick-save buttons. The “?” button brings this help back.", todo: "Find the keys beside “Create a quick save state.”" },
                { nav: "Done", title: "Your turn to play!", text: "You know the essentials. To see this tour again: the “?” button at the top of the library.",
                  more: [["speed", "Speed", "Speed up the slow parts, from x1 to Max."], ["rare_candy", "Cheats", "Rare Candy, Master Ball or healing in one click."], ["pad", "Controls and screens", "Set up your keyboard, gamepad and display."], ["x_attack", "History", "Read your battles again, turn by turn."]] }
            ]
        },
        es: {
            name: "Tutorial", start: "Ver el tutorial (2 min)", pass: "Saltar el tutorial", skip: "Saltar", prev: "Anterior", next: "Siguiente", end: "Empezar a jugar", todo: "Te toca", step: "Paso",
            controlsUnavailable: "Inicia un juego desde la biblioteca y abre «Controles y pantallas» en la barra del juego.",
            foe: "Rival", weak: "Debilidades", team: "Tu equipo", got: "ya capturado", zone: "En esta zona", you: "Tú", lv: "Nv.",
            resume: "Continuar", normal: "Partida normal", save: "Crear un estado rápido", load: "Cargar el estado rápido", attack: "Atacar", shift: "Mayús + F1",
            hunt: "Caza", closed: "Cerrada", accept: "Aceptar", refuse: "Rechazar", invite: "Léa te invita a jugar", coop: "Coop", joined: "Juegas con Léa",
            together: ["Caminar juntos", "Intercambiar", "Ver un combate", "Soul Link"],
            tools: { rando: "Randomizer & Hardcore", shiny: "Probabilidad de shiny", edit: "Editor de partidas", fix: "Reparador de partidas" },
            steps: [
                { nav: "Jugar", title: "Retoma tu partida", text: "¿Tus ROM están en Descargas o en el Escritorio? PKLab las encuentra solo.", todo: "Haz clic en Pokémon Rubí.",
                  fb: { autre: "¡Casi! Esa carátula abriría otro juego. Haz clic en Platino.", choix: "Tienes un estado rápido: continúa donde estabas o inicia el juego normalmente.", ok: "Ya estás de vuelta, justo donde lo dejaste." } },
                { nav: "Combate", title: "Tu rival saca a Mudkip", text: "Durante un combate, PKLab muestra las debilidades del rival.", todo: "Mira las debilidades de Mudkip.",
                  fb: { ok: "Bien visto: Planta hace ×2 a Agua. El botón «Ficha técnica» da aún más detalles." } },
                { nav: "Equipo", title: "¿A quién envías?", text: "Torchic está en apuros. Tu equipo sigue visible a la izquierda durante el combate.", todo: "Elige a Seedot.",
                  fb: { zi: "Zigzagoon no tiene ventaja. Prueba con Seedot.", ch: "Wurmple no tiene ventaja. Prueba con Seedot.", ok: "Buena elección: Planta es eficaz contra Agua." } },
                { nav: "Mapa", title: "¿Quién te falta aquí?", text: "El mapa te sigue y muestra los Pokémon de la zona. Los que ya tienes salen atenuados.", todo: "Haz clic en el que te falta.",
                  fb: { deja: "Ese está atenuado: ya lo tienes. Busca la imagen bien visible.", ok: "¡Ralts! Es raro, pero sabes que está aquí. En el juego, haz clic en el mapa para ampliarlo." } },
                { nav: "Estado", title: "Rayquaza está delante de ti", text: "¿Una sola oportunidad? No con un estado rápido: guarda este mismo instante.", todo: "Crea un estado antes de atacar.",
                  fb: { cree: "Guardado. Ahora ataca sin miedo.", ko: "¡Ay, golpe crítico: Rayquaza se ha debilitado! Carga tu estado.", ok: "Como si nada. Recuerda guardar también dentro del juego." } },
                { nav: "Shiny", title: "Quieres un Treecko shiny", text: "La caza ×4 abre tu partida en 4 ventanas. Juegas las 4 a la vez.", todo: "¿No hay shiny? Pulsa Reset ×4.",
                  fb: { un: "Nada todavía. Un reset son 4 nuevas oportunidades: repite.", ok: "¡Shiny! PKLab conserva esta ventana y cierra las otras 3." } },
                { nav: "Útiles", title: "Te sabes Esmeralda de memoria", text: "Las herramientas están a la izquierda de la biblioteca. Tu ROM original nunca se modifica.", todo: "¿Cuál vuelve el juego sorprendente?",
                  fb: { shiny: "Esa sirve para ver más shiny, hasta el 100 %. Prueba otra.", edit: "Esa cambia tu dinero, tu mochila o tus Pokémon. Prueba otra.", fix: "Esa es para una partida que ya no funciona. Prueba otra.", ok: "¡Tus nuevos iniciales! El modo Hardcore, en cambio, hace más fuertes a los entrenadores." } },
                { nav: "Amigos", title: "Léa te envía una invitación", text: "Crea tu perfil en «Amigos» y añade a tus amigos con su código.", todo: "Únete a su partida.",
                  fb: { non: "No pasa nada, puedes rechazar. Aquí, acepta para ver lo que sigue.", ok: "Cada uno juega con su ROM y conserva su partida. Las actividades dependen del juego." } },
                { nav: "Equipo", title: "Reordena tu equipo", text: "Arrastra una banda para cambiar el orden. También puedes usar Alt + ↑ o ↓.", todo: "Encuentra las bandas del equipo." },
                { nav: "Ficha", title: "Abre la ficha técnica", text: "El botón «Ficha» de una banda muestra estadísticas, habilidad, naturaleza, objeto equipado y tipos.", todo: "Encuentra el botón «Ficha»." },
                { nav: "Trucos", title: "Usa un truco", text: "El panel Trucos de PKLab ofrece objetos como Caramelo Raro. Este recorrido muestra dónde están; no aplica nada al juego.", todo: "Encuentra Caramelo Raro." },
                { nav: "Velocidad", title: "Ajusta la velocidad", text: "El control de arriba acelera las partes lentas. Este recorrido no cambia la velocidad del juego.", todo: "Encuentra el control y el ajuste ×1." },
                { nav: "Controles", title: "Teclado y mando", text: "Los atajos de teclado están junto a los botones de estado rápido. El botón «?» vuelve a mostrar esta ayuda.", todo: "Encuentra las teclas junto a «Crear un estado rápido»." },
                { nav: "Fin", title: "¡Te toca jugar!", text: "Ya sabes lo esencial. Para repetir el tutorial: botón «?» arriba en la biblioteca.",
                  more: [["speed", "Velocidad", "Acelera las partes lentas, de x1 a Max."], ["rare_candy", "Trucos", "Caramelo Raro, Master Ball o curación en un clic."], ["pad", "Controles y pantallas", "Ajusta tu teclado, tu mando y la imagen."], ["x_attack", "Historial", "Repasa tus combates, turno a turno."]] }
            ]
        }
    };
    const L = T[PKLAB_LANG] || T.en;
    const SPOTS = [
        ["biblio", 772, 280, 124, 186, 930, 290],
        ["jeu", 1390, 347, 190, 109, 920, 317],
        ["jeu", 330, 139, 210, 79, 570, 130],
        ["jeu", 14, 483, 290, 319, 336, 500],
        ["jeu", 379, 2, 240, 43, 630, 60],
        ["jeu", 1073, 3, 127, 42, 900, 76],
        ["biblio", 30, 188, 304, 494, 366, 230],
        ["biblio", 26, 76, 312, 96, 366, 200],
        ["jeu", 330, 60, 210, 319, 570, 210],
        ["jeu", 486, 109, 46, 22, 570, 80],
        ["jeu", 12, 103, 294, 311, 320, 300],
        ["jeu", 1237, 2, 360, 46, 900, 76],
        ["jeu", 375, 28, 245, 14, 900, 76],
        ["biblio", 1436, 16, 42, 42, 600, 300]
    ];
    const nb = text => (text || "").replace(/« /g, "«\u00a0").replace(/ ([»?!:;%])/g, "\u00a0$1");
    const box = document.createElement("dialog");
    box.id = "tuto";
    box.setAttribute("translate", "no");
    box.setAttribute("aria-label", L.name);
    box.innerHTML = `<main class="tu-stage"><img class="tu-screen" alt=""><button type="button" id="tutoSpot" aria-label="${escapeAttr(L.next)}"></button><section class="tu-tip" aria-labelledby="tuTitle"><small id="tuCount" role="status"></small><h2 id="tuTitle"></h2><p class="tu-p"></p><p class="tu-todo"><b>${L.todo}</b><span></span></p>
        <button type="button" class="tu-controls" aria-labelledby="tuControlsTitle" aria-describedby="tuControlsDesc" hidden><b id="tuControlsTitle"></b><span id="tuControlsDesc"></span></button><p class="tu-controls-status" role="status"></p>
        <footer><span class="tu-dots" aria-hidden="true"></span><button type="button" class="tu-btn" id="tutoPrev">${L.prev}</button><button type="button" class="tu-main" id="tutoNext">${L.next}</button></footer></section><button type="button" class="tu-btn" id="tutoSkip">${L.skip}</button></main>`;
    document.body.appendChild(box);
    const $ = q => box.querySelector(q);
    const screen = $(".tu-screen"), tip = $(".tu-tip");
    const spot = $("#tutoSpot"), next = $("#tutoNext"), prev = $("#tutoPrev");
    const controls = $(".tu-controls"), controlsStatus = $(".tu-controls-status");
    const help = document.getElementById("helpBtn");
    const LAST = L.steps.length - 1;
    let at = 0;

    function fit() {
        box.style.setProperty("--ts", Math.min(innerWidth / 1600, innerHeight / 900).toFixed(4));
    }
    function go(n) {
        at = Math.max(0, Math.min(LAST, n));
        const step = L.steps[at], [image, x, y, w, h, tx, ty] = SPOTS[at];
        screen.src = `/data/tuto/${image}.png`;
        spot.style.cssText = `left:${x}px;top:${y}px;width:${w}px;height:${h}px`;
        tip.style.left = `${tx}px`;
        tip.style.top = `${ty}px`;
        $("#tuCount").textContent = `${L.step} ${at + 1} / ${LAST + 1}`;
        $("#tuTitle").textContent = nb(step.title);
        $(".tu-p").textContent = nb(step.text);
        $(".tu-todo span").textContent = nb(step.todo || "");
        $(".tu-todo").hidden = !step.todo;
        const pad = step.more?.find(([key]) => key === "pad");
        controls.hidden = !pad;
        if (pad) {
            $("#tuControlsTitle").textContent = pad[1];
            $("#tuControlsDesc").textContent = pad[2];
        }
        controlsStatus.textContent = "";
        $(".tu-dots").textContent = `${at + 1} / ${LAST + 1}`;
        prev.disabled = at === 0;
        next.textContent = at === LAST ? L.end : L.next;
    }
    function advance() {
        if (at === LAST) box.close();
        else go(at + 1);
    }
    function open() {
        hideWelcome();
        fit();
        go(0);
        if (!box.open) box.showModal();
        next.focus();
    }

    spot.addEventListener("click", advance);
    next.addEventListener("click", advance);
    prev.addEventListener("click", () => go(at - 1));
    controls.addEventListener("click", async () => {
        const opened = await window.openPklabGamePanel?.(() => {
            if (!box.open || at !== LAST) return null;
            box.close();
            return document.querySelector("#embeddedMenuBar.shown .dsm-menu-label") || help;
        });
        if (!opened && box.open && at === LAST) controlsStatus.textContent = nb(L.controlsUnavailable);
    });
    $("#tutoSkip").addEventListener("click", () => box.close());
    box.addEventListener("keydown", e => {
        if (e.key === "Escape") { e.preventDefault(); box.close(); }
        if (e.key === "ArrowRight" && at < LAST) { e.preventDefault(); advance(); }
        if (e.key === "ArrowLeft" && at > 0) { e.preventDefault(); go(at - 1); }
        e.stopPropagation();
    });
    box.addEventListener("close", () => {
        screen.removeAttribute("src");
        if (!document.getElementById("gamePanel")) help.focus();
    });
    addEventListener("resize", fit);

    const start = document.getElementById("welcomeTutoBtn"), pass = document.getElementById("welcomeOkBtn");
    start.textContent = L.start;
    pass.textContent = L.pass;
    start.addEventListener("click", open);

})();
