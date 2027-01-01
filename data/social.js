(() => {
    const $ = id => document.getElementById(id);
    const dialog = $("socialDialog");
    const renderText = text => escapeAttr(tr(text));
    const safe = escapeAttr;
    let activeRoom = null;
    let activePeer = null;
    let conversationRevision = 0;
    let connected = false;
    let ready = false;
    let busy = false;
    let opener = null;
    let current = null;
    let coop = {sessions: []};
    let tradePanel = null;
    let spectating = null;
    let battleDirectory = {session: null, battles: [], players: []};
    let coopCard = {invite: ""};
    let battleDirectoryBusy = false;
    let soulLink = null;
    let soulPick = null;
    let soulPending = null;
    let watchOrder = 0;
    let talkBusy = false;
    const coopEngines = {2: "mgba", 3: "mgba", 4: "melonds", 5: "melonds", 6: "azahar", 7: "azahar"};
    const walkGames = new Set([
        "POKEMON OR", "POKEMON AS", "POKEMON Y", "POKEMON X",
        "POKEMON S", "POKEMON M", "POKEMON US", "POKEMON UM",
    ]);
    const apartGame = game => genOf(game) > 5;
    const soulOnly = game => apartGame(game) && !walkGames.has(game);
    const apartText = "Sur 3DS, seul le Soul Link est possible : chacun joue sa partie. Pas de marche à deux, d'échange ni de spectateur.";
    const walkText = "Sur 3DS, chacun joue sa partie et voit marcher ses amis dans la même zone. Pas d'échange ni de spectateur.";
    const apartNote = game => soulOnly(game) ? apartText : walkText;
    const coopGames = Object.fromEntries(GEN_ORDER.map(game => [game, {
        romKey: game === "POKEMON W2" ? "pklabWhite2CoopRom" : game === "POKEMON B2" ? "pklabBlack2CoopRom" : "pklabCoopRom:" + game,
        label: game === "POKEMON W2" ? "Coop Blanc 2" : game === "POKEMON B2" ? "Coop Noir 2" :
            soulOnly(game) ? gameLabel(game) : "Coop · " + gameLabel(game),
        engine: coopEngines[genOf(game)] || "melonds",
    }]));
    const coopGameKey = "pklabBW2CoopGame";
    const coopCapColors = ["transparent", "#f26266", "#69a9fc", "#43d2aa", "#f7b957", "#c492f7"];
    const preferredCoopGame = () => {
        const game = localStorage.getItem(coopGameKey);
        return Object.hasOwn(coopGames, game) ? game : "POKEMON W2";
    };
    let pollTimer = null;
    let embedUpdate = Promise.resolve();
    let lastGameLayout = null;
    const compactGameLayout = matchMedia("(max-width: 980px)");
    const pikachuEmoji = ":pikachu:";
    const pikachuImage = '<img class="social-pokemon-emoji" src="/data/hd/25.png" alt="Pikachu">';
    const messageHtml = body => String(body ?? "").split(pikachuEmoji).map(safe).join(pikachuImage);
    const coopInviteTag = "[PKLab coop] ";
    const soulTag = "[PKLab soul] ";
    const soulIntentKey = "pklabSoulSessions";
    const soulIntents = () => {
        try { return new Set(JSON.parse(localStorage.getItem(soulIntentKey) || "[]")); } catch (_) { return new Set(); }
    };
    const markSoul = id => {
        const intents = soulIntents();
        intents.add(id);
        localStorage.setItem(soulIntentKey, JSON.stringify([...intents].slice(-20)));
    };
    const autoSoul = new Set();
    const isSoul = session => !!session && (session.soulPlanned || soulIntents().has(session.id));
    const partyRomKey = "pklabPartyRoms";
    const partyRoms = () => {
        try { return JSON.parse(localStorage.getItem(partyRomKey) || "{}") || {}; } catch (_) { return {}; }
    };
    const rememberRom = (id, rom) => {
        const {[id]: _, ...roms} = partyRoms();
        localStorage.setItem(partyRomKey, JSON.stringify(Object.fromEntries([...Object.entries(roms), [id, rom]].slice(-100))));
    };
    const partyRom = session => partyRoms()[session.id] || localStorage.getItem(coopGames[session.game].romKey);
    const partyLabel = session => isSoul(session) ? "Soul Link · " + tr(gameLabel(session.game)) : tr(coopGames[session.game]?.label || "Coop");
    const launchLabel = session => coop.gameOpen && !isSoul(session) ? "Relancer en coop" : "Lancer la partie";
    const soulRuleKeys = ["legend", "types", "dupes"];
    const soulRuleLabels = {legend: "1 légendaire max par équipe", types: "Types principaux uniques", dupes: "Pas de doublon d’espèce"};
    const notified = {ready: false, unread: {}, incoming: new Set()};

    function soulCause(pair, nameOf) {
        return Object.entries(pair.players).filter(([, mon]) => mon.status === "dead" || mon.status === "miss").map(([id, mon]) =>
            safe(nameOf(id)) + " · " + (mon.status === "dead" ? safe(I18N?.names[mon.name] || tr(mon.name || "")) + " " + renderText("K.O.") :
                renderText("capture ratée"))).join(", ");
    }

    function soulReport(session) {
        const view = soulLink?.session === session.id ? soulLink.state : null;
        if (!view) return "";
        const me = current?.me;
        const nameOf = id => id === me ? current?.nickname || "" : session.members?.[id]?.nickname || "";
        const monName = mon => mon ? I18N?.names[mon.name] || tr(mon.name || "") : "?";
        const pairs = view.pairs || [];
        const count = state => pairs.filter(pair => pair.status === state).length;
        const label = pair => pair.area === "starter" ? tr("Starters") : tr(pair.label);
        const players = pair => (pair.roster || Object.keys(pair.players)).map(id => monName(pair.players[id])).join(" / ");
        const lines = ["Soul Link · " + tr(coopGames[session.game]?.label || "Coop") + " · " + Object.keys(session.members || {}).map(nameOf).join(", "),
            tr("Liés") + " " + count("linked") + " · " + tr("En attente") + " " + count("waiting") + " · " + tr("Perdus") + " " + count("lost")];
        const alive = pairs.filter(pair => pair.status === "linked");
        if (alive.length) lines.push(tr("En vie") + " : " + alive.map(pair => label(pair) + " (" + players(pair) + ")").join(", "));
        const lost = pairs.filter(pair => pair.status === "lost");
        if (lost.length) lines.push(tr("Cimetière") + " : " + lost.map(pair => label(pair) + " (" + players(pair) + ")").join(", "));
        const text = lines.join("\n");
        return text.length > 500 ? text.slice(0, 497) + "…" : text;
    }

    const inviteSeen = {ready: false, fetched: 0, ids: new Set()};
    let inviteAudio = null;

    function playInviteSound() {
        try {
            if (!inviteAudio) inviteAudio = new (window.AudioContext || window.webkitAudioContext)();
            const ctx = inviteAudio;
            if (ctx.state === "suspended") ctx.resume().catch(() => {});
            const now = ctx.currentTime + 0.02;
            [[659.25, 0], [880, 0.13], [1174.66, 0.26]].forEach(([freq, delay]) => {
                const osc = ctx.createOscillator();
                const gain = ctx.createGain();
                osc.type = "sine";
                osc.frequency.value = freq;
                osc.connect(gain);
                gain.connect(ctx.destination);
                const t = now + delay;
                gain.gain.setValueAtTime(0.0001, t);
                gain.gain.exponentialRampToValueAtTime(0.25, t + 0.02);
                gain.gain.exponentialRampToValueAtTime(0.0001, t + 0.5);
                osc.start(t);
                osc.stop(t + 0.55);
            });
        } catch (_) {}
    }

    function notifyInvites(data) {
        const ids = new Set();
        for (const friend of data.friends) {
            if (friend.state === "friend") for (const invitation of coopInvitations(friend, data)) ids.add(invitation.id);
        }
        const fresh = inviteSeen.ready && [...ids].some(id => !inviteSeen.ids.has(id));
        inviteSeen.ready = true;
        inviteSeen.ids = ids;
        if (fresh) playInviteSound();
    }

    function notifyNews(data) {
        const incoming = new Set(data.friends.filter(friend => friend.state === "incoming").map(friend => friend.id));
        const unread = Object.fromEntries(data.friends.map(friend => [friend.id, Number(friend.unread) || 0]));
        const news = [];
        if (notified.ready) {
            for (const friend of data.friends) {
                if (incoming.has(friend.id) && !notified.incoming.has(friend.id)) news.push([tr("Demande d’ami"), friend.nickname]);
                else if (unread[friend.id] > (notified.unread[friend.id] || 0)) news.push([tr("Nouveau message"), friend.nickname]);
            }
        }
        notified.ready = true;
        notified.incoming = incoming;
        notified.unread = unread;
        if (!news.length || (document.hasFocus() && !document.hidden)) return;
        const body = news.length === 1 ? news[0][0] + " · " + news[0][1] : news.map(([kind, name]) => name + " (" + kind + ")").join(", ");
        fetch("/api/notify", {method: "POST", headers: {"Content-Type": "application/json"},
            body: JSON.stringify({title: "PKLab · " + tr("Amis"), body})}).catch(() => {});
    }
    let hostMode = "coop";
    const friendCode = data => /^[0-9]{6}$/.test(data.short || "") ? data.short.slice(0, 3) + " " + data.short.slice(3) : data.me;
    const uiIcon = (path, cls = "social-i") => '<img class="' + cls + '" src="/data/ui/' + path + '.png" alt="" draggable="false">';
    const empty = (text, species) => '<div class="social-empty"><img src="/data/hd/' + species + '.png" alt="" draggable="false"><p class="social-muted">' +
        renderText(text) + '</p></div>';
    const snapHtml = (game, cls = "social-snap") => game ? '<img class="' + cls + '" src="/data/snaps/' + String(game).replace(/[^A-Z0-9]+/gi, "_") +
        '.png" alt="" draggable="false" onerror="this.remove()">' : "";
    const roomBalls = ["poke_ball", "great_ball", "ultra_ball", "dive_ball", "dusk_ball", "luxury_ball", "nest_ball", "net_ball", "quick_ball", "heal_ball"];
    const roomBall = id => roomBalls[[...String(id)].reduce((sum, ch) => (sum * 31 + ch.charCodeAt(0)) >>> 0, 7) % roomBalls.length];
    const sceneBgs = ["grass", "plain", "longgrass", "sand", "pond", "mountain", "cave", "building"];
    const trophyIcons = {first_catch: "balls/poke_ball", first_shiny: "items/shiny_charm", ten_trainers: "items/x_attack",
        nuzlocke_five: "items/heal", challenge: "items/exp_share"};
    const rankBalls = ["master_ball", "ultra_ball", "great_ball"];

    for (const element of dialog.querySelectorAll("[data-social-text]")) {
        element.textContent = tr(element.dataset.socialText);
    }
    $("socialCoopBetaReport").addEventListener("click", () => fetch("/api/open-link", {method: "POST",
        headers: {"Content-Type": "application/json"}, body: JSON.stringify({key: "issues"})}).catch(() => {}));
    for (const input of dialog.querySelectorAll("[data-social-placeholder]")) {
        input.placeholder = tr(input.dataset.socialPlaceholder);
        input.setAttribute("aria-label", input.placeholder);
    }
    for (const element of dialog.querySelectorAll("[data-social-label]")) {
        element.setAttribute("aria-label", tr(element.dataset.socialLabel));
        element.title = tr(element.dataset.socialLabel);
    }

    function showFriendsOnline(friends = []) {
        const list = friends.filter(friend => friend.online);
        const online = list.length;
        $("socialLibraryLabel").textContent = tr("Amis") + (online ? " (" + online + ")" : "");
        const faces = list.slice(0, 3).map(friend => '<span><img src="/data/hd/' + (Number(friend.avatar) || 25) + '.png" alt="" draggable="false"></span>');
        const html = '<span class="sp-av">' + (faces.join("") || '<span class="sp-ball"><img src="/data/ui/balls/friend_ball.png" alt="" draggable="false"></span>') +
            '</span><span class="sp-l">' + safe(tr("Amis")) + '</span>' + (online ? '<span class="sp-on"><i></i>' + online + " " + safe(tr("en ligne")) + '</span>' : "");
        if ($("socialPlay").dataset.rendered !== html) {
            $("socialPlay").innerHTML = html;
            $("socialPlay").dataset.rendered = html;
        }
        $("socialPlay").setAttribute("aria-label", tr("Amis") + (online ? " · " + online + " " + tr("en ligne") : ""));
    }

    showFriendsOnline();

    const errors = {
        invalid: "Vérifie les champs saisis.",
        invalid_code: "Le format du code est invalide.",
        relay_url: "Le service Amis est indisponible.",
        unavailable: "Le service Amis est indisponible.",
        identity: "Le service Amis ne reconnaît plus ce profil.",
        unknown_friend: "Code ami introuvable.",
        code_attempts: "Trop d’essais de code ami. Réessaie dans une heure.",
        unknown_room: "Groupe inaccessible ou invitation invalide.",
        forbidden: "Cette action est réservée au propriétaire.",
        limit: "La limite de membres, de groupes ou d’amis est atteinte.",
        slow_down: "Attends quelques secondes avant de renvoyer un message.",
        shiny_missing: "Ce shiny n’est plus disponible. Choisis-en un autre.",
        invalid_avatar: "Choisis un avatar dans la liste.",
        private_friend_required: "Tu peux écrire en privé à tes amis qui ont accepté ta demande.",
        challenge_active: "Un défi est déjà en cours.",
        challenge_missing: "Ce défi est terminé ou indisponible.",
        challenge_progress_required: "Lance le jeu du défi et active le partage de progression.",
        coop_incompatible_rom: "Choisis une ROM compatible de la même édition que la partie.",
        coop_3ds_paused: "Le mode en ligne n’est pas encore disponible sur les jeux 3DS.",
        coop_3ds_soul_only: apartText,
        coop_transport_unsupported: "Le service Amis doit être mis à jour pour cette version de la coop.",
        coop_direct_unreachable: "Le PC de l’hôte est injoignable. L’hôte doit lancer la partie en premier.",
        coop_rom_required: "Choisis le fichier de ta ROM.",
        coop_trade_game_open: "Quitte d’abord ce jeu : PKLab modifie ta sauvegarde quand le jeu est fermé.",
        coop_trade_pokemon_only: "Pour ce jeu, les échanges se font uniquement avec des Pokémon.",
        coop_trade_no_space: "Plus de place dans ton équipe ni dans ton PC.",
        coop_trade_last_pokemon: "Garde au moins un Pokémon dans ton équipe.",
        coop_rom_changed: "Le fichier ROM a changé. Sélectionne-le à nouveau.",
        coop_guest_pending: "Ton ami doit d’abord accepter l’invitation.",
        coop_save_pending: "Tous les joueurs doivent sauvegarder leur progression.",
        coop_party_full: "La partie est complète (4 joueurs).",
        coop_trade_unavailable: "Cet échange est indisponible.",
        coop_soul_duo: "Le Soul Link est disponible dans une coop de 2 à 4 joueurs.",
        coop_soul_waiting: "Au moins deux joueurs doivent activer le Soul Link.",
        coop_soul_started: "Cette partie Soul Link a déjà commencé.",
        coop_soul_starter: "Choisis un Pokémon disponible dans ton équipe.",
        coop_soul_team: "Aucun Pokémon disponible à lier, ou plus de places d’équipe libres (6 maximum).",
        coop_soul_fix: "Correction impossible : le Pokémon doit être dans ton équipe et pas déjà lié ailleurs.",
        coop_soul_area: "Impossible de rejoindre ce groupe : il est perdu ou complet (4 joueurs).",
        coop_trade_changed: "L’offre a changé. Vérifie les deux propositions avant de confirmer.",
        coop_trade_not_saved: "La sauvegarde ne contient pas encore l’échange : sauvegarde à nouveau dans le jeu.",
        coop_trade_same_kind: "Proposez chacun un Pokémon ou chacun un lot d’objets.",
        coop_trade_bad_save: "Cette sauvegarde est illisible ou incompatible.",
        coop_trade_bad_pokemon: "Ce Pokémon est indisponible ou illisible.",
        coop_trade_bad_item: "Vérifie la quantité et la place dans le sac.",
        coop_trade_bad_money: "Montant impossible : vérifie ton argent et la limite de l’autre joueur.",
        coop_trade_busy: "Reviens sur la carte pour poursuivre l’échange.",
        coop_trade_live_field: "Reviens sur la carte, hors combat et hors sauvegarde, puis réessaie.",
        coop_trade_live_save: "Sauvegarde dans le jeu pour sécuriser ton offre, puis confirme à nouveau.",
        coop_trade_pending: "Un échange est en attente. Ouvre Amis puis l’échange avec ton ami pour vérifier la sauvegarde.",
        coop_trade_save_changed: "La sauvegarde a changé après la confirmation. PKLab a conservé la copie préparée.",
        coop_game_open: "Une partie est ouverte. Sauvegarde-la avant de relancer la coop.",
        unknown_coop_session: "Cette invitation n’est plus disponible.",
        coop_session_inactive: "Cette invitation n’est plus disponible.",
        coop_session_closed: "Cette invitation n’est plus disponible.",
    };

    function status(message, error = false) {
        $("socialStatus").textContent = message ? tr(message) : "";
        $("socialStatus").dataset.error = error;
    }

    async function api(action, data = {}) {
        const response = await fetch("/api/social", {
            method: "POST",
            headers: {"Content-Type": "application/json"},
            body: JSON.stringify({...data, action}),
            signal: typeof AbortSignal.timeout === "function" ? AbortSignal.timeout(6500) : undefined,
        });
        const result = await response.json();
        if (!result.ok) throw new Error(result.error);
        return result;
    }

    const COOP_QUICK = new Set(["list", "talk", "trade_state", "spectate_list", "spectate_chat", "collision"]);

    async function coopApi(action, data = {}) {
        const response = await fetch("/api/coop", {
            method: "POST",
            headers: {"Content-Type": "application/json"},
            body: JSON.stringify({...data, action}),
            signal: COOP_QUICK.has(action) && typeof AbortSignal.timeout === "function" ? AbortSignal.timeout(6500) : undefined,
        });
        const result = await response.json();
        if (!result.ok) throw new Error(result.error);
        return result;
    }

    const spectatorFiche = $("socialSpectatorFiche");
    const spectatorCanvas = $("socialSpectatorImage");
    const spectatorContext = spectatorCanvas.getContext("2d", {alpha: false});

    function renderBattleDirectory() {
        const {session, players} = battleDirectory;
        $("socialLiveBattles").hidden = !session;
        update("socialLiveBattlePlayers", players.map(({peer, nickname, battle}) =>
            '<button type="button" class="bar-btn social-live-player" data-watch-peer="' + safe(peer) + '">' +
            safe(nickname) + (battle ? ' · ' + safe(tr("En combat")) : '') + '</button>').join("") ||
            empty("Aucun joueur à regarder", 448));
        const picker = $("socialSpectatorPicker");
        const view = spectating;
        const choices = view && session === view.session ? players : [];
        picker.hidden = !view || !choices.some(({peer}) => peer !== view.peer);
        const currentChoice = view && !choices.some(({peer}) => peer === view.peer) ?
            [{peer: view.peer, nickname: view.nickname}, ...choices] : choices;
        update("socialSpectatorPicker", currentChoice.map(({peer, nickname}) =>
            '<option value="' + safe(peer) + '">' + safe(nickname) + '</option>').join(""));
        if (view) picker.value = view.peer;
    }

    async function refreshBattleDirectory() {
        if (!dialog.open || document.hidden || battleDirectoryBusy) return;
        battleDirectoryBusy = true;
        try {
            const result = await coopApi("spectate_list");
            if (dialog.open) {
                battleDirectory = {session: result.session, battles: result.battles || [], players: result.players || result.battles || []};
                renderBattleDirectory();
            }
        } catch (_) {
        } finally {
            battleDirectoryBusy = false;
        }
    }

    function chooseBattle(peer) {
        const choice = battleDirectory.players.find(entry => entry.peer === peer) || battleDirectory.battles.find(entry => entry.peer === peer);
        if (choice && battleDirectory.session) {
            startSpectator(battleDirectory.session, peer, choice.nickname);
            return;
        }
        const friend = current?.friends.find(row => row.id === peer && row.state === "friend" && row.online && row.game);
        if (friend) startSpectator(null, peer, friend.nickname);
    }

    function closeSpectator(switching = false) {
        const previous = spectating;
        spectating = null;
        dialog.classList.remove("social-battle-live");
        document.body.classList.remove("social-battle-screen");
        $("socialSpectator").hidden = true;
        $("socialSpectatorToast").hidden = true;
        if (spectatorFiche.open) spectatorFiche.close();
        spectatorCanvas.hidden = true;
        spectatorContext.clearRect(0, 0, spectatorCanvas.width, spectatorCanvas.height);
        if (previous) {
            previous.controller.abort();
            clearTimeout(previous.chatTimer);
            clearTimeout(previous.toastTimer);
            if (!switching) syncGameLayout();
        }
    }

    async function paintBattle(view) {
        if (view.painting) return;
        view.painting = true;
        try {
            while (view.pending && spectating === view && !view.ended) {
                const frame = view.pending;
                view.pending = null;
                const type = frame[0] === 82 && frame[1] === 73 && frame[2] === 70 && frame[3] === 70 ?
                    "image/webp" : "image/jpeg";
                const bitmap = await createImageBitmap(new Blob([frame], {type}));
                try {
                    if (spectating !== view || view.ended) return;
                    if (spectatorCanvas.width !== bitmap.width || spectatorCanvas.height !== bitmap.height) {
                        spectatorCanvas.width = bitmap.width;
                        spectatorCanvas.height = bitmap.height;
                    }
                    spectatorContext.drawImage(bitmap, 0, 0);
                    spectatorCanvas.hidden = false;
                    $("socialSpectatorStatus").textContent = "";
                } finally {
                    bitmap.close();
                }
            }
        } catch (_) {
        } finally {
            view.painting = false;
        }
    }

    async function receiveBattle(view) {
        try {
            const response = await fetch("/api/coop/battle-video", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({session: view.session, peer: view.peer, order: view.order}),
                signal: view.controller.signal,
            });
            if (!response.ok || !response.body) throw new Error("Battle stream unavailable");
            const reader = response.body.getReader();
            let buffered = new Uint8Array(0);
            try {
                while (spectating === view && !view.ended) {
                    const {value, done} = await reader.read();
                    if (done) break;
                    const bytes = new Uint8Array(buffered.byteLength + value.byteLength);
                    bytes.set(buffered);
                    bytes.set(value, buffered.byteLength);
                    const sizes = new DataView(bytes.buffer);
                    let offset = 0;
                    while (bytes.byteLength - offset >= 4) {
                        const length = sizes.getUint32(offset);
                        if (length === 0xffffffff) {
                            view.ended = true;
                            break;
                        }
                        if (length > 98304) throw new Error("Invalid battle frame");
                        if (bytes.byteLength - offset - 4 < length) break;
                        if (length) view.pending = bytes.subarray(offset + 4, offset + 4 + length);
                        offset += 4 + length;
                    }
                    buffered = bytes.slice(offset);
                    if (view.pending && !view.ended) paintBattle(view);
                }
            } finally {
                await reader.cancel().catch(() => {});
            }
            if (spectating === view && view.ended) {
                $("socialSpectatorStatus").textContent = tr("Le partage du jeu est terminé.");
                setTimeout(() => {
                    if (spectating !== view) return;
                    if (battleDirectory.session === view.session && battleDirectory.players.some(row => row.peer !== view.peer)) {
                        closeSpectator();
                        $("socialLiveBattlePlayers").querySelector("button")?.focus();
                    } else {
                        closeDrawer();
                    }
                }, 900);
            } else if (spectating === view) {
                throw new Error("Battle stream disconnected");
            }
        } catch (_) {
            if (spectating === view) $("socialSpectatorStatus").textContent = tr("Direct indisponible");
        }
    }

    function positionBattleScreen() {
        if (!spectating) return;
        const viewport = $("gameViewPlaceholder").getBoundingClientRect();
        for (const edge of ["left", "top", "width", "height"]) {
            dialog.style.setProperty("--battle-" + edge, viewport[edge] + "px");
        }
    }

    function startSpectator(session, peer, nickname) {
        if (spectating?.session === session && spectating.peer === peer && !spectating.ended) return;
        const switching = !!spectating;
        closeSpectator(switching);
        const friend = current?.friends.find(row => row.id === peer);
        nickname ||= friend?.nickname || tr("En direct");
        watchOrder = Math.max(Date.now() * 1000, watchOrder + 1);
        const view = {session, peer, nickname, order: watchOrder, controller: new AbortController(), chatTimer: null};
        $("socialSpectatorMessage").value = "";
        $("socialSpectatorChatStatus").textContent = "";
        update("socialSpectatorTeam", "");
        update("socialSpectatorMessages", "");
        spectating = view;
        dialog.classList.add("social-battle-live");
        document.body.classList.add("social-battle-screen");
        positionBattleScreen();
        syncGameLayout();
        $("socialSpectatorTitle").textContent = nickname;
        $("socialSpectatorStatus").textContent = tr("Connexion au direct…");
        $("socialSpectator").hidden = false;
        renderBattleDirectory();
        (switching && !$("socialSpectatorPicker").hidden ? $("socialSpectatorPicker") : $("socialSpectatorClose")).focus();
        refreshBattleDirectory();
        receiveBattle(view);
        refreshBattleChat(view);
    }

    function renderBattleChat(view, result) {
        if (spectating !== view) return;
        const team = result.team || [];
        view.team = team;
        view.names = result.names || {};
        update("socialSpectatorTeam", team.map((mon, slot) => {
            const translated = result.names?.[mon.id];
            const name = translated ? (I18N?.names[translated] || tr(translated)) : "#" + mon.id;
            const types = [mon.type1, mon.type2].filter(type => type && Object.hasOwn(TYPE_COLORS, type));
            const hp = Number.isInteger(mon.hpCur) && Number.isInteger(mon.hpMax) && mon.hpMax > 0 ?
                '<div class="spectator-mon-hp"><meter min="0" max="' + mon.hpMax + '" value="' + mon.hpCur +
                '" low="' + Math.ceil(mon.hpMax * .25) + '" high="' + Math.ceil(mon.hpMax * .5) +
                '" optimum="' + mon.hpMax + '" aria-label="' + renderText("PV") + '"></meter><span>' +
                mon.hpCur + ' / ' + mon.hpMax + ' ' + renderText("PV") + '</span></div>' : "";
            const status = mon.hpCur === 0 ? '<span class="social-muted">' + renderText("K.O.") + "</span>" :
                statusBadge(mon.status);
            return '<button type="button" class="spectator-mon" data-party-slot="' + slot + '"><img src="/data/hd/' + Number(mon.id) + '.png" alt="">' +
                '<div class="spectator-mon-info"><strong title="' + safe(name) + '">' + safe(name) +
                (mon.shiny ? ' <span class="spectator-mon-shiny">✦</span>' : "") + '</strong>' +
                '<div class="spectator-mon-meta"><span>' + renderText("Nv.") + ' ' + safe(mon.level) +
                "</span>" + typeTagList(types) + status + "</div></div>" + hp + "</button>";
        }).join("") || empty("Équipe en attente…", 143));
        if (view.ficheSlot != null) renderSpectatorFiche(view);
        const log = $("socialSpectatorMessages");
        const atEnd = log.scrollHeight - log.scrollTop - log.clientHeight < 38;
        const clock = new Intl.DateTimeFormat(PKLAB_LANG, {hour: "2-digit", minute: "2-digit"});
        const privateMessages = result.messages || view.privateMessages || [];
        const privateEnd = privateMessages.at(-1)?.id || 0;
        if ((view.lastMessage || 0) > privateEnd) return;
        const newest = privateMessages.findLast(message => message.sender === view.peer && message.id > view.lastMessage);
        if (result.messages) {
            view.privateMessages = privateMessages;
            view.firstMessage ??= privateEnd;
            view.lastMessage = privateEnd;
        }
        const groupMessages = result.groupMessages || [];
        if (result.group !== view.group || (groupMessages.at(-1)?.id || 0) >= (view.groupMessages?.at(-1)?.id || 0)) {
            view.group = result.group;
            view.groupMessages = groupMessages;
        }
        const messages = [
            ...(view.groupMessages || []),
            ...privateMessages.filter(message => message.id > view.firstMessage).map(message => ({...message, private: true})),
        ].sort((a, b) => Math.floor(a.at) - Math.floor(b.at) || Number(!!a.private) - Number(!!b.private) || a.id - b.id);
        if (newest) {
            const toast = $("socialSpectatorToast");
            update("socialSpectatorToast", "<b>" + safe(newest.nickname) + "</b><span>" + messageHtml(newest.body) + "</span>");
            toast.hidden = false;
            clearTimeout(view.toastTimer);
            view.toastTimer = setTimeout(() => { toast.hidden = true; }, 4000);
        }
        update("socialSpectatorMessages", messages.map(message => {
            const own = !!current?.me && current.me === message.sender;
            const stamp = Number.isFinite(message.at) ? '<time>' + clock.format(message.at * 1000) + '</time>' : "";
            return '<article class="social-message' + (own ? ' spectator-chat-mine' : '') + '">' +
                avatarHtml(message.avatar, message.nickname) + '<div class="social-message-card">' +
                '<div class="social-message-meta"><b>' + safe(message.nickname) + '</b>' +
                (message.private ? '<small>' + renderText("Message privé") + '</small>' : '') + stamp +
                '</div><div class="spectator-chat-text">' + messageHtml(message.body) + '</div></div></article>';
        }).join("") || empty("Envoie le premier message.", 441));
        if (atEnd) log.scrollTop = log.scrollHeight;
    }

    function spectatorTrait(id, label, value, description) {
        return '<span class="fiche-chip spectator-fiche-trait"' +
            (description ? ' tabindex="0" aria-describedby="' + id + '"' : "") + '><b>' +
            renderText(label) + "</b>" + safe(value) +
            (description ? '<span id="' + id + '" class="spectator-fiche-tip" role="tooltip">' +
                safe(description) + "</span>" : "") + "</span>";
    }

    function renderSpectatorFiche(view) {
        const mon = view.team?.[view.ficheSlot];
        if (!mon) {
            closeSpectatorFiche(view);
            return;
        }
        const name = view.names?.[mon.id];
        $("socialSpectatorFicheTitle").textContent = name ? (I18N?.names[name] || tr(name)) : "#" + mon.id;
        const sprite = $("socialSpectatorFicheSprite");
        const spriteFile = Number(mon.id) + ".png";
        const normalSprite = "/data/hd/" + spriteFile;
        const shiny = mon.shiny === true;
        const spritePath = shiny ? SHINY_SPRITE_URL + spriteFile : normalSprite;
        if (sprite.dataset.source !== spritePath) {
            sprite.dataset.source = spritePath;
            sprite.onerror = shiny ? () => {
                sprite.onerror = null;
                sprite.src = normalSprite;
            } : null;
            sprite.src = spritePath;
        }
        const ability = view.ficheData?.abilities?.[mon.abilityId];
        const talent = ability ? (I18N?.ability?.[ability] || I18N?.names[ability] || tr(ability)) :
            mon.abilityId ? "#" + mon.abilityId : "—";
        const attacks = (mon.moves || []).map((id, slot) => {
            if (!id) return "";
            const move = view.ficheData?.moves?.[id];
            const remaining = mon.pp?.[slot];
            const maximum = mon.ppMaxMoves?.[slot];
            const pp = Number.isInteger(remaining) ? remaining + (maximum ? " / " + maximum : "") : "—";
            const type = Object.hasOwn(TYPE_COLORS, move?.[1]) ? typeTag(move[1]) : "";
            const description = view.moveDescriptions?.[id];
            return '<tr><td><div class="spectator-fiche-move"><strong>' + safe(move?.[0] || "#" + id) +
                "</strong>" + type + "</div>" +
                (description ? '<p class="spectator-fiche-description">' + safe(description) + "</p>" : "") +
                '</td><td class="pw">' + safe(pp) + " PP</td></tr>";
        }).join("");
        const rows = attacks ? '<table class="fiche-table"><tbody>' + attacks + "</tbody></table>" :
            '<p class="fiche-empty">' + renderText("Attaques indisponibles") + "</p>";
        update("socialSpectatorFicheBody", ficheSection(renderText("Attaques"), rows));
        update("socialSpectatorFicheTraits",
            spectatorTrait("socialSpectatorTalentTip", "Talent", talent, ability ? abilityDescription(ability) : "") +
            spectatorTrait("socialSpectatorNatureTip", "Nature", mon.nature ? tr(mon.nature) : "—",
                mon.nature ? tr(natureDescription(mon.nature)) : ""));
    }

    function closeSpectatorFiche(view) {
        const slot = view.ficheSlot;
        view.ficheSlot = null;
        if (spectatorFiche.open) spectatorFiche.close();
        $("socialSpectatorTeam").querySelector('[data-party-slot="' + slot + '"]')?.focus();
    }

    let spectatorMoveDescriptions;
    $("socialSpectatorTeam").addEventListener("click", async event => {
        const button = event.target.closest("[data-party-slot]");
        const view = spectating;
        if (!button || !view) return;
        view.ficheSlot = Number(button.dataset.partySlot);
        renderSpectatorFiche(view);
        if (view.ficheSlot != null && !spectatorFiche.open) spectatorFiche.showModal();
        const language = ["fr", "en", "es"].includes(PKLAB_LANG) ? PKLAB_LANG : "en";
        spectatorMoveDescriptions ??= fetch("/data/ui/hist/move_desc_" + language + ".json")
            .then(response => response.ok ? response.json() : null)
            .catch(() => null);
        await Promise.allSettled([
            loadFicheData(14).then(data => { view.ficheData = data; }),
            spectatorMoveDescriptions.then(data => {
                view.moveDescriptions = data;
                if (!data) spectatorMoveDescriptions = null;
            }),
        ]);
        if (spectating === view && view.ficheSlot != null) renderSpectatorFiche(view);
    });
    $("socialSpectatorFicheBack").addEventListener("click", () => {
        if (spectating) closeSpectatorFiche(spectating);
    });

    spectatorFiche.addEventListener("cancel", event => {
        event.preventDefault();
        event.stopPropagation();
        if (spectating) closeSpectatorFiche(spectating);
    });
    spectatorFiche.addEventListener("click", event => {
        if (event.target !== spectatorFiche || !spectating) return;
        const box = spectatorFiche.getBoundingClientRect();
        if (event.clientX < box.left || event.clientX >= box.right || event.clientY < box.top || event.clientY >= box.bottom) {
            closeSpectatorFiche(spectating);
        }
    });

    async function refreshBattleChat(view) {
        if (spectating !== view) return;
        try {
            if (!view.sending) renderBattleChat(view, await coopApi("spectate_chat", {session: view.session, peer: view.peer}));
        } catch (_) {
        } finally {
            if (spectating === view) view.chatTimer = setTimeout(() => refreshBattleChat(view), 450);
        }
    }

    $("socialSpectatorChat").addEventListener("submit", async event => {
        event.preventDefault();
        const view = spectating;
        const input = $("socialSpectatorMessage");
        const body = input.value.trim();
        if (!view || !body || view.sending) return;
        view.sending = true;
        try {
            const result = await coopApi("spectate_chat", {session: view.session, peer: view.peer, body});
            if (spectating === view && input.value.trim() === body) input.value = "";
            renderBattleChat(view, result);
            if (spectating === view) $("socialSpectatorChatStatus").textContent = "";
        } catch (error) {
            if (spectating === view) $("socialSpectatorChatStatus").textContent = tr(error.message === "battle_group_unavailable" ?
                "Tchat du combat indisponible" : errors[error.message] || "Message indisponible");
        } finally {
            view.sending = false;
        }
    });

    $("socialLiveBattlePlayers").addEventListener("click", event => {
        const button = event.target.closest("[data-watch-peer]");
        if (button) chooseBattle(button.dataset.watchPeer);
    });
    $("socialSpectatorPicker").addEventListener("change", event => chooseBattle(event.currentTarget.value));
    setInterval(refreshBattleDirectory, 800);
    $("socialSpectatorClose").addEventListener("click", closeDrawer);
    new ResizeObserver(positionBattleScreen).observe($("gameViewPlaceholder"));

    async function chooseCoopRom(expectedGame, party) {
        const response = await fetch("/api/pick-rom", {method: "POST"});
        const {path} = await response.json();
        if (!path) return null;
        const {game} = await coopApi("validate", {rom: path});
        if (expectedGame && game !== expectedGame) throw new Error("coop_incompatible_rom");
        const {romKey} = coopGames[game];
        const usual = localStorage.getItem(romKey);
        const kept = partyRoms();
        if (usual) for (const session of parties()) if (session.game === game && !kept[session.id]) rememberRom(session.id, usual);
        if (party) rememberRom(party, path);
        if (!party || !usual) localStorage.setItem(romKey, path);
        if (!party) localStorage.setItem(coopGameKey, game);
        return {rom: path, game};
    }

    const inviteLabel = () => soulOnly(preferredCoopGame()) ? "Inviter en Soul Link" : "Inviter en coop";

    async function createParty(rom, peer, game, soul) {
        const {session} = await coopApi("create", {rom, peer, game, soul});
        rememberRom(session.id, rom);
        if (soul) {
            if (!session.soulPlanned) await api("coop_soul_plan", {session: session.id});
            markSoul(session.id);
        }
        return session;
    }

    function parties() {
        return coop.sessions.filter(session => Object.hasOwn(coopGames, session.game) && (session.host === current?.me ||
            (session.members ? session.members[current?.me]?.joined : session.joined && session.guest === current?.me)));
    }

    function savesTogether(game, rom, party) {
        const path = text => String(text).replaceAll("\\", "/").toLowerCase();
        return parties().some(session => session.id !== party && session.game === game &&
            (apartGame(game) || !!rom && path(partyRom(session)) === path(rom)));
    }

    const savesNote = game => apartGame(game) ? "Sur 3DS, les parties d’un même jeu partagent la même sauvegarde." :
        "Même sauvegarde qu’une autre partie. Choisis une copie de la ROM pour les séparer.";

    function inviteButton(friend, make) {
        const known = coop.sessions.some(session => session.host === friend.id || session.guest === friend.id ||
            (session.members && Object.hasOwn(session.members, friend.id)));
        return known ? make("Nouvelle partie", "coop_new", friend.id) : make(inviteLabel(), "coop_create", friend.id);
    }

    function renderCoop(peer) {
        coopCard = {invite: ""};
        $("socialCoop").hidden = !coop.available || peer?.state !== "friend";
        if ($("socialCoop").hidden) return;
        const sessions = coop.sessions.filter(session =>
            session.host === peer.id || (session.members ? Object.hasOwn(session.members, peer.id) : session.guest === peer.id));
        const activeParty = coop.sessions.find(session => session.id === coop.active && session.host === current.me)
            || coop.sessions.find(session => session.game === preferredCoopGame() && session.host === current.me);
        const preferred = preferredCoopGame();
        const rom = localStorage.getItem(coopGames[preferred].romKey);
        const selection = rom ? '<span class="social-muted">' + safe(rom.split(/[\\/]/).pop()) + '</span>' : "";
        const settings = '<div class="social-line">' + selection +
            action("Choisir ma ROM", "coop_pick", "") + '</div>';
        const rows = sessions.map(session => {
            const apart = apartGame(session.game);
            const members = session.members ? Object.values(session.members) : [];
            const count = members.filter(member => member.joined).length;
            const names = members.map(member => safe(member.nickname)).join(", ");
            const roster = members.length ? '<span class="social-muted">' + count + '/4 · ' + names + '</span>' : "";
            const label = '<b>' + safe(partyLabel(session)) + '</b>' + roster;
            const pending = session.members ? !session.members[current.me]?.joined : !session.joined;
            if (pending || !session.joined) {
                const incoming = session.host !== current.me;
                return '<div class="social-line">' + label + '<span>' + renderText(incoming ? "Invitation reçue" : "Invitation envoyée") +
                    '</span>' + (incoming ? action(isSoul(session) ? "Accepter" : "Accepter la coop", "coop_join", session.id) : "") +
                    action(incoming ? "Refuser" : "Annuler", "coop_close", session.id) + '</div>';
            }
            const active = coop.active === session.id;
            const saved = session.revision > 0 && session.confirmed === session.revision;
            const host = session.host === current.me;
            const hostAway = !host && !current.friends.some(friend => friend.id === session.host && friend.online);
            const statusText = apart && isSoul(session) ? active ? "Soul Link en cours" : "Soul Link prêt : chacun lance sa partie" : apart && !active ? "Coop prête : chacun lance sa partie" : active ? "Coop en cours" : host ? "Coop prête" : hostAway ? "L’hôte est absent : lance la partie sans lui" : "Le PC de ton ami héberge la partie";
            const spectator = active && !apart && session.members?.[peer.id]?.joined ? action("Regarder son gameplay", "coop_spectate_watch", session.id) : "";
            const progress = session.revision > 0 ? '<span class="social-muted">' +
                renderText(saved ? "Sauvegardé par tous les joueurs" : "En attente des sauvegardes") + '</span>' : "";
            return '<div class="social-line">' + label + '<span>' + renderText(statusText) + '</span>' +
                (!active ? action(coop.gameOpen || isSoul(session) ? launchLabel(session) : host ? "Héberger la coop" : hostAway ? "Lancer la partie" : "Rejoindre la partie", "coop_launch", session.id) : "") +
                (!active && session.confirmed === session.revision ? action("Fermer la session", "coop_close", session.id) : "") +
                spectator + progress + '</div>';
        }).join("");
        let invite = inviteButton(peer, action);
        if (activeParty?.members && !activeParty.soulReady?.length && !Object.hasOwn(activeParty.members, peer.id)
                   && Object.keys(activeParty.members).length < 4) {
            invite = action("Inviter dans ma partie", "coop_invite", activeParty.id + ":" + peer.id) + invite;
        }
        coopCard.invite = invite;
        const noted = sessions.map(session => session.game).find(apartGame) || !sessions.length && apartGame(preferred) && preferred;
        update("socialCoop", '<span class="social-label">' + renderText("Coop entre amis") + '</span>' + rows + settings +
            '<p class="social-muted">' + renderText(noted ? apartNote(noted) :
                "Chacun joue sur sa ROM, originale ou randomisée, et sauvegarde dans son jeu.") + '</p>');
    }

    function soulSession() {
        return coop.sessions.find(session => {
            const members = Object.values(session.members || {});
            return session.id === coop.active && session.joined && Object.hasOwn(coopGames, session.game) &&
                members.length >= 2 && members.length <= 4 && members.filter(member => member.joined).length >= 2;
        });
    }

    function soulChoices() {
        const active = soulSession();
        return parties().filter(session => session === active ||
            isSoul(session) && !session.closed && Object.keys(session.members || {}).length <= 4);
    }

    function soulCandidate() {
        const choices = soulChoices();
        return choices.find(session => session.id === soulPick) || soulSession() || choices[0] || null;
    }

    function renderSoulLink() {
        $("socialSoulLink").hidden = true;
        const session = soulCandidate();
        $("socialHomeSoul").hidden = !session;
        if (!session) return;
        const me = current?.me;
        const nameOf = id => id === me ? current?.nickname || "" : session.members?.[id]?.nickname ||
            current?.friends.find(friend => friend.id === id)?.nickname || "";
        const others = Object.keys(session.members || {}).filter(id => id !== me);
        $("socialHomeSoulSub").textContent = partyLabel(session) + " · " + (others.length + 1) + "/4" +
            (others.length ? " · " + tr("avec") + " " + others.map(nameOf).join(", ") : "");
        const live = soulSession()?.id === session.id;
        const view = soulLink?.session === session.id ? soulLink.state : null;
        const ready = view?.ready || session.soulReady || [];
        const started = view ? view.started : session.soulStarted;
        const pill = (text, kind) => {
            $("socialHomeSoulPill").className = "social-pill" + (kind ? " social-pill-" + kind : "");
            $("socialHomeSoulPill").innerHTML = "<i></i>" + renderText(text);
        };
        const checks = () => [me, ...others].map(id => '<span class="social-soul-check' + (ready.includes(id) ? " on" : "") + '">' +
            safe(nameOf(id)) + '</span>').join("");
        const selected = $("socialSoulStarter")?.value;
        const graveOpen = !!document.querySelector("#socialHomeSoulBody .social-soul-grave")?.open;
        const fixOpen = document.querySelector("#socialHomeSoulBody .soul-fix-menu[open]")?.dataset.area;
        const rules = view?.rules || session.soulRules || {};
        const host = session.host === me || (!!session.hostAway && !!session.members?.[me]?.joined);
        const rulesLine = '<div class="social-soul-rules"><span class="social-label">' + renderText("Règles") + '</span>' + (host ?
            soulRuleKeys.map(key => '<button class="social-soul-rule" type="button" data-social-action="soul_rule" data-id="' + key +
                '" aria-pressed="' + !!rules[key] + '">' + renderText(soulRuleLabels[key]) + '</button>').join("") :
            soulRuleKeys.filter(key => rules[key]).map(key => '<span class="social-soul-rule" aria-pressed="true">' + renderText(soulRuleLabels[key]) +
                '</span>').join("") || '<span class="social-muted">' + renderText("Aucune règle en plus") + '</span>') + '</div>';
        const warnings = (view?.warnings || []).map(text => '<p class="social-soul-warn">' + safe(text) + '</p>').join("");
        let content;
        if (!live) {
            const waiting = others.filter(id => !session.members?.[id]?.joined);
            pill(waiting.length && waiting.length === others.length ? "Invitation envoyée" : "Partie pas lancée");
            content = '<div class="social-soul-empty"><img src="/data/hd/' + (waiting.length ? 175 : 25) + '.png" alt="" draggable="false"><p class="social-muted">' +
                (waiting.length ? safe(waiting.map(nameOf).join(", ")) + " " + renderText(waiting.length > 1 ? "n’ont pas encore accepté l’invitation." : "n’a pas encore accepté l’invitation.") + " " : "") +
                renderText("Lancez la partie : le Soul Link démarre dès que 2 joueurs l’ont activé, les autres rejoignent en cours de route.") + '</p>' +
                button(launchLabel(session), "coop_launch", session.id, true) + '</div>';
        } else if (!started) {
            const joined = ready.includes(me);
            pill(joined ? "En attente des autres joueurs" : "À activer", "on");
            content = '<p class="social-muted">' + renderText("Les premières captures d’une même zone sont liées. Un K.O. condamne tout le groupe.") + '</p>' +
                '<div class="social-soul-ready">' + checks() +
                (joined ? button("Annuler l’activation", "soul_leave", session.id) : button("Activer Soul Link", "soul_join", session.id, true)) + '</div>';
        } else if (!ready.includes(me)) {
            pill("En cours", "on");
            content = '<p class="social-muted">' + renderText("Le Soul Link a déjà commencé. Rejoins-le : tu seras lié aux autres à partir des prochaines zones.") + '</p>' +
                '<div class="social-soul-ready">' + checks() + button("Rejoindre le Soul Link", "soul_join", session.id, true) + '</div>';
        } else {
            const pairs = view?.pairs || [];
            const count = state => pairs.filter(pair => pair.status === state).length;
            pill(count("linked") + " " + tr(count("linked") > 1 ? "groupes liés" : "groupe lié"), "on");
            const starterPair = pairs.find(pair => pair.area === "starter");
            const starter = view && !view.starter && (!starterPair || starterPair.roster?.includes(me)) ? '<div class="social-line social-soul-starter">' +
                '<select id="socialSoulStarter" aria-label="' + renderText("Choisir le starter") + '"><option value="">' +
                renderText("Choisir le starter") + "</option>" + (view.starters || []).map(mon =>
                    '<option value="' + safe(mon.id) + '">' + safe(I18N?.names[mon.name] || tr(mon.name)) +
                    "</option>").join("") + "</select>" + button("Lier mon starter", "soul_starter", session.id, true) + "</div>" : "";
            const freeMons = (view?.party || []).filter(mon => !mon.used);
            const teamOptions = '<option value="">—</option>' + freeMons.map(mon =>
                '<option value="' + safe(mon.id) + '">' + safe(I18N?.names[mon.name] || tr(mon.name)) + "</option>").join("");
            const addGroup = freeMons.length ? '<details class="social-soul-add"><summary>' + renderText("Ajouter un groupe") + '</summary>' +
                '<p class="social-muted">' + renderText("Capture non détectée ? Crée le groupe avec ton Pokémon : les autres joueurs y lieront le leur avec « Corriger ».") + '</p>' +
                '<div class="social-line"><input id="socialSoulAddName" maxlength="60" placeholder="' + safe(tr("Nom de la zone")) + '" aria-label="' +
                safe(tr("Nom de la zone")) + '"><select id="socialSoulAddMon" aria-label="' + safe(tr("Pokémon")) + '">' + teamOptions + '</select>' +
                button("Ajouter", "soul_add", session.id, true) + '</div></details>' : "";
            const status = {waiting: "En attente", linked: "Lié", lost: "Perdu"};
            const order = [me, ...others];
            const chain = '<span class="soul-chain" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/></svg></span>';
            const fixer = pair => {
                const mine = pair.players[me];
                const act = (kind, label, extra = "") => '<button type="button" class="soul-fix-act' + extra + '" data-kind="' + kind + '">' +
                    renderText(label) + '</button>';
                const acts = [];
                if (mine?.status === "alive") acts.push(act("dead", "Marquer K.O."));
                if (mine && mine.status !== "alive") acts.push(act("alive", "Remettre en vie"));
                if (mine && mine.status !== "miss") acts.push(act("miss", "Capture ratée"));
                if (mine) acts.push(act("clear", "Effacer ma ligne", " soul-fix-danger"));
                const mons = (view?.party || []).filter(mon => !mon.used).map(mon => {
                    const name = safe(I18N?.names[mon.name] || tr(mon.name));
                    return '<button type="button" class="soul-fix-mon" data-kind="mon" data-identity="' + safe(mon.id) + '" title="' + name + '">' +
                        '<img src="/data/hd/' + Number(mon.species) + '.png" alt="" draggable="false"><small>' + name + '</small></button>';
                });
                if (!acts.length && !mons.length) return "";
                return '<details class="soul-fix-menu" data-area="' + safe(pair.area) + '" data-label="' + safe(pair.label) + '"' +
                    (fixOpen === pair.area ? " open" : "") + '><summary>' + renderText(mine ? "Corriger" : "Lier un Pokémon") + '</summary>' +
                    (mons.length ? '<p class="soul-fix-title">' + renderText(mine ? "Remplacer par" : "Lier") + '</p><div class="soul-fix-mons">' +
                        mons.join("") + '</div>' : "") +
                    (acts.length ? '<div class="soul-fix-acts">' + acts.join("") + '</div>' : "") + '</details>';
            };
            const tile = pair => {
                const roster = order.filter(id => (pair.roster || order).includes(id));
                return '<div class="soul-duo soul-size-' + roster.length + '" data-state="' + safe(pair.status) + '"><div class="soul-duo-head"><b>' +
                    safe(pair.area === "starter" ? tr("Starters") : tr(pair.label)) + '</b><small>' + renderText(status[pair.status]) + '</small></div>' +
                    '<div class="soul-duo-mons">' + roster.map(id => {
                        const mon = pair.players[id];
                        const name = mon ? (I18N?.names[mon.name] || tr(mon.name)) : "—";
                        return '<span class="soul-mon" title="' + safe(nameOf(id) + " · " + name) + '">' + (mon ? '<img src="/data/hd/' + Number(mon.species) +
                            '.png" alt="" draggable="false">' : '<i class="soul-mon-none">?</i>') + '<small>' + safe(nameOf(id)) + '</small></span>';
                    }).join(chain) + '</div>' + (pair.status === "lost" ? '<p class="soul-cause">' + soulCause(pair, nameOf) + '</p>' : "") +
                    (pair.status === "lost" ? '<div class="social-line soul-grave-actions">' +
                        (pair.players[me]?.status === "dead" ? button("Faire revivre", "soul_grave_alive", pair.area, true) : "") +
                        button("Supprimer", "soul_grave_bury", pair.area) + '</div>' : "") +
                    (roster.includes(me) || (pair.status !== "lost" && roster.length < 4) ? fixer(pair) : "") + '</div>';
            };
            const tiles = pairs.filter(pair => pair.status !== "lost").map(tile).join("");
            const graves = pairs.filter(pair => pair.status === "lost");
            content = '<div class="social-soul-stats"><span><b>' + count("linked") + '</b>' + renderText("Liés") + '</span><span><b>' + count("waiting") + '</b>' +
                renderText("En attente") + '</span><span><b>' + count("lost") + '</b>' + renderText("Perdus") + '</span></div>' + warnings + starter + addGroup +
                (tiles ? '<div class="soul-duos">' + tiles + '</div>' : empty(graves.length ? "Aucun groupe en vie" : "Aucun lien enregistré", 25)) +
                (graves.length ? '<details class="social-soul-grave"' + (graveOpen ? " open" : "") + '><summary>' + uiIcon("balls/dusk_ball") + renderText("Cimetière") +
                    ' <span class="social-count">' + graves.length + '</span></summary><div class="soul-duos">' + graves.map(tile).join("") + '</div></details>' : "") +
                '<p class="social-muted social-soul-rule">' + renderText("Un Pokémon d’un groupe perdu est mis K.O. tout seul dès qu’il est dans ton équipe, hors combat.") + '</p>' +
                '<div class="social-soul-report">' + button("Copier le bilan", "soul_report_copy", session.id) + (others.length ?
                    button("Envoyer le bilan aux joueurs", "soul_report_send", session.id) : "") + '</div>';
        }
        const apart = apartGame(session.game) ? '<p class="social-muted social-soul-apart">' + renderText(apartNote(session.game)) + '</p>' : "";
        const choices = soulChoices();
        const picker = choices.length > 1 ? '<div class="social-soul-rules" role="group" aria-label="' + renderText("Choisir le Soul Link") + '">' +
            choices.map(row => '<button class="social-soul-rule" type="button" data-social-action="soul_pick" data-id="' + safe(row.id) +
                '" aria-pressed="' + (row.id === session.id) + '">' + safe(partyLabel(row) + " · " +
                partyPlayers(row).map(player => player.nickname).join(", ")) + '</button>').join("") + '</div>' : "";
        content = picker + apart + rulesLine + content;
        update("socialHomeSoulBody", content);
        const starterSelect = $("socialSoulStarter");
        if (selected && starterSelect && [...starterSelect.options].some(option => option.value === selected)) {
            starterSelect.value = selected;
        }
    }

    async function refreshSoulLink(actionName = "soul_state", starter, extra = {}) {
        const session = soulSession();
        if (!session) return;
        if (soulPending) {
            if (actionName === "soul_state") return;
            await soulPending.catch(() => {});
            if (soulSession()?.id === session.id) return refreshSoulLink(actionName, starter, extra);
            return;
        }
        const request = coopApi(actionName, {...extra, session: session.id, starter});
        soulPending = request;
        try {
            const result = await request;
            if (soulSession()?.id === session.id) {
                soulLink = {session: session.id, state: result.soul};
                renderSoulLink();
                if (actionName === "soul_state" && (result.soul.planned || isSoul(session)) && !result.soul.ready.includes(current?.me) &&
                    !autoSoul.has(session.id)) {
                    autoSoul.add(session.id);
                    setTimeout(() => run(() => refreshSoulLink("soul_join"), false), 0);
                }
            }
        } finally {
            if (soulPending === request) soulPending = null;
        }
    }

    $("socialHomeSoulBody").addEventListener("click", event => {
        const choice = event.target.closest?.(".soul-fix-act, .soul-fix-mon");
        const menu = choice?.closest(".soul-fix-menu");
        if (!menu) return;
        menu.open = false;
        const {kind, identity} = choice.dataset;
        run(() => refreshSoulLink("soul_fix", undefined, {area: menu.dataset.area, label: menu.dataset.label, kind, identity}));
    });
    $("socialHomeSoulBody").addEventListener("toggle", event => {
        const menu = event.target;
        if (!menu.matches?.(".soul-fix-menu") || !menu.open) return;
        for (const other of document.querySelectorAll("#socialHomeSoulBody .soul-fix-menu[open]")) if (other !== menu) other.open = false;
    }, true);

    setInterval(() => {
        if (dialog.open && !document.hidden && soulSession()) refreshSoulLink().catch(() => {});
    }, 2100);

    function tradeText(offer) {
        if (!offer) return renderText("Aucune offre");
        const name = I18N?.names[offer.name] || offer.name;
        return safe(name) + (offer.kind === "item" ? " ×" + Number(offer.count) : (offer.shiny ? " ✨" : ""));
    }

    function renderTrade() {
        const panel = tradePanel;
        $("socialTrade").hidden = !panel || panel.peer !== activePeer;
        if ($("socialTrade").hidden) return;
        const trade = panel.trade;
        let html = '<h3>' + renderText("Échange coop") + '</h3>';
        if (!trade) {
            update("socialTrade", html + action("Proposer un échange", "coop_trade_begin", ""));
            return;
        }
        const evolution = trade.evolution || panel.evolution;
        if (evolution) html += '<p>' + renderText("Ton Pokémon a évolué !") + ' ' + safe(evolution.name) + '</p>';
        if ((trade.phase === "done" && !trade.savePending) || trade.phase === "cancelled") {
            html += '<p>' + renderText(trade.phase === "done" ? (trade.live || panel.live ? "Échange reçu. Sauvegarde dans le jeu." : "Échange terminé") : "Échange annulé") + '</p>';
            update("socialTrade", html + action("Nouvel échange", "coop_trade_begin", ""));
            return;
        }
        const mine = trade.offers[trade.me], theirs = trade.offers[panel.peer];
        html += '<div class="social-line"><span>' + renderText("Ton offre") + '</span><b>' + tradeText(mine) +
            '</b><span>' + renderText("Offre de ton ami") + '</span><b>' + tradeText(theirs) + '</b></div>';
        if (trade.savePending || trade.phase === "committed" || trade.ready.includes(trade.me)) {
            const message = trade.savePending || trade.liveApplied ? "Échange reçu. Sauvegarde dans le jeu." :
                trade.done.includes(trade.me) ? "Ton échange est appliqué" :
                trade.phase === "committed" ? "Application de l’échange" : "En attente de ton ami";
            html += '<p>' + renderText(message) + '</p>';
            if (trade.savePending && trade.resolution) {
                html += '<p>' + renderText("PKLab ne peut pas vérifier l’échange. Vérifie ta sauvegarde avant de confirmer.") + '</p>';
                html += action("Je confirme que l’échange est sauvegardé", "coop_trade_confirm", trade.id);
                if (!mine) html += action("Renoncer au don", "coop_trade_waive", trade.id);
            }
        } else {
            if (!trade.ready.length) {
                if (panel.inventory) {
                    const mons = panel.inventory.pokemon.map(mon => {
                        const name = I18N?.names[mon.name] || mon.name;
                        return '<option value="' + safe(mon.slot) + '">' + safe(name + (mon.shiny ? " ✨" : "") +
                            " · " + (mon.slot.startsWith("p:") ? tr("Équipe") : tr("PC"))) + '</option>';
                    }).join("");
                    const items = panel.inventory.items.map(item => '<option value="' + Number(item.item) + '">' +
                        safe((I18N?.names[item.name] || item.name) + " ×" + item.count) + '</option>').join("");
                    if (mons) html += '<div class="social-line"><select id="coopTradeMon" aria-label="Pokémon">' +
                        mons + '</select>' + action("Proposer ce Pokémon", "coop_trade_offer_mon", "") + '</div>';
                    if (items) html += '<div class="social-line"><select id="coopTradeItem" aria-label="' +
                        renderText("Objet") + '">' + items + '</select><input id="coopTradeCount" type="number" min="1" max="99" value="1" aria-label="' +
                        renderText("Quantité") + '">' + action("Proposer cet objet", "coop_trade_offer_item", "") + '</div>';
                    if (panel.inventory.money > 0) html += '<div class="social-line"><input id="coopTradeMoney" type="number" min="1" max="' +
                        Number(panel.inventory.money) + '" value="1" aria-label="Pokédollars">' +
                        action("Proposer des Pokédollars", "coop_trade_offer_money", "") + '</div>';
                } else {
                    html += action("Voir mon équipe, mon PC et mon sac", "coop_trade_inventory", "");
                }
            }
            if (mine || theirs) {
                const label = mine && theirs ? "Confirmer l’échange" : mine ? "Confirmer le don" : "Accepter le don";
                html += action(label, "coop_trade_prepare", "");
            }
        }
        if (trade.phase === "open") html += action("Annuler l’échange", "coop_trade_cancel", "");
        update("socialTrade", html);
    }

    async function refreshTrade() {
        if (!tradePanel || tradePanel.peer !== activePeer) return;
        const panel = tradePanel;
        const response = await coopApi("trade_state", {session: panel.session, peer: panel.peer});
        if (panel === tradePanel) {
            if (panel.trade?.id !== response.trade?.id) panel.evolution = panel.live = null;
            if (response.trade?.live) panel.live = true;
            panel.trade = response.trade;
            if (response.trade?.evolution) panel.evolution = response.trade.evolution;
        }
    }

    async function tradeAction(command, id) {
        if (command === "coop_trade") {
            tradePanel = {session: id, peer: activePeer, trade: null, inventory: null};
            await refreshTrade();
            renderTrade();
            return;
        }
        const panel = tradePanel;
        if (!panel || panel.peer !== activePeer) return;
        const {session, peer} = panel;
        const args = {session, peer};
        const entry = coop.sessions.find(row => row.id === session);
        let kind = command.slice("coop_trade_".length);
        if (kind === "confirm" || kind === "waive") {
            const trade = panel.trade;
            if (trade?.id !== id || !trade.savePending || !trade.resolution) return;
            const seen = [trade.id, trade.revision, trade.resolution].join();
            if (!await pklabConfirm(tr(kind === "waive" ? "Renoncer définitivement au don ? Ton ami ne sera pas remboursé." :
                "As-tu vérifié que ta sauvegarde contient bien l’échange ? Cette confirmation est définitive."),
                kind === "waive" ? "Renoncer au don" : "Confirmer l'échange")) return;
            await refreshTrade();
            const now = panel.trade;
            if (!dialog.open || tradePanel !== panel || panel.peer !== activePeer || !now?.savePending
                    || [now.id, now.revision, now.resolution].join() !== seen) return changed();
            Object.assign(args, {trade: id, revision: trade.revision, proof: trade.resolution, decision: kind});
            kind = "resolve";
        }
        if (kind === "prepare") args.revision = panel.trade.revision;
        if (["inventory", "offer_mon", "offer_item", "offer_money"].includes(kind) ||
                kind === "prepare" && !panel.trade.offers[panel.trade.me]) {
            let rom = entry && partyRom(entry);
            if (!rom && coop.active !== session) rom = (await chooseCoopRom(entry?.game))?.rom;
            if (!rom && coop.active !== session) return;
            args.rom = rom;
            if (kind === "offer_mon") {
                args.selection = {kind: "pokemon", slot: $("coopTradeMon").value};
                kind = "offer";
            } else if (kind === "offer_item") {
                args.selection = {kind: "item", item: Number($("coopTradeItem").value), count: Number($("coopTradeCount").value)};
                kind = "offer";
            } else if (kind === "offer_money") {
                args.selection = {kind: "money", count: Number($("coopTradeMoney").value)};
                kind = "offer";
            }
        }
        const result = await coopApi("trade_" + kind, args);
        if (kind === "inventory") panel.inventory = result;
        else {
            if (panel.trade?.id !== result.trade?.id) panel.evolution = panel.live = null;
            if (result.trade?.live) panel.live = true;
            panel.trade = result.trade;
            if (result.trade?.evolution) panel.evolution = result.trade.evolution;
        }
        renderTrade();
    }

    function changed() {
        status("La situation a changé : rien n'a été fait.", true);
    }

    async function blockPlayer(code) {
        if (!await pklabConfirm(tr("Bloquer ce joueur ? Il sera retiré de tes amis, vos messages privés seront effacés et tu ne verras plus ses messages dans les groupes."),
            "Bloquer")) return;
        if (!ready) return changed();
        run(() => api("block", {code}));
    }

    async function reportPlayer(code, room) {
        const labels = {spam: "Spam", harassment: "Harcèlement", inappropriate: "Contenu inapproprié", other: "Autre"};
        const reason = await pklabChoose(tr("Pourquoi signaler ce joueur ?"),
            Object.entries(labels).map(([value, label]) => [value, tr(label)]), "Signaler");
        if (!reason) return;
        if (!ready) return changed();
        run(async () => {
            await api("report", {code, reason, room});
            status("Signalement envoyé. Merci.");
        });
    }

    async function deleteAccount() {
        const own = $("socialOwnCode").textContent;
        if (!await pklabConfirm(tr("Supprimer ton compte Amis ? Ton pseudo, tes amis, tes messages et ta progression partagée seront effacés du serveur. Cette action est définitive."),
            "Supprimer mon compte Amis")) return;
        if (!ready || $("socialOwnCode").textContent !== own) return changed();
        run(async () => {
            await api("delete_account");
            ready = false;
            $("socialContent").hidden = true;
            $("socialSetup").hidden = false;
            status("Compte supprimé.");
        });
    }

    async function coopAction(command, id) {
        if (command === "coop_spectate_watch") {
            startSpectator(id, activePeer);
            return;
        }
        if (command === "coop_pick") {
            const party = coop.sessions.find(entry => entry.id === id);
            await chooseCoopRom(party?.game, party?.id);
            return;
        }
        if (command === "coop_close") {
            await coopApi("close", {session: id});
            return;
        }
        if (command === "coop_invite" || command === "coop_kick") {
            const [session, peer] = id.split(":");
            await coopApi(command === "coop_kick" ? "kick" : "invite", {session, peer});
            return;
        }
        const session = command === "coop_create" ? null : coop.sessions.find(entry => entry.id === id);
        if (!session && command !== "coop_create") throw new Error("unknown_coop_session");
        let game = session?.game || preferredCoopGame();
        let rom = session ? partyRom(session) : localStorage.getItem(coopGames[game].romKey);
        if (!rom) {
            const choice = await chooseCoopRom(session?.game, session?.id);
            if (!choice) return;
            ({rom, game} = choice);
        }
        if (command === "coop_create") {
            if (!coop.sessions.some(entry => entry.game === game && (entry.host === id || entry.guest === id))) {
                await createParty(rom, id, game, soulOnly(game));
            }
            return;
        }
        if (command === "coop_join") {
            await coopApi("join", {rom, session: id, game});
            rememberRom(id, rom);
            return;
        }
        let latest = await coopApi("list");
        if (latest.gameOpen) {
            if (!await pklabConfirm(tr("As-tu sauvegardé dans le jeu ? Ta partie actuelle va se fermer."),
                "Fermer et rejoindre")) return;
            latest = await coopApi("list");
            if (!dialog.open || !latest.sessions?.some(entry => entry.id === id)) return changed();
        }
        const result = await launchGame(coopGames[game].engine, rom, tr(coopGames[game].label), false, game,
            {coopSession: id, coopReplace: latest.gameOpen});
        if (!result.ok) {
            status(errors[result.error] || result.error || errors.unavailable, true);
            return;
        }
        rememberRom(id, rom);
        soulPick = null;
        dialog.close();
        finishClose();
        resetStatsOverlay();
        if (await waitForDetection() !== "back") hideLibraryScreen();
    }

    function update(id, html) {
        const el = $(id);
        if (el.dataset.rendered === html) return;
        el.innerHTML = html;
        el.dataset.rendered = html;
    }

    function monLabel(mon) {
        const name = current.names?.[mon.id];
        return (name ? (I18N?.names[name] || tr(name)) : "#" + mon.id) + " · " + tr("Nv.") + " " + mon.level;
    }

    function monHtml(mon, label = false) {
        const sprite = "/data/hd/" + Number(mon.id) + ".png";
        return '<span class="social-mon" title="' + safe(monLabel(mon)) + '">' +
            '<img src="' + sprite + '" alt="' + safe(label ? "" : monLabel(mon)) + '">' +
            (label ? '✦ ' + safe(monLabel(mon)) : "") + '</span>';
    }

    function action(label, command, id) {
        return '<button class="bar-btn" type="button" data-social-action="' + command +
            '" data-id="' + safe(id) + '">' + renderText(label) + '</button>';
    }

    const metricLabels = {
        captures: "Captures", shinies: "Shinies rencontrés", trainers: "Combats de dresseurs",
    };
    const trophyLabels = {
        first_catch: "Première capture", first_shiny: "Premier shiny rencontré",
        ten_trainers: "10 combats de dresseurs", nuzlocke_five: "5 Pokémon vivants en Nuzlocke",
        challenge: "Défi de groupe réussi",
    };
    const names = game => tr(gameLabel(game));
    const gameOptions = GAMES.map(game =>
        '<option value="' + safe(game.value) + '">' + safe(names(game.value)) + '</option>').join("");
    const metricOptions = Object.entries(metricLabels).map(([key, label]) =>
        '<option value="' + key + '">' + renderText(label) + '</option>').join("");
    $("socialRankGame").innerHTML = gameOptions;
    $("socialChallengeGame").innerHTML = gameOptions;
    $("socialRankMetric").innerHTML = metricOptions;
    $("socialChallengeMetric").innerHTML = metricOptions;
    let rankingGame = "";

    function statsCells(progress) {
        const nuz = progress.nuzlocke;
        return '<td>' + safe(names(progress.game)) + '</td><td>' + (progress.badges ?? "—") +
            '</td><td>' + progress.captures + '</td><td>' + progress.shinies + '</td><td>' +
            (nuz ? nuz.alive + " " + renderText("vivants") + " · " + nuz.dead + " " +
                renderText("perdus") + " · " + nuz.miss + " " + renderText("ratés") : "—") + '</td>';
    }

    function renderProgress(data) {
        $("socialShareProgress").checked = data.shareProgress;
        $("socialCommunity").checked = data.community;
        const stats = data.localProgress;
        update("socialLocalProgress", stats ? '<p><b>' + safe(names(stats.game)) + '</b></p>' +
            '<p>' + stats.areas + ' ' + renderText("zones visitées") + ' · ' +
            Math.floor(stats.play / 60) + ' min · ' + stats.trainers + ' ' + renderText("combats de dresseurs") + '</p>' :
            empty("Ouvre une partie suivie pour voir ta progression.", 25));
        $("socialBadgesForm").hidden = !stats || stats.badgeMax === null;
        if (stats && stats.badgeMax !== null) {
            const field = $("socialBadgeCount");
            field.max = stats.badgeMax;
            if (document.activeElement !== field) field.value = stats.badges ?? "";
        }
        update("socialTrophies", data.trophies.length ?
            '<div class="social-trophies">' + data.trophies.filter(key => trophyLabels[key]).map(key =>
                '<span>' + uiIcon(trophyIcons[key]) + renderText(trophyLabels[key]) + '</span>').join("") + '</div>' :
            empty("Aucun trophée pour l’instant.", 132));
        const rows = [];
        if (stats) rows.push([data.nickname, stats]);
        for (const friend of data.friends) {
            if (friend.progress) rows.push([friend.nickname, friend.progress]);
        }
        const headers = ["Joueur", "Jeu", "Badges", "Captures", "Shinies", "Nuzlocke"];
        update("socialProgressCompare", rows.length ? '<table class="social-table"><thead><tr>' +
            headers.map(label => '<th scope="col">' + renderText(label) + '</th>').join("") +
            '</tr></thead><tbody>' + rows.map(([nickname, metrics]) =>
                '<tr><th scope="row">' + safe(nickname) + '</th>' + statsCells(metrics) + '</tr>').join("") +
            '</tbody></table>' : empty("Aucune progression partagée.", 132));
        update("socialRanking", data.ranking?.length ? '<ol class="social-leaders">' +
            data.ranking.map(entry => '<li>' + safe(entry.nickname) + ' · <b>' + entry.score + '</b></li>').join("") +
            '</ol>' : empty("Aucun score pour cette catégorie.", 132));
    }

    function renderChallenge(data, selected) {
        const challenge = data.challenge;
        const running = challenge && !challenge.closed;
        const participant = challenge?.entries.some(entry => entry.id === data.me);
        $("socialChallengeForm").hidden = !selected.owner || !!running;
        update("socialChallenge", !challenge ? empty("Aucun défi lancé.", 66) :
            '<p><b>' + safe(names(challenge.game)) + '</b> · ' + challenge.goal + ' ' +
            renderText(metricLabels[challenge.metric]) + ' · ' + renderText(running ? "En cours" : "Terminé") + '</p>' +
            (challenge.entries.length ? '<ol class="social-leaders">' + challenge.entries.map(entry =>
                '<li>' + safe(entry.nickname) + ' · ' + entry.score + '/' + challenge.goal +
                (entry.finished ? ' ✓' : '') + '</li>').join("") + '</ol>' : '') +
            (running && !participant ? action("Participer", "join_challenge", challenge.id) : '') +
            (running && selected.owner ? action("Terminer le défi", "close_challenge", challenge.id) : ''));
    }

    function avatarHtml(species, nickname = "") {
        return '<span class="social-avatar" aria-hidden="true">' +
            (species ? '<img src="/data/hd/' + Number(species) + '.png" alt="">' :
                safe(Array.from(nickname)[0]?.toLocaleUpperCase() || "•")) + '</span>';
    }

    function avatarOptions(data) {
        const choices = data.avatarChoices || [];
        $("socialAvatarToggle").disabled = !choices.length;
        update("socialOwnAvatar", avatarHtml(data.avatar, data.nickname));
        const none = tr("Sans avatar");
        const option = (id, label) => '<button class="bar-btn" type="button" data-social-action="avatar" data-id="' +
            id + '" title="' + safe(label) + '" aria-label="' + safe(label) + '" aria-pressed="' +
            (data.avatar === (id || null)) + '">' + avatarHtml(id, data.nickname) + '</button>';
        update("socialAvatarGrid", option(0, none) +
            choices.map(id => option(id, I18N?.names[data.names?.[id]] || data.names?.[id] || "#" + id)).join(""));
    }

    function togglePanel(button, panel, open) {
        $(panel).hidden = !open;
        $(button).setAttribute("aria-expanded", String(open));
    }

    const emojis = ["😀", "😂", "😅", "😍", "😎", "😭", "😮", "😴", "🤔", "👋", "👍", "👏",
        "❤️", "💜", "🎉", "🔥", "✨", "⭐", "⚡", "💧", "🌿", "💀", "🥚", "🏆"];
    $("socialEmojiPicker").innerHTML =
        '<button class="bar-btn" type="button" data-emoji="' + pikachuEmoji +
        '" title="Pikachu">' + pikachuImage + '</button>' + emojis.map(emoji =>
        '<button class="bar-btn" type="button" data-emoji="' + emoji +
        '" aria-label="' + renderText("Ajouter un emoji") + ' ' + emoji + '">' + emoji + '</button>').join("");
    $("socialEmojiToggle").addEventListener("click", () => {
        const picker = $("socialEmojiPicker");
        togglePanel("socialEmojiToggle", "socialEmojiPicker", picker.hidden);
        if (!picker.hidden) picker.scrollIntoView({block: "nearest"});
    });
    $("socialSettingsToggle").addEventListener("click", () =>
        togglePanel("socialSettingsToggle", "socialSettings", $("socialSettings").hidden));
    $("socialAvatarToggle").addEventListener("click", () =>
        togglePanel("socialAvatarToggle", "socialAvatarOptions", $("socialAvatarOptions").hidden));
    $("socialEmojiPicker").addEventListener("click", event => {
        const emoji = event.target.closest("[data-emoji]")?.dataset.emoji;
        if (!emoji) return;
        const field = $("socialMessage");
        const start = field.selectionStart;
        const end = field.selectionEnd;
        if (field.value.length - (end - start) + emoji.length > field.maxLength) return;
        field.setRangeText(emoji, start, end, "end");
        togglePanel("socialEmojiToggle", "socialEmojiPicker", false);
        field.focus();
    });

    function selectConversation(room, peer) {
        if (spectating && spectating.peer !== peer) closeSpectator();
        activeRoom = room;
        activePeer = peer;
        if (tradePanel?.peer !== peer) tradePanel = null;
        conversationRevision++;
        $("socialChat").hidden = true;
        $("socialMessage").value = "";
        $("socialShinyChoice").value = "";
        togglePanel("socialEmojiToggle", "socialEmojiPicker", false);
    }

    function fighting(friend) {
        return battleDirectory.battles.some(entry => entry.peer === friend.id);
    }

    function presenceOf(friend) {
        if (friend.state === "incoming") return tr("Demande reçue");
        if (friend.state === "outgoing") return tr("Demande envoyée");
        const game = friend.game ? names(friend.game) : "";
        if (fighting(friend)) return tr("En combat") + (game ? " · " + game : "");
        if (!friend.online) return tr("Hors ligne");
        return game ? tr("Joue à") + " " + game : tr("En ligne");
    }

    function coopInvitations(friend, data) {
        return coop.sessions.filter(session => session.host === friend.id &&
            (session.members ? session.members[data.me]?.joined === false : !session.joined && session.guest === data.me));
    }

    function watchable(friend) {
        const party = coop.sessions.find(session => session.id === coop.active);
        if (party && apartGame(party.game) && Object.hasOwn(party.members || {}, friend.id)) return false;
        return battleDirectory.players.some(entry => entry.peer === friend.id) || fighting(friend) ||
            (friend.state === "friend" && friend.online && !!friend.game);
    }

    function watchButton(friend) {
        if (!watchable(friend)) return "";
        return '<button class="bar-btn social-primary social-tall" type="button" data-social-action="watch" data-id="' +
            safe(friend.id) + '">' + renderText("Regarder son gameplay") + '</button>';
    }

    function button(label, command, id, primary = false) {
        return '<button class="bar-btn' + (primary ? ' social-primary' : '') + '" type="button" data-social-action="' + command +
            '" data-id="' + safe(id) + '">' + renderText(label) + '</button>';
    }

    function personAvatar(friend, size) {
        const dot = friend.state === "friend" && friend.online ?
            '<span class="social-dot' + (fighting(friend) ? ' social-dot-fight' : '') + '"></span>' : "";
        return '<span class="social-av social-av-' + size + '">' + avatarHtml(friend.avatar, friend.nickname) + dot + '</span>';
    }

    function monTile(mon) {
        return '<span class="social-mon-tile" title="' + safe(monLabel(mon)) + '"><img src="/data/hd/' + Number(mon.id) +
            '.png" alt=""></span>';
    }

    function renderHome(data) {
        const online = data.friends.filter(friend => friend.state === "friend" && friend.online);
        online.sort((a, b) => Number(fighting(b)) - Number(fighting(a)));
        update("socialHomeNow", online.map(friend => {
            const fight = fighting(friend);
            const team = friend.team?.length ? '<div class="social-now-team">' + friend.team.map(monTile).join("") + '</div>' : "";
            const actions = fight ? watchButton(friend) :
                '<div class="social-now-actions">' + (coop.available ? inviteButton(friend, button) : "") +
                button("Message", "private", friend.id) + '</div>' + watchButton(friend);
            return '<article class="social-now-card' + (fight ? ' social-fighting' : '') + '">' +
                '<div class="social-now-head">' + personAvatar(friend, 44) + '<span class="social-now-copy"><b>' + safe(friend.nickname) +
                '</b><span class="social-presence">' + safe(presenceOf(friend)) + '</span></span>' + snapHtml(friend.game) + '</div>' + team + actions + '</article>';
        }).join("") || empty("Aucun ami en ligne pour l’instant.", 143));
        const todo = [];
        const row = (icon, title, sub, yes, no) => '<div class="social-todo"><span class="social-todo-icon">' + icon +
            '</span><span class="social-todo-copy"><b>' + title + '</b><span>' + sub + '</span></span>' + yes + no + '</div>';
        for (const friend of data.friends) {
            if (friend.state === "incoming") {
                todo.push(row(avatarHtml(friend.avatar, friend.nickname), safe(friend.nickname), renderText("Veut devenir ton ami"),
                    button("Accepter", "accept_friend", friend.id, true), button("Refuser", "remove_friend", friend.id)));
            }
            for (const invitation of friend.state === "friend" ? coopInvitations(friend, data) : []) {
                const soul = isSoul(invitation);
                todo.push(row(avatarHtml(friend.avatar, friend.nickname), renderText(soul ? "Invitation Soul Link" : "Invitation coop") + ' · ' + safe(friend.nickname),
                    (soul ? "Soul Link · " : "") + renderText(coopGames[invitation.game]?.label || "Coop"),
                    button("Accepter", soul ? "coop_join_soul" : "coop_join", invitation.id, true), button("Refuser", "coop_close", invitation.id)));
            }
        }
        update("socialHomeTodoCount", todo.length ? "· " + todo.length : "");
        update("socialHomeTodo", todo.join("") || empty("Rien à traiter.", 287));
        update("socialHomeRooms", data.rooms.map((room, index) =>
            '<button class="social-room-row" type="button" data-social-action="select" data-id="' + safe(room.id) + '">' +
            '<span class="social-room-mark social-mark-' + (index % 3) + '" aria-hidden="true">' + uiIcon("balls/" + roomBall(room.id)) + '</span>' +
            '<span class="social-room-name">' + safe(room.name) + '</span></button>').join("") ||
            empty("Aucun groupe pour l’instant.", 39));
        const rows = [];
        if (data.localProgress) rows.push({name: data.nickname, avatar: data.avatar, mine: true, value: data.localProgress.captures || 0});
        for (const friend of data.friends) {
            if (friend.progress) rows.push({name: friend.nickname, avatar: friend.avatar, mine: false, value: friend.progress.captures || 0});
        }
        rows.sort((a, b) => b.value - a.value);
        const top = Math.max(1, ...rows.map(item => item.value));
        update("socialHomeRank", rows.length ? '<ol class="social-rank">' + rows.slice(0, 6).map((item, index) =>
            '<li' + (item.mine ? ' class="social-rank-me"' : '') + '><div class="social-rank-line"><span class="social-rank-pos social-pos-' + index + '">' +
            (rankBalls[index] ? '<img src="/data/ui/balls/' + rankBalls[index] + '.png" alt="' + (index + 1) + '" draggable="false">' : index + 1) + '</span>' + avatarHtml(item.avatar, item.name) + '<span class="social-rank-name">' + safe(item.name) + '</span><b>' +
            item.value + '</b></div><div class="social-rank-bar"><i style="width:' + Math.round(item.value * 100 / top) + '%"></i></div></li>').join("") +
            '</ol>' : empty("Aucune progression partagée.", 132));
        const accepted = data.friends.filter(friend => friend.state === "friend").length;
        $("socialHomeInvite").hidden = accepted >= 3;
        $("socialHomeCode").textContent = friendCode(data);
        const stats = data.localProgress;
        const myTeam = data.myTeam || [];
        if (stats || myTeam.length) {
            const game = stats?.game || data.myGame;
            const cell = (value, text) => '<span><b>' + value + '</b>' + renderText(text) + '</span>';
            update("socialHomeGame", '<article class="social-game-card"><div class="social-game-head"><b>' + safe(game ? names(game) : "") + '</b>' +
                (stats ? '<span class="social-muted">' + Math.floor((stats.play || 0) / 60) + ' min · ' + (stats.areas || 0) + ' ' +
                renderText("zones visitées") + '</span>' : '') + '</div>' +
                (myTeam.length ? '<div class="social-game-team">' + myTeam.map(mon => '<div class="social-card-mon">' + monTile(mon) +
                    '<small>' + tr("Nv.") + ' ' + Number(mon.level) + '</small></div>').join("") + '</div>' : '') +
                (stats ? '<div class="social-card-stats social-game-stats">' +
                    cell((stats.badges ?? "—") + (stats.badgeMax ? '<small>/' + Number(stats.badgeMax) + '</small>' : ''), "Badges") +
                    cell(Number(stats.captures) || 0, "Captures") + cell(Number(stats.shinies) || 0, "Shinies") +
                    cell(Number(stats.trainers) || 0, "Dresseurs battus") + '</div>' : '') + '</article>');
        } else {
            update("socialHomeGame", '<div class="social-game-empty"><img src="/data/hd/25.png" alt=""><span>' +
                renderText("Lance un jeu depuis la bibliothèque : ton équipe, tes badges et tes captures apparaîtront ici.") + '</span></div>');
        }
        const shinies = data.shinies || [];
        update("socialHomeShinyCount", shinies.length ? String(shinies.length) : "");
        update("socialHomeShinies", shinies.length ? '<div class="social-shiny-strip">' + shinies.slice(0, 12).map(item =>
            '<span class="social-shiny" title="' + safe(monLabel(item.pokemon)) + '">' + monTile(item.pokemon) + '<i>✦</i></span>').join("") + '</div>' :
            empty("Tes shinies d’équipe et tes captures shiny récentes apparaîtront ici.", 129));
        const trophies = (data.trophies || []).filter(key => trophyLabels[key]);
        update("socialHomeTrophies", '<div class="social-trophy-list">' + Object.keys(trophyLabels).map(key =>
            '<span class="social-trophy' + (trophies.includes(key) ? ' social-trophy-on' : '') + '">' + uiIcon(trophyIcons[key]) + renderText(trophyLabels[key]) + '</span>').join("") + '</div>');
        const unread = data.friends.reduce((sum, friend) => sum + (friend.state === "friend" ? Number(friend.unread) || 0 : 0), 0);
        $("socialNavUnread").hidden = !unread;
        $("socialNavUnread").textContent = unread ? String(unread) : "";
    }

    let hostTarget = null;

    function hostedParty() {
        return hostTarget && coop.sessions.find(session => session.id === hostTarget && session.host === current?.me);
    }

    function partyPlayers(session) {
        if (!session) return [];
        if (session.members) return Object.entries(session.members).filter(([id]) => id !== current.me)
            .map(([id, member]) => ({id, nickname: member.nickname, joined: !!member.joined}));
        const other = session.host === current.me ? session.guest : session.host;
        const friend = current.friends.find(row => row.id === other);
        return other ? [{id: other, nickname: friend?.nickname || other, joined: !!session.joined}] : [];
    }

    function renderHostCard() {
        $("socialHostCard").hidden = !coop.available;
        if (!coop.available) return;
        const rows = parties();
        const running = coop.sessions.find(session => session.id === coop.active) || rows[0];
        $("socialCoopCollide").parentElement.hidden = apartGame(running?.game || preferredCoopGame());
        const single = rows.length === 1 && rows[0].host === current.me;
        $("socialHostTitle").textContent = tr(!rows.length ? "Héberger une partie" : !single ? "Tes parties" :
            isSoul(rows[0]) ? "Ta partie Soul Link" : "Ta partie coop");
        $("socialHostText").textContent = tr(rows.length ? "Lance celle que tu veux : les autres sont gardées." : "Invite jusqu’à 3 amis dans ta partie.");
        $("socialHostOpen").textContent = tr(rows.length ? "Nouvelle partie" : "Héberger une partie");
        update("socialHostParty", rows.map(partyRow).join(""));
    }

    function partyRow(party) {
        const players = partyPlayers(party);
        const host = party.host === current.me;
        const rom = partyRom(party);
        const chips = players.map(player => '<span class="social-host-chip' + (player.joined ? ' social-host-in' : '') + '">' +
            safe(player.nickname) + ' · ' + renderText(player.id === party.host ? "hôte" : player.joined ? "a rejoint" : "invité") +
            (host ? '<button class="social-host-kick" type="button" data-social-action="coop_kick" data-id="' + safe(party.id + ":" + player.id) +
            '" title="' + safe(tr("Retirer de la partie")) + '" aria-label="' + safe(tr("Retirer de la partie") + " : " + player.nickname) +
            '">×</button>' : "") + '</span>').join("");
        return '<article class="social-host-row" data-session="' + safe(party.id) + '"><div class="social-host-line"><b>' + safe(partyLabel(party)) + '</b>' +
            '<span class="social-muted">' + (players.length + 1) + '/4</span>' + chips + '</div>' +
            '<div class="social-host-line"><span class="social-muted social-host-file">' + (rom ? safe(rom.split(/[\\/]/).pop()) : renderText("Aucune ROM choisie")) +
            '</span>' + action("Choisir ma ROM", "coop_pick", party.id) + '</div>' +
            (savesTogether(party.game, rom, party.id) ? '<p class="social-muted">' + renderText(savesNote(party.game)) + '</p>' : "") +
            '<div class="social-host-line">' + (coop.active === party.id ? '<span class="social-pill social-pill-on"><i></i>' + renderText("En cours") + '</span>' :
                action(launchLabel(party), "coop_launch", party.id)) +
            (host && players.length < 3 ? action("Inviter des amis", "coop_add", party.id) : "") +
            action(host ? "Fermer la session" : "Quitter la partie", "coop_close", party.id) + '</div></article>';
    }

    function coopInviteHtml(msg, data) {
        const mine = msg.sender === data.me;
        const latest = [...(data.messages || [])].reverse().find(entry => entry.sender === msg.sender && entry.body === msg.body);
        const wanted = String(msg.body).startsWith(soulTag);
        const hosted = mine || latest !== msg ? [] : coop.sessions.filter(entry => entry.host === msg.sender &&
            (entry.members ? Object.hasOwn(entry.members, data.me) : entry.guest === data.me) &&
            (entry.soulPlanned === undefined || !!entry.soulPlanned === wanted));
        const session = hosted.find(entry => String(msg.body).endsWith(tr(coopGames[entry.game]?.label || "Coop"))) || hosted[0];
        const pending = session && (session.members ? !session.members[data.me]?.joined : !session.joined);
        const soul = String(msg.body).startsWith(soulTag) || isSoul(session);
        const label = (soul ? "Soul Link · " : "") + (session ? tr(coopGames[session.game]?.label || "Coop") : String(msg.body).slice((soul ? soulTag + "Soul Link · " : coopInviteTag).length));
        const state = mine ? renderText("Invitation envoyée") : !session ? renderText("Invitation terminée") :
            pending ? button("Accepter", soul ? "coop_join_soul" : "coop_join", session.id, true) + button("Refuser", "coop_close", session.id) :
            button(coop.gameOpen ? launchLabel(session) : "Rejoindre la partie", "coop_launch", session.id, true);
        return '<div class="social-coop-invite"><span class="social-coop-invite-icon">' + (snapHtml(session?.game || "POKEMON W2") || uiIcon("balls/poke_ball")) + '</span><span class="social-coop-invite-copy"><span class="social-label">' +
            renderText(soul ? "Invitation Soul Link" : "Invitation coop") + '</span><b>' + safe(label) + '</b></span><span class="social-coop-invite-actions">' + state + '</span></div>';
    }

    let hostSelection = new Set();

    function renderHostDialog() {
        const party = hostedParty();
        if (hostTarget && !party) return $("socialHostDialog").close();
        const taken = new Set(partyPlayers(party).map(player => player.id));
        const room = 3 - taken.size;
        const game = party?.game || preferredCoopGame();
        const apart = soulOnly(game);
        const mode = apart ? "soul" : hostMode;
        $("socialHostMode").hidden = !!party;
        $("socialHostRules").hidden = !!party || mode !== "soul";
        $("socialHostApart").hidden = !apartGame(game);
        $("socialHostApart").textContent = tr(apartNote(game));
        for (const radio of document.querySelectorAll('[name="socialHostMode"]')) {
            radio.checked = radio.value === mode;
            radio.disabled = apart && radio.value !== "soul";
        }
        const rom = party ? partyRom(party) : localStorage.getItem(coopGames[game].romKey);
        $("socialHostShared").hidden = !!party || !savesTogether(game, rom);
        $("socialHostShared").textContent = tr(savesNote(game));
        for (const id of [...hostSelection]) if (taken.has(id)) hostSelection.delete(id);
        update("socialHostRom", snapHtml(game, "social-host-snap") + '<span class="social-host-game">' + renderText(coopGames[game].label) + '</span><span class="social-muted">' +
            (rom ? safe(rom.split(/[\\/]/).pop()) : renderText("Aucune ROM choisie")) + '</span>' +
            (party ? "" : '<button class="bar-btn" type="button" data-host-rom>' + renderText(rom ? "Changer" : "Choisir ma ROM") + '</button>'));
        const friends = current.friends.filter(friend => friend.state === "friend")
            .sort((a, b) => Number(b.online) - Number(a.online) || a.nickname.localeCompare(b.nickname));
        update("socialHostFriends", friends.map(friend => {
            const inParty = taken.has(friend.id);
            const checked = inParty || hostSelection.has(friend.id);
            const full = !checked && hostSelection.size >= room;
            return '<label class="social-host-friend' + (checked ? ' social-host-on' : '') + '">' +
                '<input type="checkbox" value="' + safe(friend.id) + '"' + (checked ? ' checked' : '') + (inParty || full ? ' disabled' : '') + '>' +
                personAvatar(friend, 36) + '<span class="social-person-copy"><b>' + safe(friend.nickname) + '</b><span>' +
                safe(inParty ? tr("Déjà dans ta partie") : presenceOf(friend)) + '</span></span><span class="social-host-check" aria-hidden="true"></span></label>';
        }).join("") || empty("Ajoute d’abord des amis avec leur code.", 175));
        $("socialHostCount").textContent = hostSelection.size + "/" + Math.max(room, 0);
        const count = hostSelection.size;
        $("socialHostSend").disabled = !count;
        $("socialHostSend").textContent = count ? tr("Envoyer les invitations") + " (" + count + ")" : tr("Envoyer les invitations");
    }

    function openHostDialog(party = null, friend = null) {
        hostTarget = party;
        hostSelection = new Set(friend ? [friend] : []);
        hostMode = "coop";
        for (const box of document.querySelectorAll('[name="socialHostRule"]')) box.checked = false;
        $("socialHostStatus").textContent = "";
        $("socialHostDialog").showModal();
        renderHostDialog();
    }

    function runInHostDialog(task, refresh = true) {
        $("socialHostStatus").textContent = "";
        return run(async () => {
            try {
                await task();
            } catch (error) {
                $("socialHostStatus").textContent = (error.lead ? tr(error.lead) + " " : "") + tr(errors[error.message] || errors.unavailable);
                throw error;
            }
        }, refresh);
    }

    async function sendHostInvites() {
        if (!$("socialHostDialog").open) return;
        let party = hostedParty();
        let game = party?.game || preferredCoopGame();
        let rom = localStorage.getItem(coopGames[game].romKey);
        if (!party && !rom) {
            const choice = await chooseCoopRom();
            if (!choice) return;
            ({rom, game} = choice);
        }
        const peers = [...hostSelection];
        const soul = party ? isSoul(party) : soulOnly(game) || hostMode === "soul";
        if (!party) {
            try {
                party = await createParty(rom, peers[0], game, soul);
                coop.sessions.unshift(party);
                hostTarget = party.id;
            } catch (error) {
                if (soul) error.lead = "La partie Soul Link n'a pas pu être créée.";
                throw error;
            }
            if (soul) {
                const rules = Object.fromEntries([...document.querySelectorAll('[name="socialHostRule"]')].map(box => [box.value, box.checked]));
                if (Object.values(rules).some(Boolean)) await api("coop_soul_rules", {session: party.id, rules}).catch(() => {});
            }
        } else {
            await coopApi("invite", {session: party.id, peer: peers[0]});
        }
        for (const peer of peers.slice(1)) await coopApi("invite", {session: party.id, peer});
        const body = (soul ? soulTag + "Soul Link · " : coopInviteTag) + tr(coopGames[game].label);
        for (const peer of peers) await api("send_dm", {peer, body, nonce: crypto.randomUUID()});
        $("socialHostDialog").close();
        status(peers.length > 1 ? "Invitations envoyées." : "Invitation envoyée.");
    }

    function renderFriendList(data) {
        const label = (text, count) => '<span class="social-label">' + uiIcon("balls/" + (text === "Hors ligne" ? "premier_ball" : text === "En ligne" ? "poke_ball" : "timer_ball")) + renderText(text) + (count === undefined ? "" : " · " + count) + '</span>';
        const incoming = data.friends.filter(friend => friend.state === "incoming");
        const outgoing = data.friends.filter(friend => friend.state === "outgoing");
        const online = data.friends.filter(friend => friend.state === "friend" && friend.online);
        const offline = data.friends.filter(friend => friend.state === "friend" && !friend.online);
        const person = friend => '<button class="social-person-row" type="button" data-social-action="private" data-id="' + safe(friend.id) +
            '" aria-pressed="' + (friend.id === activePeer) + '">' + personAvatar(friend, 36) +
            '<span class="social-person-copy"><b>' + safe(friend.nickname) + '</b><span>' + safe(presenceOf(friend)) + '</span></span>' +
            (friend.unread ? '<span class="social-badge">' + Number(friend.unread) + '</span>' : "") + '</button>';
        let html = "";
        if (incoming.length) {
            html += '<div class="social-list-group">' + label(incoming.length > 1 ? "Demandes reçues" : "Demande reçue") + incoming.map(friend =>
                '<div class="social-request">' + personAvatar(friend, 36) + '<b>' + safe(friend.nickname) + '</b>' +
                button("Accepter", "accept_friend", friend.id, true) + button("Refuser", "remove_friend", friend.id) + '</div>').join("") + '</div>';
        }
        if (outgoing.length) {
            html += '<div class="social-list-group">' + label("Demande envoyée") + outgoing.map(friend =>
                '<div class="social-request social-request-out">' + personAvatar(friend, 36) + '<b>' + safe(friend.nickname) + '</b>' +
                button("Annuler", "remove_friend", friend.id) + '</div>').join("") + '</div>';
        }
        html += '<div class="social-list-group">' + label("En ligne", online.length) + online.map(person).join("") + '</div>';
        if (offline.length) html += '<div class="social-list-group social-offline">' + label("Hors ligne", offline.length) + offline.map(person).join("") + '</div>';
        update("socialFriends", data.friends.length ? html : empty("Ajoute un ami avec son code.", 175));
        update("socialRooms", data.rooms.map((room, index) =>
            '<button class="social-room-row" type="button" aria-pressed="' + (room.id === activeRoom) +
            '" data-social-action="select" data-id="' + safe(room.id) + '"><span class="social-room-mark social-mark-' + (index % 3) +
            '" aria-hidden="true">' + uiIcon("balls/" + roomBall(room.id)) + '</span><span class="social-room-name">' + safe(room.name) + '</span></button>'
        ).join("") || empty("Aucun groupe pour l’instant.", 39));
    }

    function renderFriendCard(peer) {
        const card = $("socialFriendCard");
        card.hidden = !peer;
        $("socialMainView").classList.toggle("social-has-card", !!peer);
        if (!peer) return;
        const fight = fighting(peer);
        const pill = '<span class="social-pill' + (fight ? ' social-pill-fight' : peer.online ? ' social-pill-on' : '') + '"><i></i>' +
            safe(presenceOf(peer)) + '</span>';
        const pair = [coopCard.invite, watchButton(peer)].filter(Boolean);
        const team = peer.team?.length ? '<div class="social-card-section"><span class="social-label">' + renderText("Équipe") +
            '</span><div class="social-card-team">' + peer.team.map(mon => {
                const name = current.names?.[mon.id];
                return '<div class="social-card-mon">' + monTile(mon) + '<span>' + safe(name ? (I18N?.names[name] || tr(name)) : "#" + mon.id) +
                    '</span><small>' + tr("Nv.") + ' ' + Number(mon.level) + '</small></div>';
            }).join("") + '</div></div>' : "";
        const progress = peer.progress;
        const stats = progress ? '<div class="social-card-section"><span class="social-label">' + safe(names(progress.game)) +
            '</span><div class="social-card-stats">' +
            '<span><b>' + (progress.badges ?? "—") + '</b>' + renderText("Badges") + '</span>' +
            '<span><b>' + Number(progress.captures) + '</b>' + renderText("Captures") + '</span>' +
            '<span><b>' + Number(progress.shinies) + '</b>' + renderText("Shinies") + '</span></div></div>' : "";
        const scene = sceneBgs[[...peer.id].reduce((sum, ch) => sum + ch.charCodeAt(0), 0) % sceneBgs.length];
        update("socialFriendCardBody", '<div class="social-card-head"><div class="social-card-scene" style="background-image:url(/data/ui/hist/bg_' + scene + '.png)">' +
            personAvatar(peer, 72) + snapHtml(progress?.game || peer.game, "social-card-snap") + '</div>' +
            '<b>' + safe(peer.nickname) + '</b>' + pill + '</div>' +
            (pair.length ? '<div class="social-card-pair">' + pair.join("") + '</div>' : "") + team + stats);
        update("socialFriendCardFooter", button("Signaler", "report", peer.id) + button("Bloquer", "block", peer.id) +
            button("Retirer", "remove_friend", peer.id));
    }

    function renderPartyCard() {
        const session = tradePanel?.peer === activePeer ? coop.sessions.find(row => row.id === tradePanel.session) : null;
        const member = session?.members?.[activePeer];
        if (!member?.joined) return renderFriendCard(null);
        $("socialFriendCard").hidden = false;
        $("socialMainView").classList.add("social-has-card");
        update("socialFriendCardBody", '<div class="social-card-head"><b>' + safe(member.nickname || "") + '</b></div>');
        update("socialFriendCardFooter", button("Bloquer", "block", activePeer));
    }

    function render() {
        const data = current;
        $("socialSetup").hidden = true;
        $("socialContent").hidden = false;
        $("socialOwnCode").textContent = friendCode(data);
        $("socialCopyCode").hidden = false;
        $("socialNickDisplay").textContent = data.nickname;
        avatarOptions(data);
        $("socialCoopCapField").hidden = !coop.available;
        $("socialCoopNameColorField").hidden = !coop.available;
        const color = data.nameColor || "#f6f5f0";
        const picker = $("socialCoopNameColor");
        if (picker.value !== color && document.activeElement !== picker) picker.value = color;
        const cap = Number(data.coopCap) || 0;
        $("socialCoopCap").value = String(cap);
        $("socialCoopCapColor").style.backgroundColor = coopCapColors[cap];
        $("socialShareTeam").checked = data.share;
        update("socialBlocked", (data.blocked || []).map(item =>
            '<div class="social-line"><span>' + safe(item.nickname) + '</span>' + action("Débloquer", "unblock", item.id) + '</div>'
        ).join("") || '<p class="social-muted">' + renderText("Aucun joueur bloqué.") + '</p>');
        if (!$("socialProgressView").hidden) renderProgress(data);
        renderHome(data);
        renderHostCard();
        if ($("socialHostDialog").open) renderHostDialog();
        renderFriendList(data);
        const selected = data.rooms.find(room => room.id === activeRoom);
        const peer = data.friends.find(friend => friend.id === activePeer && friend.state === "friend");
        const hasConversation = !!(peer || selected);
        $("socialChat").hidden = !hasConversation;
        $("socialGroupHint").hidden = hasConversation;
        renderCoop(peer);
        if (peer?.state === "friend") renderFriendCard(peer);
        else renderPartyCard();
        renderSoulLink();
        if (!hasConversation) return;

        $("socialRoomTitle").textContent = peer ? peer.nickname : selected.name;
        $("socialPrivateHint").hidden = !peer;
        $("socialChatAvatar").hidden = !peer;
        if (peer) update("socialChatAvatar", avatarHtml(peer.avatar, peer.nickname));
        $("socialChallengeBox").hidden = !selected;
        $("socialShinyToggle").hidden = !selected;
        $("socialShinyForm").hidden = !selected || $("socialShinyToggle").getAttribute("aria-expanded") !== "true";
        $("socialMessages").classList.toggle("social-dm", !!peer);
        $("socialMessage").placeholder = peer ? tr("Écris à") + " " + peer.nickname + "…" : tr("Ton message");
        $("socialLeaveRoom").hidden = !selected;
        if (selected) renderChallenge(data, selected);
        $("socialInviteLine").hidden = !selected?.invite;
        $("socialInviteCode").textContent = selected?.invite || "";
        const messages = $("socialMessages");
        const atEnd = messages.scrollHeight - messages.scrollTop - messages.clientHeight < 42;
        const thread = activePeer ? "peer:" + activePeer : "room:" + activeRoom;
        const changedRoom = messages.dataset.thread !== thread;
        messages.dataset.thread = thread;
        const fmt = new Intl.DateTimeFormat(PKLAB_LANG, {hour: "2-digit", minute: "2-digit"});
        update("socialMessages", data.messages.map(msg =>
            '<article class="social-message' + (msg.sender && msg.sender === data.me ? ' social-mine' : '') + '">' + avatarHtml(msg.avatar, msg.nickname) +
            '<div class="social-message-card"><div class="social-message-meta"><b>' + safe(msg.nickname) +
            '</b><time>' + fmt.format(msg.at * 1000) + '</time>' +
            (msg.sender && msg.sender !== data.me && !activePeer ? '<button class="social-report" type="button" data-social-action="report_room" data-id="' +
                safe(msg.sender) + '" title="' + safe(tr("Signaler")) + '">⚑</button>' : '') + '</div><div>' +
            (msg.shiny ? monHtml(msg.shiny, true) : [coopInviteTag, soulTag].some(tag => String(msg.body ?? "").startsWith(tag)) ? coopInviteHtml(msg, data) : messageHtml(msg.body)) +
            '</div></div></article>'
        ).join("") || empty("Envoie le premier message.", 441));
        if (atEnd || changedRoom) messages.scrollTop = messages.scrollHeight;
        const choices = $("socialShinyChoice");
        const value = choices.value;
        update("socialShinyChoice", '<option value="">' + renderText("Choisir un shiny") + '</option>' +
            data.shinies.map(item => '<option value="' + safe(item.key) + '">' + safe(monLabel(item.pokemon)) +
                ' · ' + renderText(item.source === "catch" ? "Capture" : "Équipe") + '</option>').join(""));
        if (Array.from(choices.options).some(option => option.value === value)) choices.value = value;
        $("socialShinyButton").disabled = !choices.value;
    }

    async function sync() {
        const revision = conversationRevision;
        const compare = dialog.open && !$("socialProgressView").hidden;
        const viewChat = dialog.open && !compare && !document.hidden;
        const shared = compare || (dialog.open && (!$("socialHomeView").hidden || !!activePeer));
        const request = {room: viewChat ? activeRoom : null, peer: viewChat ? activePeer : null, compare: shared,
            rankGame: compare ? $("socialRankGame").value : null, rankMetric: $("socialRankMetric").value};
        let data = await api("sync", request);
        if (revision !== conversationRevision) return;
        ready = data.ready;
        if (!ready) {
            $("socialSetup").hidden = false;
            return;
        }
        if (viewChat && activePeer && data.peer !== activePeer && tradePanel?.peer !== activePeer) selectConversation(null, null);
        if (viewChat && !activePeer && !data.rooms.some(room => room.id === activeRoom)) {
            activeRoom = $("socialMainView").dataset.list === "groups" ? data.rooms[0]?.id || null : null;
            const currentRevision = conversationRevision;
            if (activeRoom) data = await api("sync", {...request, room: activeRoom, peer: null});
            if (currentRevision !== conversationRevision) return;
        }
        const unreadUp = data.friends.some(friend => (Number(friend.unread) || 0) > (notified.unread[friend.id] || 0));
        if (dialog.open || unreadUp || Date.now() - inviteSeen.fetched > 12000) {
            const nextCoop = await coopApi("list").catch(() => null);
            if (revision !== conversationRevision) return;
            if (nextCoop) {
                coop = nextCoop;
                inviteSeen.fetched = Date.now();
                notifyInvites(data);
            } else if (dialog.open) {
                coop = {sessions: []};
            }
        }
        current = data;
        notifyNews(data);
        if (dialog.open && tradePanel?.peer === activePeer && tradePanel) {
            await refreshTrade();
            if (revision !== conversationRevision) return;
        }
        renderTrade();
        showFriendsOnline(data.friends);
        if (dialog.open && (!activePeer || viewChat || compare)) render();
    }

    async function run(task, refresh = true, pulse = false) {
        if (busy) {
            if (pulse) return;
            try { await busy; } catch (_) {}
            return run(task, refresh, pulse);
        }
        let finish;
        busy = new Promise(resolve => { finish = resolve; });
        try {
            if (!pulse) status("");
            await task();
            if (refresh) await sync();
            if (!connected) status("");
            connected = true;
        } catch (error) {
            if (!pulse || connected || !$("socialStatus").textContent) {
                status(errors[error.message] || errors.unavailable, true);
            }
            if (pulse) {
                connected = false;
                showFriendsOnline();
            }
        } finally {
            busy = false;
            finish();
        }
    }

    function setGameLayout(layout) {
        const body = JSON.stringify(layout);
        if (body === lastGameLayout) return;
        lastGameLayout = body;
        embedUpdate = embedUpdate.then(() => {
            if (body !== lastGameLayout) return;
            return fetch("/api/social-game-layout", {
                method: "POST", headers: {"Content-Type": "application/json"},
                body, keepalive: true,
            });
        }).catch(() => {});
    }

    function syncGameLayout() {
        if (opener !== $("socialPlay") || !dialog.open || document.body.classList.contains("no-embed")) return;
        if (spectating) {
            setGameLayout({spectating: true});
            return;
        }
        setGameLayout({
            drawer: dialog.offsetWidth / document.documentElement.clientWidth,
            compact: compactGameLayout.matches,
        });
    }

    window.addEventListener("resize", syncGameLayout);
    window.addEventListener("pagehide", () => {
        if (opener === $("socialPlay") && lastGameLayout) {
            lastGameLayout = null;
            navigator.sendBeacon("/api/social-game-layout", new Blob(["{}"], {type: "application/json"}));
        }
    });

    function startPolling() {
        if (!pollTimer) pollTimer = setInterval(() => {
            if (ready) run(sync, false, true);
        }, 4000);
    }

    setInterval(() => {
        if (!dialog.open || document.hidden || !tradePanel?.trade || tradePanel.peer !== activePeer) return;
        if (["done", "cancelled"].includes(tradePanel.trade.phase)) return;
        run(async () => {
            await refreshTrade();
            renderTrade();
        }, false, true);
    }, 750);

    function open(event) {
        if (opener || dialog.open) return;
        opener = event.currentTarget;
        opener.setAttribute("aria-expanded", "true");
        const inGame = opener === $("socialPlay") && !document.body.classList.contains("no-embed");
        document.body.classList.toggle("social-game-live", inGame);
        dialog.showModal();
        refreshBattleDirectory();
        syncGameLayout();
        if ($("socialContent").hidden && $("socialSetup").hidden) {
            status("Connexion au service Amis…");
            run(async () => {
                status("Connexion au service Amis…");
                await sync();
                status("");
            }, false);
        } else {
            run(sync, false);
        }
    }

    function closeDrawer() {
        if (!dialog.open || dialog.classList.contains("social-drawer-closing")) return;
        dialog.classList.add("social-drawer-closing");
        const animation = dialog.getAnimations().find(item => item.animationName === "social-drawer-out");
        const finish = () => {
            if (!dialog.open || !dialog.classList.contains("social-drawer-closing")) return;
            dialog.close();
            finishClose();
        };
        if (animation) animation.finished.then(finish, finish);
        else finish();
    }

    $("socialPlay").addEventListener("click", open);
    let talkTurn = 0;
    setInterval(async () => {
        if (talkBusy || document.hidden || !libraryScreen.hidden || dialog.open || !ready) return;
        if (!coop.active && talkTurn++ % 3) return;
        talkBusy = true;
        try {
            const {peer, watch, nickname} = await coopApi("talk");
            const friend = current?.friends.find(row => row.id === peer);
            const party = peer && !watch && coop.sessions.find(row =>
                row.id === coop.active && (row.members ? row.members[peer]?.joined : row.joined));
            if (peer && !dialog.open && (watch || party || friend?.state === "friend")) {
                if (party && ($("socialMainView").hidden || $("socialMainView").dataset.list !== "friends")) showView("friends");
                selectConversation(null, friend?.state === "friend" || party ? peer : null);
                if (party) tradePanel = {session: party.id, peer, trade: null, inventory: null};
                $("socialPlay").click();
                if (watch && dialog.open) startSpectator(watch, peer, nickname);
            }
        } catch (_) {
        } finally {
            talkBusy = false;
        }
    }, 350);
    $("socialLibrary").addEventListener("click", open);
    $("socialClose").addEventListener("click", closeDrawer);
    dialog.addEventListener("cancel", event => {
        event.preventDefault();
        closeDrawer();
    });
    dialog.addEventListener("click", event => {
        if (event.target !== dialog) return;
        const bounds = dialog.getBoundingClientRect();
        if (event.clientX < bounds.left || event.clientX >= bounds.right ||
            event.clientY < bounds.top || event.clientY >= bounds.bottom) closeDrawer();
    });
    function finishClose() {
        closeSpectator();
        dialog.classList.remove("social-drawer-closing");
        const trigger = opener;
        opener = null;
        if (trigger === $("socialPlay") && document.body.classList.contains("social-game-live")) {
            document.body.classList.remove("social-game-live");
            setGameLayout({});
        }
        trigger?.setAttribute("aria-expanded", "false");
        trigger?.focus();
    }

    dialog.addEventListener("close", () => {
        if (!dialog.open) finishClose();
    });
    $("socialSetup").addEventListener("submit", event => {
        event.preventDefault();
        run(async () => {
            await api("setup", {nickname: $("socialNickname").value});
            ready = true;
            startPolling();
        });
    });
    $("socialShareTeam").addEventListener("change", event => {
        const share = event.target.checked;
        run(async () => {
            await api("share_team", {share, room: activeRoom});
        });
    });
    function showView(view) {
        conversationRevision++;
        const show = view === "progress";
        const list = view === "friends" || view === "groups";
        $("socialHomeView").hidden = view !== "home";
        $("socialMainView").hidden = !list;
        if (list) $("socialMainView").dataset.list = view;
        $("socialProgressView").hidden = !show;
        $("socialHomeTab").setAttribute("aria-pressed", String(view === "home"));
        $("socialMainTab").setAttribute("aria-pressed", String(view === "friends"));
        $("socialGroupsTab").setAttribute("aria-pressed", String(view === "groups"));
        $("socialProgressTab").setAttribute("aria-pressed", String(show));
        if (show && !rankingGame) {
            rankingGame = current?.localProgress?.game || $("socialRankGame").value;
            $("socialRankGame").value = rankingGame;
        }
        run(sync, false);
    }

    $("socialHomeTab").addEventListener("click", () => showView("home"));
    $("socialMainTab").addEventListener("click", () => {
        if (!$("socialMainView").hidden && $("socialMainView").dataset.list === "friends" && activePeer) {
            selectConversation(null, null);
            run(sync, false);
            return;
        }
        if (activeRoom) selectConversation(null, null);
        showView("friends");
    });
    $("socialGroupsTab").addEventListener("click", () => {
        if (activePeer) selectConversation(null, null);
        showView("groups");
    });
    $("socialHostOpen").addEventListener("click", () => openHostDialog());
    const collideBox = $("socialCoopCollide");
    if (collideBox) {
        coopApi("collision").then(result => { collideBox.checked = !!result.collision; }).catch(() => {});
        collideBox.addEventListener("change", () => {
            const wanted = collideBox.checked;
            coopApi("collision", {enabled: wanted}).then(result => { collideBox.checked = !!result.collision; })
                .catch(() => { collideBox.checked = !wanted; });
        });
    }
    $("socialHostClose").addEventListener("click", () => $("socialHostDialog").close());
    $("socialHostCancel").addEventListener("click", () => $("socialHostDialog").close());
    $("socialHostMode").addEventListener("change", event => {
        if (event.target.name !== "socialHostMode") return;
        hostMode = event.target.value;
        renderHostDialog();
    });
    $("socialHostFriends").addEventListener("change", event => {
        const box = event.target.closest("input[type=checkbox]");
        if (!box) return;
        if (box.checked) hostSelection.add(box.value);
        else hostSelection.delete(box.value);
        renderHostDialog();
    });
    $("socialHostRom").addEventListener("click", event => {
        if (!event.target.closest("[data-host-rom]")) return;
        runInHostDialog(async () => {
            await chooseCoopRom();
            renderHostDialog();
        }, false);
    });
    $("socialHostForm").addEventListener("submit", event => {
        event.preventDefault();
        if (!hostSelection.size) return;
        runInHostDialog(sendHostInvites);
    });
    $("socialHomeCreate").addEventListener("click", () => {
        showView("groups");
        $("socialRoomName").focus();
    });
    $("socialShinyToggle").addEventListener("click", event => {
        const open = event.currentTarget.getAttribute("aria-expanded") !== "true";
        event.currentTarget.setAttribute("aria-expanded", String(open));
        $("socialShinyForm").hidden = !open;
        if (open) $("socialShinyChoice").focus();
    });
    $("socialProgressTab").addEventListener("click", () => showView("progress"));
    $("socialShareProgress").addEventListener("change", saveProgressSettings);
    $("socialCommunity").addEventListener("change", saveProgressSettings);

    function saveProgressSettings() {
        const shareProgress = $("socialShareProgress").checked;
        const community = $("socialCommunity").checked;
        run(() => api("progress_settings", {shareProgress, community, room: activeRoom}));
    }

    for (const id of ["socialRankGame", "socialRankMetric"]) {
        $(id).addEventListener("change", () => {
            rankingGame = $("socialRankGame").value;
            run(sync, false);
        });
    }
    $("socialBadgesForm").addEventListener("submit", event => {
        event.preventDefault();
        const count = $("socialBadgeCount").valueAsNumber;
        run(() => api("set_badges", {count, room: activeRoom}));
    });
    $("socialChallengeBox").addEventListener("toggle", () => {
        if ($("socialChallengeBox").open && current?.localProgress?.game) {
            $("socialChallengeGame").value = current.localProgress.game;
        }
    });
    $("socialChallengeForm").addEventListener("submit", event => {
        event.preventDefault();
        const room = activeRoom;
        const game = $("socialChallengeGame").value;
        const metric = $("socialChallengeMetric").value;
        const goal = $("socialChallengeGoal").valueAsNumber;
        run(() => api("create_challenge", {room, game, metric, goal}));
    });

    function bindForm(form, input, command, key) {
        $(form).addEventListener("submit", event => {
            event.preventDefault();
            const field = $(input);
            const value = field.value;
            const room = activeRoom;
            const peer = activePeer;
            const revision = conversationRevision;
            const actionName = command === "send" && peer ? "send_dm" : command;
            run(async () => {
                const result = await api(actionName, {[key]: value, room, peer, nonce: crypto.randomUUID()});
                if (result.room) selectConversation(result.room, null);
                if (field.value === value && (command !== "send" || revision === conversationRevision)) field.value = "";
            });
        });
    }
    bindForm("socialFriendForm", "socialFriendCode", "add_friend", "code");
    bindForm("socialHomeAddForm", "socialHomeAddCode", "add_friend", "code");
    bindForm("socialCreateForm", "socialRoomName", "create_room", "name");
    bindForm("socialJoinForm", "socialJoinCode", "join_room", "code");
    bindForm("socialMessageForm", "socialMessage", "send", "body");
    bindForm("socialShinyForm", "socialShinyChoice", "share_shiny", "key");
    $("socialCoopNameColor").addEventListener("change", event => {
        const color = event.target.value;
        run(() => api("coop_name_color", {color}));
    });
    $("socialCoopCap").addEventListener("change", event => {
        const cap = Number(event.target.value);
        run(async () => {
            await api("coop_cap", {cap});
        });
    });
    $("socialShinyChoice").addEventListener("change", event => {
        $("socialShinyButton").disabled = !event.target.value;
    });
    dialog.addEventListener("click", event => {
        for (const menu of dialog.querySelectorAll(".social-more[open]")) {
            if (!menu.contains(event.target) || event.target.closest(".social-more-menu [data-social-action]")) menu.open = false;
        }
        const btn = event.target.closest("[data-social-action]");
        if (!btn) return;
        const command = btn.dataset.socialAction;
        const id = btn.dataset.id;
        if (command === "watch") {
            chooseBattle(id);
        } else if (command === "select" || command === "private") {
            const room = command === "select" ? id : null;
            const peer = command === "private" ? id : null;
            const want = command === "select" ? "groups" : "friends";
            if ($("socialMainView").hidden || $("socialMainView").dataset.list !== want) showView(want);
            if (room === activeRoom && peer === activePeer) return;
            selectConversation(room, peer);
            run(sync, false);
        } else if (command === "soul_pick") {
            soulPick = id;
            renderSoulLink();
        } else if (command === "coop_new") {
            openHostDialog(null, id);
        } else if (command === "coop_add") {
            openHostDialog(id);
        } else if (command === "soul_rule") {
            const session = soulCandidate();
            const steer = session && (session.host === current?.me || (session.hostAway && session.members?.[current?.me]?.joined));
            if (!steer || !soulRuleKeys.includes(id)) return;
            const rules = soulLink?.session === session.id && soulLink.state.rules || session.soulRules || {};
            run(async () => {
                const result = await api("coop_soul_rules", {session: session.id, rules: {[id]: !rules[id]}});
                session.soulRules = result.session?.soulRules || {...rules, [id]: !rules[id]};
                if (soulLink?.session === session.id) soulLink.state = {...soulLink.state, rules: session.soulRules};
                renderSoulLink();
            }, false);
        } else if (command === "soul_report_copy" || command === "soul_report_send") {
            const session = soulCandidate();
            const text = session ? soulReport(session) : "";
            if (!text) return;
            run(async () => {
                if (command === "soul_report_copy") {
                    await navigator.clipboard.writeText(text);
                    status("Bilan copié.");
                    return;
                }
                const peers = Object.keys(session.members || {}).filter(peer => peer !== current?.me);
                for (const peer of peers) await api("send_dm", {peer, body: text, nonce: crypto.randomUUID()});
                status("Bilan envoyé.");
            }, false);
        } else if (command === "soul_add") {
            const label = ($("socialSoulAddName")?.value || "").trim();
            const identity = $("socialSoulAddMon")?.value || "";
            if (!label || !identity) return status("Donne un nom de zone et choisis un Pokémon.");
            const used = new Set((soulLink?.state?.pairs || []).map(pair => pair.area));
            let area = "";
            for (let tries = 0; tries < 50 && (!area || used.has(area)); tries++) area = "m" + (1 + Math.floor(Math.random() * 9999));
            run(() => refreshSoulLink("soul_fix", undefined, {area, label, kind: "mon", identity}));
        } else if (command === "soul_grave_alive" || command === "soul_grave_bury") {
            const pair = (soulLink?.state?.pairs || []).find(row => row.area === id);
            if (!pair) return;
            const kind = command === "soul_grave_alive" ? "alive" : "bury";
            run(() => refreshSoulLink("soul_fix", undefined, {area: pair.area, label: pair.label, kind}));
        } else if (command.startsWith("soul_")) {
            const starter = command === "soul_starter" ? $("socialSoulStarter")?.value : undefined;
            if (command === "soul_starter" && !starter) return;
            run(() => refreshSoulLink(command, starter));
        } else if (command === "coop_trade" || command.startsWith("coop_trade_")) {
            run(() => tradeAction(command, id));
        } else if (command === "coop_join_soul") {
            markSoul(id);
            run(() => coopAction("coop_join", id));
        } else if (command.startsWith("coop_")) {
            run(() => coopAction(command, id));
        } else if (command === "avatar") {
            run(async () => {
                await api("set_avatar", {species: Number(id) || null});
                togglePanel("socialAvatarToggle", "socialAvatarOptions", false);
                $("socialAvatarToggle").focus();
            });
        } else if (command === "join_challenge" || command === "close_challenge") {
            const room = activeRoom;
            run(() => api(command, {room, challenge: id}));
        } else if (command === "block") {
            blockPlayer(id);
        } else if (command === "report" || command === "report_room") {
            reportPlayer(id, command === "report_room" ? activeRoom : null);
        } else if (command === "leave_room" || command === "rotate_invite") {
            const room = activeRoom;
            run(() => api(command, {room}));
        } else {
            run(() => api(command, {code: id}));
        }
    });
    $("socialDeleteAccount").addEventListener("click", deleteAccount);
    for (const [button, code] of [["socialCopyOwn", "socialOwnCode"], ["socialCopyCode", "socialOwnCode"], ["socialHomeCopy", "socialHomeCode"], ["socialCopyInvite", "socialInviteCode"]]) {
        $(button).addEventListener("click", async () => {
            try {
                await navigator.clipboard.writeText($(code).textContent);
                status("Code copié.");
            } catch (_) {
                status("Sélectionne le code pour le copier.");
            }
        });
    }

    api("status").then(result => {
        ready = result.ready;
        if (ready) {
            run(sync, false, true);
            startPolling();
        }
    }).catch(() => {});
})();
