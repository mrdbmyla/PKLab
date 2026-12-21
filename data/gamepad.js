(() => {
    const selector = 'button:not(:disabled),a[href],input:not(:disabled):not([type="hidden"]),select:not(:disabled),textarea:not(:disabled),[tabindex]:not([tabindex^="-"])';
    const visible = el => {
        const style = getComputedStyle(el);
        return el.getClientRects().length && style.visibility === "visible" && style.opacity !== "0" && !el.closest("[inert]");
    };
    const dialog = () => [...document.querySelectorAll('[role="dialog"][aria-modal="true"],[role="alertdialog"][aria-modal="true"],dialog[open]')]
        .filter(visible).sort((a, b) => {
            const z = el => { let n = el; while (n && getComputedStyle(n).zIndex === "auto") n = n.parentElement; return n ? Number(getComputedStyle(n).zIndex) || 0 : 0; };
            return z(a) - z(b);
        }).at(-1);
    const candidates = root => [...root.querySelectorAll(selector)].filter(el => visible(el) && !el.closest('[aria-hidden="true"]'));
    const focus = el => {
        document.querySelectorAll(".gamepad-focus").forEach(node => node.classList.remove("gamepad-focus"));
        el.classList.add("gamepad-focus");
        el.focus({preventScroll: true});
        el.scrollIntoView({block: "nearest", inline: "nearest"});
    };
    const move = (dx, dy, root) => {
        const all = candidates(root);
        if (!all.length) return;
        const active = document.activeElement;
        if (!all.includes(active)) return focus(all[0]);
        const rect = active.getBoundingClientRect();
        const x = rect.left + rect.width / 2, y = rect.top + rect.height / 2;
        let best, score = Infinity;
        for (const el of all) {
            if (el === active || active.contains(el) || el.contains(active)) continue;
            const r = el.getBoundingClientRect(), vx = r.left + r.width / 2 - x, vy = r.top + r.height / 2 - y;
            const forward = vx * dx + vy * dy, side = Math.abs(vx * dy - vy * dx);
            if (forward <= 1) continue;
            const cost = forward + side * 2;
            if (cost < score) { score = cost; best = el; }
        }
        if (best) focus(best);
    };
    let running = false, previous = [], nextRepeat = 0, direction = "", suspended = true;
    const tick = now => {
        if (!running) return;
        requestAnimationFrame(tick);
        let pads;
        try { pads = navigator.getGamepads(); } catch (_) { return; }
        const pad = [...pads].find(p => p && p.connected && p.mapping === "standard");
        if (!pad || !document.hasFocus() || document.visibilityState !== "visible") {
            previous = []; direction = ""; suspended = true; return;
        }
        const down = i => !!pad.buttons[i]?.pressed;
        const held = [0, 1, 4, 5, 12, 13, 14, 15].some(down) || Math.abs(pad.axes[0] || 0) > .5 || Math.abs(pad.axes[1] || 0) > .5;
        if (suspended) { if (!held) suspended = false; return; }
        const root = dialog() || document;
        const active = document.activeElement;
        const text = active.isContentEditable || active.matches('textarea,input:not([type]),input[type="text"],input[type="search"],input[type="email"],input[type="password"],input[type="number"],input[type="url"],input[type="tel"]');
        if (down(1) && !previous[1]) {
            active.dispatchEvent(new KeyboardEvent("keydown", {key: "Escape", code: "Escape", bubbles: true, cancelable: true}));
            if (text && document.activeElement === active) active.blur();
        } else if (!text) {
            if (down(0) && !previous[0] && root.contains(active) && candidates(root).includes(active)) active.click();
            const x = (down(15) ? 1 : 0) - (down(14) ? 1 : 0) || ((pad.axes[0] || 0) > .5 ? 1 : (pad.axes[0] || 0) < -.5 ? -1 : 0);
            const y = (down(13) ? 1 : 0) - (down(12) ? 1 : 0) || ((pad.axes[1] || 0) > .5 ? 1 : (pad.axes[1] || 0) < -.5 ? -1 : 0);
            const dir = x || y ? (Math.abs(pad.axes[0] || 0) > Math.abs(pad.axes[1] || 0) && x ? `${x},0` : y ? `0,${y}` : `${x},0`) : "";
            if (dir && (dir !== direction || now >= nextRepeat)) {
                const [dx, dy] = dir.split(",").map(Number);
                move(dx, dy, root);
                nextRepeat = now + (dir === direction ? 120 : 380);
            }
            direction = dir;
            if ((down(4) && !previous[4]) || (down(5) && !previous[5])) {
                const tabs = candidates(root).filter(el => el.matches('[role="tab"]'));
                const index = tabs.indexOf(active);
                if (tabs.length && index >= 0) { const tab = tabs[(index + (down(5) ? 1 : tabs.length - 1)) % tabs.length]; focus(tab); tab.click(); }
            }
        }
        previous = pad.buttons.map(button => button.pressed);
    };
    window.addEventListener("gamepadconnected", () => {
        if (!running) { running = true; requestAnimationFrame(tick); }
    });
    document.addEventListener("focusin", e => {
        document.querySelectorAll(".gamepad-focus").forEach(el => { if (el !== e.target) el.classList.remove("gamepad-focus"); });
    });
    window.addEventListener("blur", () => { suspended = true; });
})();
