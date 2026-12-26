const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { resolve } = require("node:path");
const test = require("node:test");
const { runInNewContext } = require("node:vm");

const page = readFileSync(resolve(__dirname, "../../../../pklab.html"), "utf8");
const script = page.match(/<script>\s*(\(\(\) => \{\s*const ph = document\.getElementById\("gameViewPlaceholder"\);[\s\S]+?)<\/script>/)[1];

function rect(left, top, right, bottom) {
    return { left, top, right, bottom, width: right - left, height: bottom - top };
}

function detector({ collapsed = false, drawerOpen = false, separate = false } = {}) {
    const sent = [];
    let check;
    let modal = null;
    const placeholder = {
        getBoundingClientRect: () => rect(collapsed ? 0 : 320, 48, 1920, 1009),
        contains: element => element === placeholder,
    };
    const drawer = { open: drawerOpen, offsetWidth: 620, getBoundingClientRect: () => rect(1300, 48, 1920, 1009) };
    const popover = { hidden: true, contains: element => element === popover };
    const body = { classList: { contains: name => name === "no-embed" && separate } };
    const containsPoint = (box, x, y) => x >= box.left && x < box.right && y >= box.top && y < box.bottom;
    const document = {
        body,
        documentElement: {},
        getElementById: name => ({ gameViewPlaceholder: placeholder, socialDialog: drawer, infoPopover: popover })[name],
        addEventListener() {},
        elementFromPoint(x, y) {
            if (modal && containsPoint(modal, x, y)) return {};
            if (!popover.hidden && containsPoint(popover.getBoundingClientRect(), x, y)) return popover;
            return placeholder;
        },
    };
    runInNewContext(script, {
        document,
        window: { addEventListener() {} },
        matchMedia: () => ({ matches: false }),
        bandSide: 479,
        sidebarCollapsed: collapsed,
        infoPopover: popover,
        setInterval: callback => { check = callback; },
        MutationObserver: class { observe() {} },
        fetch: async (url, { body }) => {
            assert.equal(url, "/api/embed-visibility");
            sent.push(JSON.parse(body).overlay);
        },
    });
    return {
        show(box) {
            popover.hidden = false;
            popover.getBoundingClientRect = () => box;
            check();
        },
        hide() {
            popover.hidden = true;
            check();
        },
        showModal(box) {
            modal = box;
            check();
        },
        sent,
    };
}

test("a nature popup between the sampling rows hides the game until it closes", () => {
    const game = detector();
    game.hide();
    game.show(rect(730, 380, 1000, 440));
    game.hide();
    assert.deepEqual(game.sent, [false, true, false]);
});

test("a nature popup in the team strip can touch the game without hiding it", () => {
    const game = detector();
    game.show(rect(530, 360, 799, 440));
    assert.deepEqual(game.sent, [false]);
    game.show(rect(530, 360, 800, 440));
    assert.deepEqual(game.sent, [false, true]);
});

test("a collapsed sidebar moves the edge of the game", () => {
    const game = detector({ collapsed: true });
    game.show(rect(440, 380, 500, 440));
    assert.deepEqual(game.sent, [true]);
});

test("the social drawer removes the team strips from the game area", () => {
    const game = detector({ drawerOpen: true });
    game.show(rect(400, 380, 650, 440));
    assert.deepEqual(game.sent, [true]);
});

test("separate game windows are unaffected", () => {
    const game = detector({ separate: true });
    game.show(rect(730, 380, 1000, 440));
    assert.deepEqual(game.sent, [false]);
});

test("other overlays still hide the game", () => {
    const game = detector();
    game.showModal(rect(850, 200, 1250, 800));
    assert.deepEqual(game.sent, [true]);
});
