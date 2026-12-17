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
    let battleDirectory = {session: null, battles: []};
    let battleDirectoryBusy = false;
    let soulLink = null;
    let soulPending = null;
    let watchOrder = 0;
    let talkBusy = false;
    const coopGames = {
        "POKEMON W2": {romKey: "pklabWhite2CoopRom", label: "Coop Blanc 2"},
        "POKEMON B2": {romKey: "pklabBlack2CoopRom", label: "Coop Noir 2"},
    };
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
    const pikachuImage = '<img class="social-pokemon-emoji" src="/data/sprites/25.png" alt="Pikachu">';
    const messageHtml = body => String(body ?? "").split(pikachuEmoji).map(safe).join(pikachuImage);

    for (const element of dialog.querySelectorAll("[data-social-text]")) {
        element.textContent = tr(element.dataset.socialText);
    }
    for (const input of dialog.querySelectorAll("[data-social-placeholder]")) {
        input.placeholder = tr(input.dataset.socialPlaceholder);
        input.setAttribute("aria-label", input.placeholder);
    }
    for (const element of dialog.querySelectorAll("[data-social-label]")) {
        element.setAttribute("aria-label", tr(element.dataset.socialLabel));
        element.title = tr(element.dataset.socialLabel);
    }

    function showFriendsOnline(friends = []) {
        const online = friends.filter(friend => friend.online).length;
        const label = tr("Amis") + (online ? " (" + online + ")" : "");
        $("socialPlay").textContent = label;
        $("socialLibraryLabel").textContent = label;
    }

    showFriendsOnline();

    const errors = {
        invalid: "Vérifie les champs saisis.",
        invalid_code: "Le format du code est invalide.",
        relay_url: "Le service Amis est indisponible.",
        unavailable: "Le service Amis est indisponible.",
        identity: "Le service Amis ne reconnaît plus ce profil.",
        unknown_friend: "Code ami introuvable.",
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
        coop_incompatible_rom: "Choisis une ROM compatible de la même édition de Noir 2 ou Blanc 2.",
        coop_transport_unsupported: "Le service Amis doit être mis à jour pour cette version de la coop.",
        coop_direct_unreachable: "Le PC de l’hôte est injoignable. L’hôte doit lancer la partie en premier.",
        coop_rom_required: "Choisis le fichier de ta ROM de Noir 2 ou Blanc 2.",
        coop_rom_changed: "Le fichier ROM a changé. Sélectionne-le à nouveau.",
        coop_guest_pending: "Ton ami doit d’abord accepter l’invitation.",
        coop_save_pending: "Tous les joueurs doivent sauvegarder leur progression.",
        coop_party_full: "La partie est complète (4 joueurs).",
        coop_trade_unavailable: "Cet échange est indisponible.",
        coop_soul_duo: "Le Soul Link est disponible dans une coop à deux joueurs.",
        coop_soul_waiting: "Les deux joueurs doivent activer le Soul Link.",
        coop_soul_started: "Cette partie Soul Link a déjà commencé.",
        coop_soul_starter: "Choisis un Pokémon disponible dans ton équipe.",
        coop_trade_changed: "L’offre a changé. Vérifie les deux propositions avant de confirmer.",
        coop_trade_same_kind: "Proposez chacun un Pokémon ou chacun un lot d’objets.",
        coop_trade_bad_save: "Cette sauvegarde est illisible ou incompatible.",
        coop_trade_bad_pokemon: "Ce Pokémon est indisponible ou illisible.",
        coop_trade_bad_item: "Vérifie la quantité et la place dans le sac.",
        coop_trade_busy: "Reviens sur la carte pour poursuivre l’échange.",
        coop_trade_live_field: "Reviens sur la carte, hors combat et hors sauvegarde, puis réessaie.",
        coop_trade_live_save: "Sauvegarde dans le jeu pour sécuriser ton offre, puis confirme à nouveau.",
        coop_trade_pending: "Un échange attend l’autre joueur. Termine-le ou annule-le depuis Amis.",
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

    async function coopApi(action, data = {}) {
        const response = await fetch("/api/coop", {
            method: "POST",
            headers: {"Content-Type": "application/json"},
            body: JSON.stringify({...data, action}),
        });
        const result = await response.json();
        if (!result.ok) throw new Error(result.error);
        return result;
    }

    const spectatorFiche = $("socialSpectatorFiche");
    const spectatorCanvas = $("socialSpectatorImage");
    const spectatorContext = spectatorCanvas.getContext("2d", {alpha: false});

    function renderBattleDirectory() {
        const {session, battles} = battleDirectory;
        $("socialLiveBattles").hidden = !session;
        update("socialLiveBattlePlayers", battles.map(({peer, nickname}) =>
            '<button type="button" class="bar-btn social-live-player" data-watch-peer="' + safe(peer) + '">' +
            safe(nickname) + '</button>').join("") ||
            '<p class="social-muted">' + renderText("Aucun joueur en combat") + '</p>');
        const picker = $("socialSpectatorPicker");
        const view = spectating;
        const choices = view && session === view.session ? battles : [];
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
                battleDirectory = {session: result.session, battles: result.battles || []};
                renderBattleDirectory();
            }
        } catch (_) {
        } finally {
            battleDirectoryBusy = false;
        }
    }

    function chooseBattle(peer) {
        const choice = battleDirectory.battles.find(entry => entry.peer === peer);
        if (choice && battleDirectory.session) startSpectator(battleDirectory.session, peer, choice.nickname);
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
                $("socialSpectatorStatus").textContent = tr("Le partage du combat est terminé.");
                setTimeout(() => {
                    if (spectating !== view) return;
                    if (battleDirectory.session === view.session && battleDirectory.battles.some(row => row.peer !== view.peer)) {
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
        nickname ||= friend?.nickname || tr("Combat en direct");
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
            return '<button type="button" class="spectator-mon" data-party-slot="' + slot + '"><img src="/data/sprites/' + Number(mon.id) + '.png" alt="">' +
                '<div class="spectator-mon-info"><strong title="' + safe(name) + '">' + safe(name) +
                (mon.shiny ? ' <span class="spectator-mon-shiny">✦</span>' : "") + '</strong>' +
                '<div class="spectator-mon-meta"><span>' + renderText("Nv.") + ' ' + safe(mon.level) +
                "</span>" + typeTagList(types) + status + "</div></div>" + hp + "</button>";
        }).join("") || '<span class="social-muted">' + renderText("Équipe en attente…") + "</span>");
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
        }).join("") || '<p class="social-muted">' + renderText("Envoie le premier message.") + "</p>");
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
        const normalSprite = "/data/sprites/" + spriteFile;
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

    async function chooseCoopRom(expectedGame) {
        const response = await fetch("/api/pick-rom", {method: "POST"});
        const {path} = await response.json();
        if (!path) return null;
        const {game} = await coopApi("validate", {rom: path});
        if (expectedGame && game !== expectedGame) throw new Error("coop_incompatible_rom");
        localStorage.setItem(coopGames[game].romKey, path);
        localStorage.setItem(coopGameKey, game);
        return {rom: path, game};
    }

    function renderCoop(peer) {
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
            const members = session.members ? Object.values(session.members) : [];
            const count = members.filter(member => member.joined).length;
            const names = members.map(member => safe(member.nickname)).join(", ");
            const roster = members.length ? '<span class="social-muted">' + count + '/4 · ' + names + '</span>' : "";
            const label = '<b>' + renderText(coopGames[session.game].label) + '</b>' + roster;
            const pending = session.members ? !session.members[current.me]?.joined : !session.joined;
            if (pending || !session.joined) {
                const incoming = session.host !== current.me;
                return '<div class="social-line">' + label + '<span>' + renderText(incoming ? "Invitation reçue" : "Invitation envoyée") +
                    '</span>' + (incoming ? action("Accepter la coop", "coop_join", session.id) : "") +
                    action(incoming ? "Refuser" : "Annuler", "coop_close", session.id) + '</div>';
            }
            const active = coop.active === session.id;
            const saved = session.revision > 0 && session.confirmed === session.revision;
            const host = session.host === current.me;
            const statusText = active ? "Coop en cours" : host ? "Coop prête" : "Le PC de ton ami héberge la partie";
            const spectator = active && session.members?.[peer.id]?.joined ? action("Regarder son combat", "coop_spectate_watch", session.id) : "";
            const progress = session.revision > 0 ? '<span class="social-muted">' +
                renderText(saved ? "Sauvegardé par tous les joueurs" : "En attente des sauvegardes") + '</span>' : "";
            return '<div class="social-line">' + label + '<span>' + renderText(statusText) + '</span>' +
                (!active ? action(coop.gameOpen ? "Relancer en coop" : host ? "Héberger la coop" : "Rejoindre la partie", "coop_launch", session.id) : "") +
                (!active && session.confirmed === session.revision ? action("Fermer la session", "coop_close", session.id) : "") +
                (session.members?.[peer.id]?.joined ? action("Échanger", "coop_trade", session.id) : "") +
                spectator + progress + '</div>';
        }).join("");
        const existing = activeParty || sessions.find(session => session.game === preferred);
        let invite = "";
        if (!existing) {
            invite = action("Inviter en coop", "coop_create", peer.id);
        } else if (activeParty?.members && !activeParty.soulReady?.length && !Object.hasOwn(activeParty.members, peer.id)
                   && Object.keys(activeParty.members).length < 4) {
            invite = action("Inviter dans ma partie", "coop_invite", activeParty.id + ":" + peer.id);
        }
        update("socialCoop", '<h3>' + renderText("Coop Noir 2 / Blanc 2") + '</h3>' + settings + rows + invite +
            '<p class="social-muted">' + renderText("Chacun joue sur sa ROM, originale ou randomisée, et sauvegarde dans son jeu.") + '</p>');
    }

    function soulSession() {
        return coop.sessions.find(session => session.id === coop.active && session.joined &&
            ["POKEMON W2", "POKEMON B2"].includes(session.game) &&
            Object.values(session.members || {}).filter(member => member.joined).length === 2 &&
            Object.keys(session.members || {}).length === 2);
    }

    function renderSoulLink() {
        const session = soulSession();
        $("socialSoulLink").hidden = !session;
        if (!session) return;
        const view = soulLink?.session === session.id ? soulLink.state : null;
        const ready = view?.ready || session.soulReady || [];
        const selected = $("socialSoulStarter")?.value;
        let content;
        if (ready.length < 2) {
            const joined = ready.includes(current?.me);
            content = '<p class="social-muted">' + renderText(joined ? "En attente de ton partenaire" :
                "Les premières captures d’une même zone sont liées. Un K.O. condamne les deux.") + '</p>' +
                '<div class="social-line">' + (joined ? action("Annuler l’activation", "soul_leave", session.id) :
                    action("Activer Soul Link", "soul_join", session.id)) + '</div>';
        } else {
            const status = {waiting: "En attente", linked: "Lié", lost: "Perdu"};
            const coords = Object.entries(session.members).filter(([, member]) => member.joined);
            const starter = view?.starter ? "" : '<div class="social-line">' +
                '<select id="socialSoulStarter" aria-label="' + renderText("Choisir le starter") + '"><option value="">' +
                renderText("Choisir le starter") + "</option>" + (view?.starters || []).map(mon =>
                    '<option value="' + safe(mon.id) + '">' + safe(I18N?.names[mon.name] || tr(mon.name)) +
                    "</option>").join("") + "</select>" + action("Lier mon starter", "soul_starter", session.id) + "</div>";
            const pairs = (view?.pairs || []).map(pair => {
                const players = coords.map(([id, member]) => {
                    const mon = pair.players[id];
                    return '<div class="soul-member">' + (mon ? '<img alt="" src="/data/sprites/' + Number(mon.species) +
                        '.png">' : "") + '<div><small>' + safe(member.nickname) + '</small><br>' +
                        (mon ? safe(I18N?.names[mon.name] || tr(mon.name)) : "—") + '</div></div>';
                }).join("");
                return '<div class="soul-pair" data-state="' + safe(pair.status) + '"><div class="soul-pair-title"><b>' +
                    safe(pair.area === "starter" ? tr("Starters") : tr(pair.label)) + '</b><small>' +
                    renderText(status[pair.status]) + '</small></div><div class="soul-pair-roster">' + players + "</div></div>";
            }).join("");
            content = '<p class="social-muted">' + renderText("Retire les deux Pokémon du run si un duo est perdu.") + "</p>" +
                starter + (pairs ? '<div class="soul-pairs">' + pairs + "</div>" :
                    '<p class="social-muted">' + renderText("Aucun lien enregistré") + "</p>");
        }
        update("socialSoulContent", content);
        const starterSelect = $("socialSoulStarter");
        if (selected && starterSelect && [...starterSelect.options].some(option => option.value === selected)) {
            starterSelect.value = selected;
        }
    }

    async function refreshSoulLink(actionName = "soul_state", starter) {
        const session = soulSession();
        if (!session) return;
        if (soulPending) {
            if (actionName === "soul_state") return;
            await soulPending.catch(() => {});
            if (soulSession()?.id === session.id) return refreshSoulLink(actionName, starter);
            return;
        }
        const request = coopApi(actionName, {session: session.id, starter});
        soulPending = request;
        try {
            const result = await request;
            if (soulSession()?.id === session.id) {
                soulLink = {session: session.id, state: result.soul};
                renderSoulLink();
            }
        } finally {
            if (soulPending === request) soulPending = null;
        }
    }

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
        if (trade.phase === "done" || trade.phase === "cancelled") {
            html += '<p>' + renderText(trade.phase === "done" ? "Échange terminé" : "Échange annulé") + '</p>';
            update("socialTrade", html + action("Nouvel échange", "coop_trade_begin", ""));
            return;
        }
        const mine = trade.offers[trade.me], theirs = trade.offers[panel.peer];
        html += '<div class="social-line"><span>' + renderText("Ton offre") + '</span><b>' + tradeText(mine) +
            '</b><span>' + renderText("Offre de ton ami") + '</span><b>' + tradeText(theirs) + '</b></div>';
        if (trade.phase === "committed" || trade.ready.includes(trade.me)) {
            const message = trade.liveApplied ? "Échange reçu. Sauvegarde dans le jeu." :
                trade.done.includes(trade.me) ? "Ton échange est appliqué" :
                trade.phase === "committed" ? "Application de l’échange" : "En attente de ton ami";
            html += '<p>' + renderText(message) + '</p>';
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
            if (panel.trade?.id !== response.trade?.id) panel.evolution = null;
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
        if (kind === "prepare") args.revision = panel.trade.revision;
        if (["inventory", "offer_mon", "offer_item", "offer_money"].includes(kind) ||
                kind === "prepare" && !panel.trade.offers[panel.trade.me]) {
            let rom = entry && localStorage.getItem(coopGames[entry.game].romKey);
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
            if (panel.trade?.id !== result.trade?.id) panel.evolution = null;
            panel.trade = result.trade;
            if (result.trade?.evolution) panel.evolution = result.trade.evolution;
        }
        renderTrade();
    }

    async function coopAction(command, id) {
        if (command === "coop_spectate_watch") {
            startSpectator(id, activePeer);
            return;
        }
        if (command === "coop_pick") {
            await chooseCoopRom();
            return;
        }
        if (command === "coop_close") {
            await coopApi("close", {session: id});
            return;
        }
        if (command === "coop_invite") {
            const [session, peer] = id.split(":");
            await coopApi("invite", {session, peer});
            return;
        }
        const session = command === "coop_create" ? null : coop.sessions.find(entry => entry.id === id);
        if (!session && command !== "coop_create") throw new Error("unknown_coop_session");
        let game = session?.game || preferredCoopGame();
        let rom = localStorage.getItem(coopGames[game].romKey);
        if (!rom) {
            const choice = await chooseCoopRom(session?.game);
            if (!choice) return;
            ({rom, game} = choice);
        }
        if (command === "coop_create") {
            if (!coop.sessions.some(entry => entry.game === game && (entry.host === id || entry.guest === id))) {
                await coopApi("create", {rom, peer: id, game});
            }
            return;
        }
        if (command === "coop_join") {
            await coopApi("join", {rom, session: id, game});
            return;
        }
        const latest = await coopApi("list");
        if (latest.gameOpen && !confirm(tr("As-tu sauvegardé dans le jeu ? Ta partie actuelle va se fermer."))) return;
        const result = await launchGame("melonds", rom, tr(coopGames[game].label), false, game,
            {coopSession: id, coopReplace: latest.gameOpen});
        if (!result.ok) {
            status(errors[result.error] || result.error || errors.unavailable, true);
            return;
        }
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
        const sprite = "/data/sprites/" + Number(mon.id) + ".png";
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
            '<p class="social-muted">' + renderText("Ouvre une partie suivie pour voir ta progression.") + '</p>');
        $("socialBadgesForm").hidden = !stats || stats.badgeMax === null;
        if (stats && stats.badgeMax !== null) {
            const field = $("socialBadgeCount");
            field.max = stats.badgeMax;
            if (document.activeElement !== field) field.value = stats.badges ?? "";
        }
        update("socialTrophies", data.trophies.length ?
            '<div class="social-trophies">' + data.trophies.filter(key => trophyLabels[key]).map(key =>
                '<span>🏆 ' + renderText(trophyLabels[key]) + '</span>').join("") + '</div>' :
            '<p class="social-muted">' + renderText("Aucun trophée pour l’instant.") + '</p>');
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
            '</tbody></table>' : '<p class="social-muted">' + renderText("Aucune progression partagée.") + '</p>');
        update("socialRanking", data.ranking?.length ? '<ol class="social-leaders">' +
            data.ranking.map(entry => '<li>' + safe(entry.nickname) + ' · <b>' + entry.score + '</b></li>').join("") +
            '</ol>' : '<p class="social-muted">' + renderText("Aucun score pour cette catégorie.") + '</p>');
    }

    function renderChallenge(data, selected) {
        const challenge = data.challenge;
        const running = challenge && !challenge.closed;
        const participant = challenge?.entries.some(entry => entry.id === data.me);
        $("socialChallengeForm").hidden = !selected.owner || !!running;
        update("socialChallenge", !challenge ? '<p class="social-muted">' + renderText("Aucun défi lancé.") + '</p>' :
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
            (species ? '<img src="/data/sprites/' + Number(species) + '.png" alt="">' :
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

    function presenceOf(friend) {
        if (friend.state === "incoming") return tr("Demande reçue");
        if (friend.state === "outgoing") return tr("Demande envoyée");
        if (battleDirectory.battles.some(entry => entry.peer === friend.id)) return tr("En combat");
        return friend.online ? (friend.game ? names(friend.game) : tr("En ligne")) : tr("Hors ligne");
    }

    function coopInvitation(friend, data) {
        return coop.sessions.find(session => session.host === friend.id &&
            (session.members ? session.members[data.me]?.joined === false : !session.joined && session.guest === data.me));
    }

    function watchButton(friend, primary = false) {
        if (!battleDirectory.battles.some(entry => entry.peer === friend.id)) return "";
        return '<button class="bar-btn' + (primary ? ' social-primary' : '') + '" type="button" data-social-action="watch" data-id="' +
            safe(friend.id) + '">' + renderText("Regarder son combat") + '</button>';
    }

    function renderHome(data) {
        const online = data.friends.filter(friend => friend.state === "friend" && friend.online);
        update("socialHomeNow", online.map(friend => {
            const fighting = battleDirectory.battles.some(entry => entry.peer === friend.id);
            const team = friend.team?.map(mon => monHtml(mon)).join("") || "";
            return '<article class="social-now-card' + (fighting ? ' social-fighting' : '') + '">' +
                '<div class="social-friend">' + avatarHtml(friend.avatar, friend.nickname) +
                '<div class="social-friend-copy"><b>' + safe(friend.nickname) + '</b><span class="social-presence">' +
                safe(presenceOf(friend)) + '</span></div></div>' +
                (team ? '<div class="social-party">' + team + '</div>' : '') +
                '<div class="social-now-actions">' + watchButton(friend, true) +
                '<button class="bar-btn' + (fighting ? '' : ' social-primary') + '" type="button" data-social-action="private" data-id="' +
                safe(friend.id) + '">' + renderText("Message") +
                (friend.unread ? ' <span class="social-badge">' + Number(friend.unread) + '</span>' : '') + '</button></div></article>';
        }).join("") || '<p class="social-muted">' + renderText("Aucun ami en ligne pour l’instant.") + '</p>');
        const todo = [];
        for (const friend of data.friends) {
            if (friend.state === "incoming") {
                todo.push('<div class="social-todo">' + avatarHtml(friend.avatar, friend.nickname) +
                    '<div class="social-friend-copy"><b>' + safe(friend.nickname) + '</b><span class="social-muted">' +
                    renderText("Veut devenir ton ami") + '</span></div>' +
                    action("Accepter", "accept_friend", friend.id) + action("Refuser", "remove_friend", friend.id) + '</div>');
            }
            const invitation = friend.state === "friend" && coopInvitation(friend, data);
            if (invitation) {
                todo.push('<div class="social-todo">' + avatarHtml(friend.avatar, friend.nickname) +
                    '<div class="social-friend-copy"><b>' + renderText("Invitation coop") + ' · ' + safe(friend.nickname) +
                    '</b><span class="social-muted">' + renderText(coopGames[invitation.game]?.label || "Coop") + '</span></div>' +
                    action("Accepter la coop", "coop_join", invitation.id) + action("Refuser", "coop_close", invitation.id) + '</div>');
            }
        }
        update("socialHomeTodo", todo.join("") || '<p class="social-muted">' + renderText("Rien à traiter.") + '</p>');
        update("socialHomeRooms", data.rooms.map(room =>
            '<button class="bar-btn social-room-link" type="button" data-social-action="select" data-id="' + safe(room.id) + '">' +
            '<span class="social-room-mark" aria-hidden="true">' + safe(Array.from(room.name)[0]?.toLocaleUpperCase() || "#") + '</span>' +
            '<span>' + safe(room.name) + '</span></button>').join("") ||
            '<p class="social-muted">' + renderText("Crée un groupe depuis Discussions.") + '</p>');
        const rows = [];
        if (data.localProgress) rows.push({name: data.nickname, mine: true, value: data.localProgress.captures || 0});
        for (const friend of data.friends) {
            if (friend.progress) rows.push({name: friend.nickname, mine: false, value: friend.progress.captures || 0});
        }
        rows.sort((a, b) => b.value - a.value);
        const top = Math.max(1, ...rows.map(row => row.value));
        update("socialHomeRank", rows.length ? '<ol class="social-rank">' + rows.slice(0, 6).map(row =>
            '<li' + (row.mine ? ' class="social-rank-me"' : '') + '><span>' + safe(row.name) + '</span><b>' + row.value + '</b>' +
            '<i style="width:' + Math.round(row.value * 100 / top) + '%"></i></li>').join("") + '</ol>' :
            '<p class="social-muted">' + renderText("Aucune progression partagée.") + '</p>');
        const unread = data.friends.reduce((sum, friend) => sum + (friend.state === "friend" ? Number(friend.unread) || 0 : 0), 0);
        $("socialNavUnread").hidden = !unread;
        $("socialNavUnread").textContent = unread ? String(unread) : "";
    }

    function renderFriendCard(peer) {
        const card = $("socialFriendCard");
        card.hidden = !peer;
        $("socialMainView").classList.toggle("social-has-card", !!peer);
        if (!peer) return;
        const progress = peer.progress;
        const team = peer.team?.length ? '<h4>' + renderText("Équipe") + '</h4><div class="social-card-team">' +
            peer.team.map(mon => '<span class="social-card-mon">' + monHtml(mon) + '<small>' + tr("Nv.") + ' ' + Number(mon.level) +
                '</small></span>').join("") + '</div>' : "";
        const stats = progress ? '<h4>' + safe(names(progress.game)) + '</h4><div class="social-card-stats">' +
            '<span><b>' + (progress.badges ?? "—") + '</b>' + renderText("Badges") + '</span>' +
            '<span><b>' + Number(progress.captures) + '</b>' + renderText("Captures") + '</span>' +
            '<span><b>' + Number(progress.shinies) + '</b>' + renderText("Shinies") + '</span></div>' : "";
        update("socialFriendCardBody", '<div class="social-card-head">' + avatarHtml(peer.avatar, peer.nickname) +
            '<b>' + safe(peer.nickname) + '</b><span class="social-presence' + (peer.online ? ' social-online' : '') + '">' +
            safe(presenceOf(peer)) + '</span></div>' + watchButton(peer, true) + team + stats +
            '<div class="social-card-footer">' + (peer.state === "friend" ? action("Retirer", "remove_friend", peer.id) : "") +
            action("Signaler", "report", peer.id) + action("Bloquer", "block", peer.id) + '</div>');
    }

    function render() {
        const data = current;
        $("socialSetup").hidden = true;
        $("socialContent").hidden = false;
        $("socialOwnCode").textContent = data.me;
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
        update("socialFriends", data.friends.map(friend => {
            const accepted = friend.state === "friend";
            const presence = presenceOf(friend);
            const team = friend.team?.map(mon => monHtml(mon)).join("") || "";
            const invitation = coop.sessions.some(session => session.host === friend.id &&
                (session.members ? session.members[data.me]?.joined === false : !session.joined && session.guest === data.me));
            const direct = accepted ? '<button class="bar-btn social-primary" type="button" data-social-action="private" data-id="' +
                safe(friend.id) + '" aria-pressed="' + (friend.id === activePeer) + '">' +
                renderText("Message") + (friend.unread ? ' <span class="social-badge">' + Number(friend.unread) + '</span>' : '') + '</button>' : "";
            const main = friend.state === "incoming" ? action("Accepter", "accept_friend", friend.id) + action("Refuser", "remove_friend", friend.id) :
                friend.state === "outgoing" ? action("Annuler", "remove_friend", friend.id) : direct;
            const more = friend.state === "outgoing" ? "" :
                '<details class="social-more"><summary class="bar-btn" aria-label="' + safe(tr("Plus d’actions")) + '" title="' +
                safe(tr("Plus d’actions")) + '">⋯</summary><div class="social-more-menu">' +
                (accepted ? action("Retirer", "remove_friend", friend.id) : "") +
                action("Signaler", "report", friend.id) + action("Bloquer", "block", friend.id) + '</div></details>';
            return '<div class="social-row" data-state="' + safe(friend.state) + '"><div class="social-friend">' + avatarHtml(friend.avatar, friend.nickname) +
                '<div class="social-friend-copy"><b title="' + safe(friend.nickname) + '">' + safe(friend.nickname) + '</b><span class="' +
                (friend.online ? "social-online" : "social-muted") + '" title="' + safe(presence) + '">' + safe(presence) +
                '</span>' + (invitation ? '<span class="social-tag">' + renderText("Invitation coop") + '</span>' : "") +
                (team ? '<div class="social-party">' + team + '</div>' : '') +
                '</div></div><div class="social-friend-actions">' + main + more + '</div></div>';
        }).join("") || '<p class="social-muted">' + renderText("Ajoute un ami avec son code.") + '</p>');
        update("socialRooms", data.rooms.map(room =>
            '<button class="bar-btn" type="button" aria-pressed="' + (room.id === activeRoom) +
            '" data-social-action="select" data-id="' + safe(room.id) + '">' + safe(room.name) + '</button>'
        ).join(""));
        const selected = data.rooms.find(room => room.id === activeRoom);
        const peer = data.friends.find(friend => friend.id === activePeer);
        const hasConversation = !!(peer || selected);
        $("socialChat").hidden = !hasConversation;
        $("socialGroupHint").hidden = hasConversation;
        renderFriendCard(peer?.state === "friend" ? peer : null);
        renderCoop(peer);
        renderSoulLink();
        if (!hasConversation) return;

        $("socialRoomTitle").textContent = peer ? peer.nickname : selected.name;
        $("socialPrivateHint").hidden = !peer;
        $("socialChatAvatar").hidden = !peer;
        if (peer) update("socialChatAvatar", avatarHtml(peer.avatar, peer.nickname));
        $("socialChallengeBox").hidden = !selected;
        $("socialShinyForm").hidden = !selected;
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
            (msg.shiny ? monHtml(msg.shiny, true) : messageHtml(msg.body)) + '</div></div></article>'
        ).join("") || '<p class="social-muted">' + renderText("Envoie le premier message.") + '</p>');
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
        if (viewChat && activePeer && data.peer !== activePeer) selectConversation(null, null);
        if (viewChat && !activePeer && !data.rooms.some(room => room.id === activeRoom)) {
            activeRoom = data.rooms[0]?.id || null;
            const currentRevision = conversationRevision;
            if (activeRoom) data = await api("sync", {...request, room: activeRoom, peer: null});
            if (currentRevision !== conversationRevision) return;
        }
        if (dialog.open) {
            const nextCoop = await coopApi("list").catch(() => ({sessions: []}));
            if (revision !== conversationRevision) return;
            coop = nextCoop;
        }
        current = data;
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
    setInterval(async () => {
        if (talkBusy || document.hidden || !libraryScreen.hidden || dialog.open || !ready) return;
        talkBusy = true;
        try {
            const {peer, watch, nickname} = await coopApi("talk");
            if (peer && !dialog.open && (watch || current?.friends.some(friend => friend.id === peer && friend.state === "friend"))) {
                const friend = current?.friends.find(row => row.id === peer);
                selectConversation(null, friend?.state === "friend" ? peer : null);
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
        $("socialHomeView").hidden = view !== "home";
        $("socialMainView").hidden = view !== "main";
        $("socialProgressView").hidden = !show;
        $("socialHomeTab").setAttribute("aria-pressed", String(view === "home"));
        $("socialMainTab").setAttribute("aria-pressed", String(view === "main"));
        $("socialProgressTab").setAttribute("aria-pressed", String(show));
        if (show && !rankingGame) {
            rankingGame = current?.localProgress?.game || $("socialRankGame").value;
            $("socialRankGame").value = rankingGame;
        }
        run(sync, false);
    }

    $("socialHomeTab").addEventListener("click", () => showView("home"));
    $("socialMainTab").addEventListener("click", () => showView("main"));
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
            if ($("socialMainView").hidden) showView("main");
            if (room === activeRoom && peer === activePeer) return;
            selectConversation(room, peer);
            run(sync, false);
        } else if (command.startsWith("soul_")) {
            const starter = command === "soul_starter" ? $("socialSoulStarter")?.value : undefined;
            if (command === "soul_starter" && !starter) return;
            run(() => refreshSoulLink(command, starter));
        } else if (command === "coop_trade" || command.startsWith("coop_trade_")) {
            run(() => tradeAction(command, id));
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
            if (!confirm(tr("Bloquer ce joueur ? Il sera retiré de tes amis, vos messages privés seront effacés et tu ne verras plus ses messages dans les groupes."))) return;
            run(() => api("block", {code: id}));
        } else if (command === "report" || command === "report_room") {
            const reasons = ["spam", "harassment", "inappropriate", "other"];
            const labels = ["Spam", "Harcèlement", "Contenu inapproprié", "Autre"].map(label => tr(label));
            const answer = prompt(tr("Pourquoi signaler ce joueur ?") + "\n" + labels.map((label, i) => (i + 1) + ". " + label).join("\n"), "1");
            const reason = reasons[Number(answer) - 1];
            if (!reason) return;
            const room = command === "report_room" ? activeRoom : null;
            run(async () => {
                await api("report", {code: id, reason, room});
                status("Signalement envoyé. Merci.");
            });
        } else if (command === "leave_room" || command === "rotate_invite") {
            const room = activeRoom;
            run(() => api(command, {room}));
        } else {
            run(() => api(command, {code: id}));
        }
    });
    $("socialDeleteAccount").addEventListener("click", () => {
        if (!confirm(tr("Supprimer ton compte Amis ? Ton pseudo, tes amis, tes messages et ta progression partagée seront effacés du serveur. Cette action est définitive."))) return;
        run(async () => {
            await api("delete_account");
            ready = false;
            $("socialContent").hidden = true;
            $("socialSetup").hidden = false;
            status("Compte supprimé.");
        });
    });
    for (const [button, code] of [["socialCopyOwn", "socialOwnCode"], ["socialCopyInvite", "socialInviteCode"]]) {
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
