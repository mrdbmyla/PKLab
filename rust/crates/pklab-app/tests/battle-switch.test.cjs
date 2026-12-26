const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { resolve } = require("node:path");
const test = require("node:test");
const { runInNewContext } = require("node:vm");

const page = readFileSync(resolve(__dirname, "../../../../pklab.html"), "utf8");
const bands = page.slice(page.indexOf("function drawBands()"), page.indexOf("const embeddedMenuBar"));
const order = page.slice(page.indexOf("const teamKeys ="), page.indexOf("function setBandHtml("));
const state = page.match(/^let bandData = .*;$/m)[0];
const shinyKey = page.match(/^function shinyKey\(m\) \{[\s\S]+?^\}/m)[0];

function battleUi() {
    const makeBand = () => ({
        children: [{ querySelectorAll: () => [] }, {}],
        handlers: {},
        style: { setProperty() {} },
        classList: { toggle() {} },
        addEventListener(name, callback) { this.handlers[name] = callback; },
    });
    const bandEls = { player: makeBand(), opponent: makeBand() };
    const renderTeams = runInNewContext(`${state}\n${shinyKey}\n${order}\n${bands}\nrenderTeams`, {
        bandEls, shiny4Active: false, sidebarCollapsed: false, innerWidth: 1920, innerHeight: 1009, FI_MAX: 3,
        gameViewPlaceholder: { classList: { toggle() {} } },
        window: { addEventListener() {} },
        syncSidebarToBackend() {},
        setHidden: (el, hidden) => { el.hidden = hidden; },
        teamCard: mon => mon?.name || "",
        battleSheet: mon => mon.name,
        setBandHtml(el, html) { el.html = html; return true; },
        fitSheets: () => 1,
    });
    return {
        snapshot(playerMons, mons = [{ name: "X", id: 25, pid: 40, active: true }]) {
            renderTeams({ game: "POKEMON B2", battleType: "trainer", playerMons, mons });
        },
        interact(side, index, event = "click") {
            const card = { dataset: { side, i: index } };
            bandEls[side].handlers[event]?.({ target: { closest: selector => selector === ".tb-card[data-i]" ? card : null } });
        },
        sheets() {
            return Object.values(bandEls).map(el => el.children[1].html);
        },
    };
}

const a = { name: "A", id: 7, pid: 10, label: "1", hpCur: 20 };
const b = { name: "B", id: 7, pid: 11, label: "2", hpCur: 20 };
const x = { name: "X", id: 25, pid: 40, active: true };
const y = { name: "Y", id: 52, pid: 41, active: true };

test("a switch replaces the pinned sheet even when both Pokémon have the same species", () => {
    const ui = battleUi();
    ui.snapshot([{ ...a, active: true }, b]);
    ui.interact("player", 0);
    ui.snapshot([a, { ...b, active: true }]);
    assert.deepEqual(ui.sheets(), ["B", "X"]);
});

test("HP changes leave the pin in place and the normal click can clear it", () => {
    const ui = battleUi();
    ui.snapshot([{ ...a, active: true }, b]);
    ui.interact("player", 1);
    ui.snapshot([{ ...a, active: true, hpCur: 10 }, { ...b }]);
    assert.deepEqual(ui.sheets(), ["B", "X"]);
    ui.interact("player", 1);
    assert.deepEqual(ui.sheets(), ["A", "X"]);
});

test("switching clears the old hover even if one snapshot has no active Pokémon", () => {
    const ui = battleUi();
    ui.snapshot([{ ...a, active: true }, b]);
    ui.interact("player", 0, "pointerover");
    ui.interact("player", 0, "pointermove");
    ui.snapshot([a, b]);
    assert.deepEqual(ui.sheets(), ["A", "X"]);
    ui.snapshot([a, { ...b, active: true }]);
    ui.interact("player", 0, "pointerover");
    assert.deepEqual(ui.sheets(), ["B", "X"]);
    ui.interact("player", 0, "pointermove");
    assert.deepEqual(ui.sheets(), ["A", "X"]);
});

test("a double battle keeps both sheets while the mouse rests on an active Pokémon", () => {
    for (const event of ["pointermove", "click"]) {
        const ui = battleUi();
        const party = [{ ...a, active: true }, { ...b, active: true }, { name: "C", id: 9, pid: 12 }];
        ui.snapshot(party, [x, y]);
        assert.deepEqual(ui.sheets(), ["AB", "XY"]);
        ui.interact("opponent", 1, event);
        assert.deepEqual(ui.sheets(), ["AB", "XY"]);
        ui.interact("player", 2, event);
        assert.equal(ui.sheets()[0], "C");
    }
});

test("an opponent switch clears only the selection on the opponent side", () => {
    const ui = battleUi();
    ui.snapshot([{ ...a, active: true }, b], [x, { ...y, active: false }]);
    ui.interact("player", 1);
    ui.interact("opponent", 0, "pointerover");
    ui.interact("opponent", 0, "pointermove");
    ui.snapshot([{ ...a, active: true }, b], [{ ...x, active: false }, y]);
    assert.deepEqual(ui.sheets(), ["B", "Y"]);
    ui.interact("player", 1);
    assert.deepEqual(ui.sheets(), ["A", "Y"]);
    ui.interact("opponent", 1);
    ui.snapshot([{ ...a, active: true }, b], [x, { ...y, active: false }]);
    assert.deepEqual(ui.sheets(), ["A", "X"]);
});
