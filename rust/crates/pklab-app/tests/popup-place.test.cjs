const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { resolve } = require("node:path");
const test = require("node:test");
const { runInNewContext } = require("node:vm");

const page = readFileSync(resolve(__dirname, "../../../../pklab.html"), "utf8");
const source = page.match(/^function showInfoPopover\(trigger\) \{[\s\S]+?^\}/m)[0];

function place({ trigger, band, natural = 260, height = 100 }) {
    const style = {};
    const popover = {
        style,
        hidden: true,
        get offsetWidth() { return Math.min(natural, parseFloat(style.maxWidth) || natural); },
        offsetHeight: height,
    };
    const show = runInNewContext(`${source}\nshowInfoPopover`, {
        infoPopover: popover, infoPopoverTitle: {}, infoPopoverText: {},
        natureDescription: () => "", abilityDescription: () => "",
        window: { innerWidth: 1920, innerHeight: 1009 },
    });
    show({
        dataset: { infoKind: "nature", infoName: "Modeste" },
        getBoundingClientRect: () => trigger,
        closest: selector => selector === ".tb-band" && band ? { getBoundingClientRect: () => band } : null,
    });
    const left = parseFloat(style.left);
    return { left, right: left + popover.offsetWidth, hidden: popover.hidden };
}

test("the nature popup of my team stays beside the game", () => {
    const box = place({ trigger: { left: 640, right: 700, top: 400, bottom: 420 }, band: { left: 400, right: 687 } });
    assert.equal(box.hidden, false);
    assert.ok(box.left >= 400 && box.right <= 687, JSON.stringify(box));
});

test("the nature popup of the foe stays beside the game", () => {
    const box = place({ trigger: { left: 1640, right: 1700, top: 400, bottom: 420 }, band: { left: 1632, right: 1920 } });
    assert.ok(box.left >= 1632 && box.right <= 1920, JSON.stringify(box));
});

test("a narrow band narrows the popup instead of covering the game", () => {
    const box = place({ trigger: { left: 420, right: 460, top: 400, bottom: 420 }, band: { left: 400, right: 560 } });
    assert.ok(box.left >= 400 && box.right <= 560, JSON.stringify(box));
});

test("a popup opened from a page keeps its usual place", () => {
    const box = place({ trigger: { left: 900, right: 960, top: 400, bottom: 420 } });
    assert.equal(box.left, 900);
    assert.equal(box.right, 1160);
});
