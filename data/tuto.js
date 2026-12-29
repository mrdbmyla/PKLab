(() => {
    const T = {
        fr: {
            name: "Tuto", start: "Voir le tuto (2 min)", pass: "Passer le tuto", skip: "Passer", prev: "Précédent", next: "Suivant", end: "Commencer à jouer", todo: "À toi", step: "Étape",
            foe: "Rival", weak: "Faiblesses", team: "Ton équipe", got: "déjà capturé", zone: "Dans cette zone", you: "Toi", lv: "Nv.",
            resume: "Reprendre", normal: "Partie normale", save: "Créer un état rapide", load: "Charger l'état rapide", attack: "Attaquer", shift: "Maj + F1",
            hunt: "Chasse", closed: "Fermée", accept: "Accepter", refuse: "Refuser", invite: "Léa t'invite à jouer", coop: "Coop", joined: "Tu joues avec Léa",
            together: ["Marcher à deux", "Échanger", "Regarder un combat", "Soul Link"],
            tools: { rando: "Randomizer & Hardcore", shiny: "Chance de shiny", edit: "Éditeur de sauvegarde", fix: "Réparateur de sauvegarde" },
            steps: [
                { nav: "Jouer", title: "Reprends ta partie", text: "Tes ROM sont dans Téléchargements ou sur le Bureau ? PKLab les trouve tout seul.", todo: "Relance Platine.",
                  fb: { autre: "Presque ! Cette jaquette lancerait un autre jeu. Clique sur Platine.", choix: "Tu as un état rapide : reprends pile où tu étais, ou lance le jeu normalement.", ok: "C'est reparti, exactement où tu t'étais arrêté." } },
                { nav: "Combat", title: "Ton rival sort Gobou", text: "Poussifeu est mal en point. Pendant un combat, PKLab affiche les faiblesses de l'adversaire.", todo: "Qui envoies-tu ?",
                  fb: { zi: "Zigzaton n'a pas d'avantage. Regarde les faiblesses de Gobou.", ch: "Chenipotte n'a pas d'avantage. Regarde les faiblesses de Gobou.", ok: "Bien vu : Plante fait ×2 sur Eau. Le bouton « Fiche » donne encore plus de détails." } },
                { nav: "Carte", title: "Il te manque qui, ici ?", text: "La carte te suit et liste les Pokémon de la zone. Ceux que tu as déjà sont grisés.", todo: "Clique sur celui qu'il te manque.",
                  fb: { deja: "Celui-là est grisé : tu l'as déjà. Cherche l'image bien visible.", ok: "Tarsal ! Rare, mais tu sais qu'il est là. Clique sur la carte en jeu pour la voir en grand." } },
                { nav: "État rapide", title: "Rayquaza est devant toi", text: "Une seule chance ? Pas avec un état rapide : il enregistre l'instant présent.", todo: "Crée un état avant d'attaquer.",
                  fb: { cree: "C'est enregistré. Maintenant, attaque sans stress.", ko: "Aïe, coup critique : Rayquaza est K.O. ! Charge ton état.", ok: "Comme si de rien n'était. Pense quand même à sauvegarder aussi dans le jeu." } },
                { nav: "Shiny", title: "Tu veux un Arcko shiny", text: "La Chasse ×4 ouvre ta partie dans 4 fenêtres. Tu joues les 4 en même temps.", todo: "Pas de shiny ? Appuie sur Reset ×4.",
                  fb: { un: "Toujours rien. Un reset, c'est 4 nouvelles chances : recommence.", ok: "Shiny ! PKLab garde cette fenêtre et ferme les 3 autres." } },
                { nav: "Outils", title: "Tu connais Émeraude par cœur", text: "Les outils sont à gauche de la bibliothèque. Ta ROM d'origine n'est jamais modifiée.", todo: "Lequel rend le jeu surprenant ?",
                  fb: { shiny: "Lui, c'est pour croiser plus de shiny, jusqu'à 100 %. Essaie un autre outil.", edit: "Lui change ton argent, ton sac ou tes Pokémon. Essaie un autre outil.", fix: "Lui, c'est quand une sauvegarde ne marche plus. Essaie un autre outil.", ok: "Voilà tes nouveaux starters ! Le mode Hardcore, lui, rend les dresseurs plus forts." } },
                { nav: "Amis", title: "Léa t'envoie une invitation", text: "Crée ton profil dans « Amis », puis ajoute tes amis avec leur code.", todo: "Rejoins sa partie.",
                  fb: { non: "Pas de souci, tu peux refuser. Ici, accepte pour voir la suite.", ok: "Chacun joue avec sa ROM et garde sa sauvegarde. Les activités dépendent du jeu." } },
                { nav: "Fin", title: "À toi de jouer !", text: "Tu connais l'essentiel. Pour revoir ce tuto : bouton « ? » en haut de la bibliothèque.",
                  more: [["speed", "Vitesse", "Accélère les passages lents, de x1 à Max."], ["rare_candy", "Triches", "Super Bonbon, Master Ball, soin en un clic."], ["pad", "Touches et écrans", "Règle ton clavier, ta manette et l'affichage."], ["x_attack", "Historique", "Relis tes combats, tour par tour."]] }]
        },
        en: {
            name: "Tutorial", start: "Take the tour (2 min)", pass: "Skip the tour", skip: "Skip", prev: "Back", next: "Next", end: "Start playing", todo: "Your turn", step: "Step",
            foe: "Rival", weak: "Weaknesses", team: "Your team", got: "already caught", zone: "In this area", you: "You", lv: "Lv.",
            resume: "Resume", normal: "Normal start", save: "Create a quick save state", load: "Load the quick save state", attack: "Attack", shift: "Shift + F1",
            hunt: "Hunt", closed: "Closed", accept: "Accept", refuse: "Decline", invite: "Léa invites you to play", coop: "Co-op", joined: "You are playing with Léa",
            together: ["Walk together", "Trade", "Watch a battle", "Soul Link"],
            tools: { rando: "Randomizer & Hardcore", shiny: "Shiny odds", edit: "Save editor", fix: "Save repairer" },
            steps: [
                { nav: "Play", title: "Pick up your game", text: "Are your ROMs in Downloads or on the Desktop? PKLab finds them on its own.", todo: "Start Platinum again.",
                  fb: { autre: "Almost! That cover would start another game. Click Platinum.", choix: "You have a quick save state: resume right where you were, or start the game normally.", ok: "And you're back, exactly where you stopped." } },
                { nav: "Battle", title: "Your rival sends out Mudkip", text: "Torchic is in trouble. During a battle, PKLab shows the opponent's weaknesses.", todo: "Who do you send out?",
                  fb: { zi: "Zigzagoon has no advantage. Look at Mudkip's weaknesses.", ch: "Wurmple has no advantage. Look at Mudkip's weaknesses.", ok: "Well spotted: Grass deals ×2 to Water. The “Info sheet” button gives even more details." } },
                { nav: "Map", title: "Who are you missing here?", text: "The map follows you and lists the Pokémon of the area. The ones you own are greyed out.", todo: "Click the one you're missing.",
                  fb: { deja: "That one is greyed out: you already have it. Look for the bright picture.", ok: "Ralts! Rare, but you know it's here. In game, click the map to enlarge it." } },
                { nav: "Quick save", title: "Rayquaza is right in front of you", text: "Only one chance? Not with a quick save state: it records this very moment.", todo: "Create a state before you attack.",
                  fb: { cree: "Saved. Now attack without stress.", ko: "Ouch, a critical hit: Rayquaza fainted! Load your state.", ok: "As if nothing happened. Remember to save inside the game too." } },
                { nav: "Shiny", title: "You want a shiny Treecko", text: "The ×4 hunt opens your game in 4 windows. You play all 4 at the same time.", todo: "No shiny? Press Reset ×4.",
                  fb: { un: "Still nothing. One reset is 4 new chances: go again.", ok: "Shiny! PKLab keeps this window and closes the other 3." } },
                { nav: "Tools", title: "You know Emerald by heart", text: "The tools are on the left of the library. Your original ROM is never modified.", todo: "Which one makes the game surprising?",
                  fb: { shiny: "That one makes shinies more common, up to 100%. Try another tool.", edit: "That one changes your money, bag or Pokémon. Try another tool.", fix: "That one is for a save that no longer works. Try another tool.", ok: "Meet your new starters! Hardcore mode makes trainers stronger instead." } },
                { nav: "Friends", title: "Léa sends you an invitation", text: "Create your profile in “Friends”, then add your friends with their code.", todo: "Join her game.",
                  fb: { non: "No problem, you can decline. Here, accept to see what comes next.", ok: "Everyone plays with their own ROM and keeps their own save. Activities depend on the game." } },
                { nav: "End", title: "Your turn to play!", text: "You know the essentials. To see this tour again: the “?” button at the top of the library.",
                  more: [["speed", "Speed", "Speed up the slow parts, from x1 to Max."], ["rare_candy", "Cheats", "Rare Candy, Master Ball or healing in one click."], ["pad", "Controls and screens", "Set up your keyboard, gamepad and display."], ["x_attack", "History", "Read your battles again, turn by turn."]] }]
        },
        es: {
            name: "Tutorial", start: "Ver el tutorial (2 min)", pass: "Saltar el tutorial", skip: "Saltar", prev: "Anterior", next: "Siguiente", end: "Empezar a jugar", todo: "Te toca", step: "Paso",
            foe: "Rival", weak: "Debilidades", team: "Tu equipo", got: "ya capturado", zone: "En esta zona", you: "Tú", lv: "Nv.",
            resume: "Continuar", normal: "Partida normal", save: "Crear un estado rápido", load: "Cargar el estado rápido", attack: "Atacar", shift: "Mayús + F1",
            hunt: "Caza", closed: "Cerrada", accept: "Aceptar", refuse: "Rechazar", invite: "Léa te invita a jugar", coop: "Coop", joined: "Juegas con Léa",
            together: ["Caminar juntos", "Intercambiar", "Ver un combate", "Soul Link"],
            tools: { rando: "Randomizer & Hardcore", shiny: "Probabilidad de shiny", edit: "Editor de partidas", fix: "Reparador de partidas" },
            steps: [
                { nav: "Jugar", title: "Retoma tu partida", text: "¿Tus ROM están en Descargas o en el Escritorio? PKLab las encuentra solo.", todo: "Vuelve a abrir Platino.",
                  fb: { autre: "¡Casi! Esa carátula abriría otro juego. Haz clic en Platino.", choix: "Tienes un estado rápido: continúa donde estabas o inicia el juego normalmente.", ok: "Ya estás de vuelta, justo donde lo dejaste." } },
                { nav: "Combate", title: "Tu rival saca a Mudkip", text: "Torchic está en apuros. Durante un combate, PKLab muestra las debilidades del rival.", todo: "¿A quién envías?",
                  fb: { zi: "Zigzagoon no tiene ventaja. Mira las debilidades de Mudkip.", ch: "Wurmple no tiene ventaja. Mira las debilidades de Mudkip.", ok: "Bien visto: Planta hace ×2 a Agua. El botón «Ficha técnica» da aún más detalles." } },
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
                { nav: "Fin", title: "¡Te toca jugar!", text: "Ya sabes lo esencial. Para repetir el tutorial: botón «?» arriba en la biblioteca.",
                  more: [["speed", "Velocidad", "Acelera las partes lentas, de x1 a Max."], ["rare_candy", "Trucos", "Caramelo Raro, Master Ball o curación en un clic."], ["pad", "Controles y pantallas", "Ajusta tu teclado, tu mando y la imagen."], ["x_attack", "Historial", "Repasa tus combates, turno a turno."]] }]
        }
    };
    const L = T[PKLAB_LANG] || T.en;
    const label = game => escapeAttr(gameLabel(game.replace("_", " ")));
    const nb = text => (text || "").replace(/« /g, "«\u00a0").replace(/ ([»?!:;%])/g, "\u00a0$1");
    const mon = (id, shiny) => `<img src="/data/hd/${shiny ? "shiny/" : ""}${id}.png" alt="" draggable="false">`;
    const snap = game => `<img class="tu-snap" src="/data/snaps/${game}.png" alt="" draggable="false">`;
    const item = name => `<img src="/data/ui/items/${name}.png" alt="" draggable="false">`;
    const act = (to, html, cls = "", attrs = "") => `<button type="button" class="${cls}" data-do="${to}" ${attrs}>${html}</button>`;
    const life = (pct, low) => `<span class="tu-hp"><i class="${low ? "low" : ""}" style="width:${pct}%"></i></span>`;
    const ICONS = {
        speed: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" aria-hidden="true"><path d="M3 5l8 7-8 7zM13 5l8 7-8 7z"/></svg>',
        pad: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><rect x="2" y="6" width="20" height="12" rx="4"/><path d="M6 12h4M8 10v4M15 11h.01M18 13h.01"/></svg>'
    };
    const SCENES = [
        s => {
            if (s === "ok") return snap("POKEMON_PL");
            const box = (game, to) => act(to, `<span class="tu-box"><img src="/boxart/${game}.png" alt="" draggable="false" onerror="this.remove()"></span><b>${label(game)}</b>`, "tu-game");
            const choice = `<div class="tu-choice">${snap("POKEMON_PL")}${act("ok", "⟲ " + L.resume, "tu-main")}${act("ok", "▶ " + L.normal, "tu-btn")}</div>`;
            return `<div class="tu-shelf">${box("EMERALD", "autre")}${s === "choix" ? choice : box("POKEMON_PL", "choix")}${box("POKEMON_SS", "autre")}</div>`;
        },
        s => {
            const pick = (id, name, type, to) => act(to, `${mon(id)}<span><b>${escapeAttr(tr(name))}</b>${typeBadge(type)}</span>`, "tu-mon" + (s === to ? " on" : ""), s === "ok" ? "disabled" : "");
            return `<div class="tu-fight">${snap("RUBY")}
                <div class="tu-foe"><small>${L.foe}</small><div class="tu-who">${mon(258)}<span><b>${escapeAttr(tr("Gobou"))}</b>${typeBadge("Eau")}</span></div>${life(s === "ok" ? 22 : 100, s === "ok")}
                <div class="tu-weak"><small>${L.weak} ×2</small>${typeBadge("Plante")}${typeBadge("Electrik")}</div></div></div>
                <div class="tu-team" role="group" aria-label="${L.team}">${pick(263, "Zigzaton", "Normal", "zi")}${pick(273, "Grainipiot", "Plante", "ok")}${pick(265, "Chenipotte", "Insecte", "ch")}</div>`;
        },
        s => {
            const grass = [[18, 14], [34, 14], [50, 14], [18, 30], [34, 30], [206, 84], [222, 84], [238, 84], [206, 100], [222, 100], [238, 100], [110, 14], [126, 14], [142, 14]];
            const cell = (id, name, own) => act(own ? "deja" : "ok", mon(id), own ? "got" : s === "ok" ? "on" : "", `aria-label="${escapeAttr(tr(name) + (own ? ", " + L.got : ""))}" title="${escapeAttr(tr(name))}"`);
            return `<div class="tu-map"><svg viewBox="0 0 288 128" preserveAspectRatio="xMidYMid slice" aria-hidden="true"><rect width="288" height="128" fill="#7cc66a"/><path d="M0 56h96v24h72V48h120v24h-96v32H72V80H0z" fill="#e6d3a0"/><path d="M176 4h92v34h-92z" fill="#5aa7e0"/>${grass.map(([x, y]) => `<path d="M${x} ${y}h14v14h-14z" fill="#3f9a4b"/><path d="M${x + 3} ${y + 9}l3-6 2 6 3-6" stroke="#a3e08d" stroke-width="1.5" fill="none"/>`).join("")}</svg>
                <i class="tu-dot" title="${L.you}"></i><b class="tu-place">Route 102</b></div>
                <div class="tu-zone" role="group" aria-label="${L.zone}">${cell(280, "Tarsal", false)}${cell(261, "Medhyèna", true)}${cell(265, "Chenipotte", true)}${cell(270, "Nénupiot", true)}${cell(263, "Zigzaton", true)}</div>`;
        },
        s => {
            const has = s !== "", ko = s === "ko";
            return `<div class="tu-sky${ko ? " ko" : ""}${s === "ok" ? " back" : ""}"><div class="tu-label"><b>Rayquaza</b><small>${ko ? "K.O." : L.lv + " 70"}</small>${life(ko ? 0 : 100)}</div>${mon(384)}</div>
                <div class="tu-bar">${act("cree", `${L.save}<kbd>${L.shift}</kbd>`, s === "" ? "tu-main" : "tu-btn", s === "" ? "" : "disabled")}
                ${act("ko", L.attack, s === "cree" ? "tu-main" : "tu-btn", s === "cree" ? "" : "disabled")}
                ${act("ok", `${L.load}<kbd>F1</kbd>`, ko ? "tu-main" : "tu-btn", has && ko ? "" : "disabled")}</div>`;
        },
        s => {
            const end = s === "ok";
            return `<div class="tu-four">${[1, 2, 3, 4].map(n => `<div class="${end ? n === 3 ? "win" : "off" : ""}"><small>${n}</small>${mon(252, end && n === 3)}${end ? `<b>${n === 3 ? "✦ Shiny" : L.closed}</b>` : ""}</div>`).join("")}</div>
                <div class="tu-bar"><span class="tu-tag">${item("shiny_charm")}${L.hunt} ×4</span>${act(s === "" ? "un" : "ok", "Reset ×4<kbd>F1</kbd>", end ? "tu-btn" : "tu-main", end ? "disabled" : "")}</div>`;
        },
        s => {
            const tool = (to, key, img) => act(to, `<img src="/data/ui/${img}.png" alt="" draggable="false"><b>${escapeAttr(L.tools[key])}</b>`, "tu-tool" + (s === to ? " on" : ""));
            return `<div class="tu-starters">${(s === "ok" ? [374, 147, 246] : [252, 255, 258]).map(id => `<span>${mon(id)}</span>`).join("")}</div>
                <div class="tu-tools">${tool("ok", "rando", "rando")}${tool("shiny", "shiny", "shiny")}${tool("edit", "edit", "save")}${tool("fix", "fix", "repair")}</div>`;
        },
        s => s === "ok"
            ? `<div class="tu-party">${snap("POKEMON_PL")}<b class="tu-place"><i></i>${L.joined}</b></div><ul class="tu-acts">${L.together.map(x => `<li>${escapeAttr(x)}</li>`).join("")}</ul>`
            : `<div class="tu-chat"><div class="tu-invite">${mon(133)}<span><b>${L.invite}</b><small>${L.coop} · ${label("POKEMON_PL")}</small></span>
                <div>${act("ok", L.accept, "tu-main")}${act("non", L.refuse, "tu-btn")}</div></div></div>`,
        () => `<ul class="tu-more">${L.steps[7].more.map(([icon, name, text]) => `<li><span>${ICONS[icon] || item(icon)}</span><div><b>${escapeAttr(name)}</b><p>${escapeAttr(text)}</p></div></li>`).join("")}</ul>`
    ];
    const LAST = SCENES.length - 1;

    const box = document.createElement("dialog");
    box.id = "tuto";
    box.setAttribute("translate", "no");
    box.setAttribute("aria-label", L.name);
    box.innerHTML = `<div class="tu-head"><ol>${L.steps.map((x, i) => `<li><button type="button" data-step="${i}"><i></i><span>${escapeAttr(x.nav)}</span></button></li>`).join("")}</ol><button type="button" class="tu-btn" id="tutoSkip">${L.skip}</button></div>
        <div class="tu-body"><div class="tu-scene"></div><div class="tu-text"><small></small><h2></h2><p class="tu-p"></p><p class="tu-todo"><b>${L.todo}</b><span></span></p><p class="tu-say" role="status"></p></div></div>
        <div class="tu-foot"><button type="button" class="tu-btn" id="tutoPrev">${L.prev}</button><button type="button" id="tutoNext"></button></div>`;
    document.body.appendChild(box);
    const $ = q => box.querySelector(q);
    const scene = $(".tu-scene"), say = $(".tu-say"), todo = $(".tu-todo"), next = $("#tutoNext"), prev = $("#tutoPrev");
    let at = 0, state = "";

    function draw() {
        const step = L.steps[at], done = state === "ok" || at === LAST;
        scene.className = "tu-scene s" + at;
        scene.innerHTML = SCENES[at](state);
        say.textContent = nb(step.fb && step.fb[state]);
        say.classList.toggle("ok", done);
        todo.hidden = done || state !== "";
        next.textContent = at === LAST ? L.end : L.next;
        next.className = done ? "tu-main" : "tu-btn";
    }
    function go(i) {
        at = Math.min(LAST, Math.max(0, i));
        state = "";
        const step = L.steps[at];
        $(".tu-text small").textContent = `${L.step} ${at + 1} / ${LAST + 1}`;
        $("h2").textContent = nb(step.title);
        $(".tu-p").textContent = nb(step.text);
        todo.querySelector("span").textContent = nb(step.todo);
        prev.disabled = at === 0;
        box.querySelectorAll("[data-step]").forEach((b, n) => {
            b.parentNode.className = n < at ? "past" : n === at ? "now" : "";
            if (n === at) b.setAttribute("aria-current", "step"); else b.removeAttribute("aria-current");
        });
        draw();
    }
    function open() {
        hideWelcome();
        box.style.setProperty("--tz", Math.min(pklabBaseZoom(), innerHeight / 620).toFixed(3));
        go(0);
        if (!box.open) box.showModal();
        next.focus();
    }
    scene.addEventListener("click", e => {
        const b = e.target.closest("[data-do]");
        if (!b || b.disabled) return;
        const from = [...scene.querySelectorAll("[data-do]")].indexOf(b);
        state = b.dataset.do;
        draw();
        const all = [...scene.querySelectorAll("[data-do]")];
        const to = state === "ok" ? next : scene.querySelector(".tu-main:not(:disabled)") || all[from];
        (to || next).focus();
    });
    $(".tu-head ol").addEventListener("click", e => {
        const b = e.target.closest("[data-step]");
        if (b) go(Number(b.dataset.step));
    });
    next.addEventListener("click", () => at === LAST ? box.close() : go(at + 1));
    prev.addEventListener("click", () => { go(at - 1); if (prev.disabled) next.focus(); });
    $("#tutoSkip").addEventListener("click", () => box.close());
    box.addEventListener("keydown", e => {
        if (e.key === "Escape") { e.preventDefault(); box.close(); }
        if (e.key === "ArrowRight" && at < LAST) go(at + 1);
        if (e.key === "ArrowLeft" && at > 0) go(at - 1);
        if (e.key.startsWith("Arrow") && !box.contains(document.activeElement)) next.focus();
        e.stopPropagation();
    });
    box.addEventListener("close", () => { scene.replaceChildren(); document.getElementById("helpBtn").focus(); });

    const start = document.getElementById("welcomeTutoBtn"), pass = document.getElementById("welcomeOkBtn");
    start.textContent = L.start;
    pass.textContent = L.pass;
    start.addEventListener("click", open);
})();
