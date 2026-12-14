(() => {
    const $ = id => document.getElementById(id);
    const dialog = $("socialDialog");
    const renderText = text => escapeAttr(tr(text));
    const safe = escapeAttr;
    let activeRoom = null;
    let connected = false;
    let ready = false;
    let busy = false;
    let opener = null;
    let current = null;
    let pollTimer = null;

    for (const element of dialog.querySelectorAll("[data-social-text]")) {
        element.textContent = tr(element.dataset.socialText);
    }
    for (const input of dialog.querySelectorAll("[data-social-placeholder]")) {
        input.placeholder = tr(input.dataset.socialPlaceholder);
        input.setAttribute("aria-label", input.placeholder);
    }
    function showFriendsOnline(friends = []) {
        const online = friends.filter(friend => friend.online).length;
        for (const button of [$("socialPlay"), $("socialLibrary")]) {
            button.textContent = tr("Amis") + (online ? " (" + online + ")" : "");
        }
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
        });
        const result = await response.json();
        if (!result.ok) throw new Error(result.error);
        return result;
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

    function render() {
        const data = current;
        $("socialSetup").hidden = true;
        $("socialContent").hidden = false;
        $("socialOwnCode").textContent = data.me;
        $("socialNickDisplay").textContent = data.nickname;
        $("socialShareTeam").checked = data.share;
        update("socialFriends", data.friends.map(friend => {
            const accepted = friend.state === "friend";
            const presence = friend.state === "incoming" ? tr("Demande reçue") :
                friend.state === "outgoing" ? tr("Demande envoyée") :
                friend.online ? (friend.game ? gameLabel(friend.game) : tr("En ligne")) : tr("Hors ligne");
            const team = friend.team?.map(mon => monHtml(mon)).join("") || "";
            return '<div class="social-row"><div><b>' + safe(friend.nickname) + '</b><div class="' +
                (friend.online ? "social-online" : "social-muted") + '">' + safe(presence) +
                '</div><div class="social-party">' + team + '</div></div><div class="social-line">' +
                (friend.state === "incoming" ? action("Accepter", "accept_friend", friend.id) : "") +
                action(accepted ? "Retirer" : friend.state === "incoming" ? "Refuser" : "Annuler",
                    "remove_friend", friend.id) + '</div></div>';
        }).join("") || '<p class="social-muted">' + renderText("Ajoute un ami avec son code.") + '</p>');
        update("socialRooms", data.rooms.map(room =>
            '<button class="bar-btn" type="button" aria-pressed="' + (room.id === activeRoom) +
            '" data-social-action="select" data-id="' + safe(room.id) + '">' + safe(room.name) + '</button>'
        ).join(""));
        const selected = data.rooms.find(room => room.id === activeRoom);
        $("socialChat").hidden = !selected;
        $("socialGroupHint").hidden = !!selected;
        if (!selected) return;

        $("socialRoomTitle").textContent = selected.name;
        $("socialInviteLine").hidden = !selected.invite;
        $("socialInviteCode").textContent = selected.invite || "";
        const messages = $("socialMessages");
        const atEnd = messages.scrollHeight - messages.scrollTop - messages.clientHeight < 42;
        const changedRoom = messages.dataset.room !== activeRoom;
        messages.dataset.room = activeRoom;
        const fmt = new Intl.DateTimeFormat(PKLAB_LANG, {hour: "2-digit", minute: "2-digit"});
        update("socialMessages", data.messages.map(msg =>
            '<article class="social-message"><b>' + safe(msg.nickname) + '</b><time>' + fmt.format(msg.at * 1000) +
            '</time><div>' + (msg.shiny ? monHtml(msg.shiny, true) : safe(msg.body)) + '</div></article>'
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
        let data = await api("sync", {room: dialog.open ? activeRoom : null});
        ready = data.ready;
        if (!ready) {
            $("socialSetup").hidden = false;
            return;
        }
        if (dialog.open && !data.rooms.some(room => room.id === activeRoom)) {
            activeRoom = data.rooms[0]?.id || null;
            if (activeRoom) data = await api("sync", {room: activeRoom});
        }
        current = data;
        showFriendsOnline(data.friends);
        if (dialog.open) render();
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

    function embed(visible) {
        fetch("/api/embed-visibility", {method: "POST", headers: {"Content-Type": "application/json"},
            body: JSON.stringify({visible})}).catch(() => {});
    }

    function startPolling() {
        if (!pollTimer) pollTimer = setInterval(() => {
            if (ready) run(sync, false, true);
        }, 4000);
    }

    function open(event) {
        opener = event.currentTarget;
        dialog.showModal();
        embed(false);
        run(sync, false);
    }

    $("socialPlay").addEventListener("click", open);
    $("socialLibrary").addEventListener("click", open);
    $("socialClose").addEventListener("click", () => dialog.close());
    dialog.addEventListener("close", () => {
        if (opener === $("socialPlay")) embed(true);
        opener?.focus();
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
    function bindForm(form, input, command, key) {
        $(form).addEventListener("submit", event => {
            event.preventDefault();
            const field = $(input);
            const value = field.value;
            const room = activeRoom;
            run(async () => {
                const result = await api(command, {[key]: value, room, nonce: crypto.randomUUID()});
                if (result.room) activeRoom = result.room;
                if (field.value === value) field.value = "";
            });
        });
    }
    bindForm("socialFriendForm", "socialFriendCode", "add_friend", "code");
    bindForm("socialCreateForm", "socialRoomName", "create_room", "name");
    bindForm("socialJoinForm", "socialJoinCode", "join_room", "code");
    bindForm("socialMessageForm", "socialMessage", "send", "body");
    bindForm("socialShinyForm", "socialShinyChoice", "share_shiny", "key");
    $("socialShinyChoice").addEventListener("change", event => {
        $("socialShinyButton").disabled = !event.target.value;
    });
    dialog.addEventListener("click", event => {
        const btn = event.target.closest("[data-social-action]");
        if (!btn) return;
        const command = btn.dataset.socialAction;
        const id = btn.dataset.id;
        if (command === "select") {
            if (id === activeRoom) return;
            activeRoom = id;
            $("socialChat").hidden = true;
            $("socialMessage").value = "";
            $("socialShinyChoice").value = "";
            run(sync, false);
        } else if (command === "leave_room" || command === "rotate_invite") {
            const room = activeRoom;
            run(() => api(command, {room}));
        } else {
            run(() => api(command, {code: id}));
        }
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
