(() => {
    const asked = new URLSearchParams(location.search).get("lang");
    const pageLang = ["fr", "en", "es"].includes(asked) ? asked : "en";
    const store = sessionStorage;
    Object.defineProperty(window, "localStorage", { value: store, configurable: true });
    if (store.getItem("demo.page") !== pageLang) {
        store.clear();
        store.setItem("demo.page", pageLang);
        store.setItem("pklab.lang", pageLang);
        store.setItem("pklab.langChosen", "1");
        store.setItem("pklab.welcomed", "1");
        store.setItem("pklab.seenVersion", "1.1.0");
        store.setItem("pklab.inGame", "1");
    }
    const lang = store.getItem("pklab.lang");
    const ONLY_APP = {
        fr: "Disponible dans l'application PKLab, pas dans cette démo.",
        en: "Available in the PKLab app, not in this demo.",
        es: "Disponible en la aplicación PKLab, no en esta demo.",
    }[lang];

    const ART = "../assets/demo/";
    const ROM = "C:/Jeux/Pokemon Sapphire.gba";
    const GAME = "SAPPHIRE";
    const HOLD = 600;
    const treecko = {
        label: "1", key: "arcko", id: 252, name: "Arcko", type1: "Plante", type2: null, level: 5, hpCur: 19, hpMax: 19, pid: 252, shiny: false, status: null,
        weak4: [], weak2: ["Feu", "Glace", "Poison", "Vol", "Insecte"], resist: ["Eau", "Electrik", "Plante", "Sol"], immune: [],
    };
    const wurmple = {
        label: "Sauvage", key: "chenipotte", id: 265, name: "Chenipotte", type1: "Insecte", type2: null, level: 2, hpCur: 14, hpMax: 14, pid: 265, shiny: false, status: null,
        ability: "Écran Poudre", nature: "Pudique", ivs: { hp: 20, atk: 25, def: 27, spa: 10, spd: 5, spe: 29 },
        weak4: [], weak2: ["Vol", "Roche", "Feu"], resist: ["Combat", "Sol", "Plante"], immune: [], threat2: ["Arcko (Insecte)"],
    };
    const zigzagoon = {
        label: "Sauvage", id: 263, name: "Zigzaton", type1: "Normal", type2: null, level: 2, hpCur: 14, hpMax: 14, pid: 263, shiny: false, status: null,
        ability: "Ramassage", nature: "Sérieux", ivs: { hp: 30, atk: 20, def: 3, spa: 29, spd: 21, spe: 5 },
        weak4: [], weak2: ["Combat"], resist: [], immune: ["Spectre"],
    };
    const row = (species, name, rate) => ({ species, name, rate, minLevel: 2, maxLevel: 3 });
    const MAP = {
        name: "Route101", displayName: "Route 101", image: "../assets/demo/route101.png", width: 20, height: 20, playerX: 5, playerY: 14,
        encounters: { land: [row(265, "Chenipotte", 45), row(263, "Zigzaton", 45), row(261, "Medhyèna", 10)] }, ownedTotal: 3,
    };
    const CHEATS = [["master_ball", "Master Ball"], ["rare_candy", "Super Bonbon"], ["money", "Argent"], ["heal", "Soigner l'équipe"], ["repel", "Repousse"], ["exp_share", "Multi Exp"]];

    let game, tick = 0, timers = [], ending = null, picture = null;
    const meet = foe => { game.foe = { ...foe }; };
    const toRoute = () => {
        if (game.team.length === 1) game.team.push({ ...wurmple, label: "2", threat2: undefined });
        game.foe = null;
        show("f_ow.png");
    };
    const STEPS = [
        { film: "intro.webp", length: 4987, still: "f_menu1.png", at: 3524, then: () => meet(wurmple) },
        { cheat: "master_ball", ready: () => game.balls > 0 },
        { film: "mb.webp", length: 5416, still: "f_caught.png", at: 4540, then: () => { game.balls -= 1; } },
        { cheat: "exp_share", ready: () => game.share, before: toRoute },
        { film: "walk.webp", length: 5037, still: "f_menu2.png", at: 3524, before: toRoute, then: () => meet(zigzagoon) },
        { film: "a1.webp", length: 3348, still: "f_menu3.png", at: 1270, then: () => { game.foe.hpCur = 9; } },
        { film: "a2.webp", length: 3572, still: "f_menu4.png", at: 3016, then: () => { game.foe.hpCur = 4; lead().hpCur = 11; } },
        { film: "a3.webp", length: 10258, still: "f_fin.png", at: 10258, then: () => { game.foe = null; } },
    ];
    const lead = () => game.team.find(mon => mon.id === 252);
    const fresh = () => ({ running: true, step: 0, busy: false, balls: 0, share: false, still: "f_route.png", team: [{ ...treecko }], foe: null });
    const tell = message => parent.postMessage({ pklab: true, ...message }, "*");

    const films = new Map();
    const opened = location.protocol === "file:";
    const film = name => {
        if (opened) return Promise.resolve(null);
        if (!films.has(name)) films.set(name, realFetch(ART + name).then(reply => reply.ok ? reply.blob() : null).catch(() => null));
        return films.get(name);
    };
    let filmUrl = null;
    function show(name) {
        game.still = name;
        if (picture) picture.src = ART + name;
    }
    async function roll(name) {
        const blob = await film(name);
        if (!picture) return;
        if (filmUrl) URL.revokeObjectURL(filmUrl);
        filmUrl = blob && URL.createObjectURL(blob);
        picture.src = filmUrl || `${ART}${name}?${Date.now()}`;
        await picture.decode().catch(() => {});
    }
    function report() {
        const step = STEPS[game.step];
        const wanted = game.running && !game.busy && step?.cheat && !step.ready() ? step.cheat : "";
        if (document.body) document.body.dataset.demoCible = wanted;
        tell({ step: game.step, busy: game.busy, running: game.running });
    }
    function advance() {
        game.step += 1;
        game.busy = false;
        ending = null;
        while (STEPS[game.step]?.cheat && STEPS[game.step].ready()) {
            STEPS[game.step].before?.();
            game.step += 1;
        }
        report();
        if (STEPS[game.step]?.film) film(STEPS[game.step].film);
    }
    async function play(step) {
        const mine = game;
        let told = false;
        const tellStory = () => { if (!told) { told = true; step.then(); } };
        game.busy = true;
        step.before?.();
        ending = () => {
            timers.forEach(clearTimeout);
            timers = [];
            tellStory();
            show(step.still);
            advance();
        };
        const finish = ending;
        report();
        await roll(step.film);
        if (game !== mine || ending !== finish) return;
        timers = [setTimeout(tellStory, step.at), setTimeout(finish, step.length)];
    }
    function reset(running) {
        timers.forEach(clearTimeout);
        timers = [];
        ending = null;
        game = { ...fresh(), running };
        show(game.still);
        if (picture) picture.hidden = !running;
        report();
    }
    function pressCheat(key) {
        const button = document.querySelector(`[data-cheat="${key}"]`);
        if (!button) return;
        if (sidebarIsClosed()) document.getElementById("sidebarToggle").click();
        document.getElementById("cheatPanel").classList.remove("collapsed");
        button.scrollIntoView({ block: "nearest" });
        button.classList.add("demo-appui");
        setTimeout(() => document.querySelector(`[data-cheat="${key}"]`)?.click(), HOLD);
    }
    const sidebarIsClosed = () => document.getElementById("columns").classList.contains("collapsed");
    function next() {
        if (!game.running) {
            reset(true);
            window.hideLibraryScreen();
            return;
        }
        if (ending) return ending();
        const step = STEPS[game.step];
        if (!step) return reset(true);
        if (step.cheat) {
            step.before?.();
            return pressCheat(step.cheat);
        }
        play(step);
    }

    const battleData = () => {
        if (!game.running) return { game: null, tick: 0, battleType: null, mons: [], playerMons: [] };
        const foe = game.foe && {
            ...game.foe, active: true,
            catch: game.balls > 0 ? { gen: 3, status: null, balls: [{ item: 1, pct: 100, qty: game.balls }] } : undefined,
        };
        return {
            game: GAME, romFiche: null, updated: Date.now() / 1000, tick: ++tick, gameRatio: 1.5, battleType: foe ? "wild" : null,
            mons: foe ? [foe] : [], foeBench: [], foeUnseen: 0, playerMons: game.team.map(mon => ({ ...mon, active: !!foe && mon.id === 252 })),
        };
    };
    const cheats = () => CHEATS.map(([key, label]) => ({
        key, label, ...(key === "exp_share" ? { on: game.share } : {}), ...(key === "heal" && game.foe ? { off: true } : {}),
    }));
    function give({ cheat }) {
        if (cheat === "repel") return refuse();
        if (cheat === "master_ball") game.balls = 99;
        if (cheat === "exp_share") game.share = !game.share;
        if (cheat === "heal") game.team.forEach(mon => { mon.hpCur = mon.hpMax; });
        const step = STEPS[game.step];
        if (step?.cheat === cheat && step.ready() && !game.busy) {
            step.before?.();
            advance();
        }
        return { ok: true };
    }
    function refuse() {
        tell({ onlyApp: true });
        return { ok: false, error: ONLY_APP };
    }
    function reorder({ wanted }) {
        game.team = wanted.map(key => game.team.find(mon => mon.key === key)).filter(Boolean);
        return { ok: true };
    }
    const found = { path: ROM, engine: "mgba", game: GAME, modified: false };
    const listed = { path: ROM, game: GAME, name: "Pokemon Sapphire.gba", engine: "mgba" };
    const READ = {
        "/api/crash-setting": () => ({ ok: true, enabled: false }),
        "/api/emulators": () => ({ embed: true, engines: [
            { key: "melonds", label: "melonDS", romExt: ".nds", romExts: [".nds"] },
            { key: "mgba", label: "mGBA", romExt: ".gba", romExts: [".gba", ".gbc", ".gb"] },
            { key: "azahar", label: "Azahar", romExt: ".3ds", romExts: [".3ds", ".cci", ".cxi"] },
        ] }),
        "/api/roms": query => query.get("engine") === "mgba" ? { roms: [ROM], found: [found], scanning: false } : { roms: [], found: [], scanning: false },
        "/api/created-roms": () => ({ roms: [] }),
        "/api/rando-roms": () => ({ roms: [listed] }),
        "/api/shiny-roms": () => ({ roms: [{ ...listed, odds: "1 / 8192" }] }),
        "/api/saves": () => ({ saves: [] }),
        "/api/shiny4-status": () => ({ active: false, found: null, loading: false, kept: null, slots: [], timing: { last: 0, max: 0, n: 0 }, speed: 1, online: false, quickState: false, available: false }),
        "/api/embedded-menu": () => ({ menu: [] }),
        "/api/volume": () => ({ available: false, volume: null, muted: null }),
        "/api/fast-forward": () => ({ available: false, speed: 1, speeds: [1, 2, 5, 10, 20, 100], fps: null, autoReset: false }),
        "/api/battles": query => query.has("count") ? { n: 0 } : { battles: [], live: true },
        "/api/check-update": () => ({ ok: true, version: "1.1.0", latest: "1.1.0", newer: false, configured: true }),
        "/api/update-progress": () => ({ done: 0, total: 0 }),
        "/api/journal": query => ({ journal: { rom: query.get("rom"), play: 0, encounters: 0, trainers: 0, captures: 0, shiny: 0, kos: 0, events: [], areas: [], nuzlocke: false, routes: {}, updated: 0, nBattles: 0, live: false } }),
        "/api/state1": () => ({ exists: false }),
        "/api/azahar-install": () => ({ state: "idle", done: 0, total: 69427557, error: null, installed: false }),
        "/api/detect-status": () => ({ detected: game.running, game: game.running ? GAME : null }),
        "/api/cheats": () => ({ cheats: game.running ? cheats() : [] }),
        "/api/minimap": () => game.running ? { ...MAP, owned: game.team.length > 1 ? [265] : [] } : {},
        "/api/rom-fiche": () => ({ ok: false }),
    };
    const done = () => ({ ok: true });
    const WRITE = {
        "/api/crash": done, "/api/lang": ({ lang: wanted }) => ({ ok: true, lang: wanted }), "/api/attention": done, "/api/notify": () => ({ ok: false }),
        "/api/embed-visibility": done, "/api/update-ok": () => ({ ok: true, confirmed: false }), "/api/social-game-layout": done, "/api/redetect": done,
        "/api/sidebar": ({ band }) => {
            document.documentElement.style.setProperty("--demo-bande", `${band || 0}px`);
            return { ok: true };
        },
        "/api/state1-batch": () => ({ items: [] }),
        "/api/volume": () => ({ ok: false, available: false }),
        "/api/social": ({ action }) => action === "status" || action === "sync" ? { ok: true, ready: false } : refuse(),
        "/api/confirm-quit-to-library": () => ({ choice: "nosave" }),
        "/api/stop": () => { reset(false); return { ok: true }; },
        "/api/launch": ({ rom }) => {
            if (rom !== ROM) return refuse();
            reset(true);
            return { ok: true, rom, newGame: false };
        },
        "/api/give-cheat": give, "/api/party-order": reorder,
    };

    const realFetch = window.fetch.bind(window);
    const nearby = url => new Promise((resolve, reject) => {
        const name = url.pathname.split("/app/").pop();
        const script = Object.assign(document.createElement("script"), { src: `${name}.js` });
        script.onload = () => { script.remove(); resolve(new Response(JSON.stringify(window.demoFichiers[name]))); };
        script.onerror = () => { script.remove(); reject(new TypeError(name)); };
        document.head.append(script);
    });
    window.fetch = async (target, options = {}) => {
        const url = new URL(typeof target === "string" ? target : target.url || String(target), location.href);
        const path = opened ? url.pathname.replace(/^\/[A-Za-z]:(?=\/api\/)/, "") : url.pathname;
        const isBattle = path.endsWith("/pokemon_battle_data.json");
        if (!isBattle && !path.startsWith("/api/")) return opened && path.endsWith(".json") ? nearby(url) : realFetch(target, options);
        let answer;
        if (isBattle) answer = battleData();
        else if ((options.method || "GET").toUpperCase() === "POST") {
            const body = typeof options.body === "string" && options.body ? JSON.parse(options.body) : {};
            answer = (WRITE[path] || refuse)(body);
        } else answer = (READ[path] || (() => ({})))(url.searchParams);
        return new Response(JSON.stringify(answer), { headers: { "Content-Type": "application/json" } });
    };
    navigator.sendBeacon = () => true;
    window.open = () => null;

    let touched = false;
    for (const type of ["pointerdown", "keydown"]) addEventListener(type, () => { touched = true; }, { capture: true, once: true });
    const realFocus = HTMLElement.prototype.focus;
    HTMLElement.prototype.focus = function (options) {
        if (touched) realFocus.call(this, { ...options, preventScroll: true });
    };

    game = fresh();
    addEventListener("message", event => {
        if (event.source !== parent) return;
        if (event.data?.pklabDemo === "next") next();
        if (event.data?.pklabDemo === "hello") report();
    });
    addEventListener("DOMContentLoaded", () => {
        picture = Object.assign(new Image(), { id: "demoJeu", alt: { fr: "Pokémon Saphir", en: "Pokémon Sapphire", es: "Pokémon Zafiro" }[lang], draggable: false });
        document.getElementById("gameViewPlaceholder").prepend(picture);
        show(game.still);
        if (!document.getElementById("libraryScreen").hidden) reset(false);
        else report();
        film(STEPS[0].film);
    });
})();
