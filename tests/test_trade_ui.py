import shutil
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

SCRIPT = r"""
const fs = require("node:fs"), vm = require("node:vm"), assert = require("node:assert/strict");
const src = fs.readFileSync(process.argv.at(-1), "utf8");
let html, sent, asked = 0;
const trade = {id: "t", me: "m", offers: {}, ready: [], done: [], phase: "done", savePending: true, revision: 3, resolution: "proof"};
const ctx = {tradePanel: {trade, session: "s", peer: "p"}, activePeer: "p", coop: {sessions: []}, $: () => ({}),
  update: (id, text) => html = text, action: (label, key, id) => key + "#" + id, renderText: x => x, tr: x => x, safe: x => x, I18N: null, dialog: {open: true},
  pklabConfirm: async () => (asked++, false), coopApi: async (key, args) => { sent = {key, args}; return {trade}; }};
vm.runInNewContext(src.slice(src.indexOf("    function tradeText("), src.indexOf("    async function coopAction(")), ctx);
(async () => {
  ctx.renderTrade();
  assert.match(html, /Sauvegarde dans le jeu/);
  assert.match(html, /coop_trade_confirm#t/);
  assert.match(html, /coop_trade_waive#t/);
  await ctx.tradeAction("coop_trade_confirm", "t");
  assert.equal(sent, undefined);
  assert.equal(asked, 1);
  await ctx.tradeAction("coop_trade_confirm", "other");
  assert.equal(asked, 1);
  ctx.pklabConfirm = async () => true;
  await ctx.tradeAction("coop_trade_waive", "t");
  assert.equal(JSON.stringify(sent), JSON.stringify({key: "trade_resolve", args: {session: "s", peer: "p", trade: "t", revision: 3, proof: "proof", decision: "waive"}}));
  trade.offers.m = {kind: "money", count: 5, name: "5"};
  ctx.renderTrade();
  assert.match(html, /coop_trade_confirm#t/);
  assert.doesNotMatch(html, /coop_trade_waive/);
  sent = undefined;
  trade.resolution = null;
  ctx.renderTrade();
  assert.doesNotMatch(html, /coop_trade_confirm/);
  await ctx.tradeAction("coop_trade_confirm", "t");
  assert.equal(sent, undefined);
  console.log("ok");
})().catch(error => { console.error(error); process.exit(1); });
"""


@unittest.skipUnless(shutil.which("node"), "node absent")
class TradeUiTests(unittest.TestCase):
    def test_save_pending_resolution_needs_proof_and_confirmation(self):
        result = subprocess.run(["node", "-", str(ROOT / "data" / "social.js")], input=SCRIPT, text=True,
                                capture_output=True, timeout=60, encoding="utf-8")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), "ok")


if __name__ == "__main__":
    unittest.main()
