import shutil
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

SCRIPT = r"""
const fs = require("node:fs"), vm = require("node:vm"), assert = require("node:assert/strict");
const src = fs.readFileSync(process.argv.at(-1), "utf8");
const part = (from, to) => src.slice(src.indexOf(from), src.indexOf(to, src.indexOf(from)));
const store = {usual: "C:/roms/a.gbc", ctr: "C:/roms/y.3ds"};
const row = (id, game, host, joined = true) => ({id, game, host, members: {me: {joined}, bob: {joined: true}}});
const ctx = {
  localStorage: {getItem: key => store[key] ?? null, setItem: (key, value) => { store[key] = value; }},
  coopGames: {CRYSTAL: {romKey: "usual"}, "POKEMON Y": {romKey: "ctr"}}, coopGameKey: "game", current: {me: "me"}, apartGame: game => game === "POKEMON Y",
  coop: {sessions: [row("soul", "CRYSTAL", "me"), row("coop", "CRYSTAL", "bob"), row("asked", "CRYSTAL", "bob", false),
    row("y1", "POKEMON Y", "me"), row("y2", "POKEMON Y", "me")]},
  fetch: async () => ({json: async () => ({path: "C:/roms/b.gbc"})}), coopApi: async () => ({game: "CRYSTAL"}),
};
vm.runInNewContext(part("    const partyRomKey", "    const partyLabel") + part("    async function chooseCoopRom(", "    const inviteLabel") +
  part("    function parties()", "    const savesNote") + ";this.partyRom = partyRom;", ctx);
(async () => {
  const [soul, coop, , y1] = ctx.coop.sessions;
  assert.deepEqual([...ctx.parties()].map(party => party.id), ["soul", "coop", "y1", "y2"]);
  assert.equal(ctx.savesTogether("CRYSTAL", ctx.partyRom(soul), "soul"), true);
  assert.equal(ctx.savesTogether("CRYSTAL", "c:\\ROMS\\A.gbc"), true);
  await ctx.chooseCoopRom("CRYSTAL", "soul");
  assert.equal(ctx.partyRom(soul), "C:/roms/b.gbc");
  assert.equal(ctx.partyRom(coop), "C:/roms/a.gbc");
  assert.equal(store.usual, "C:/roms/a.gbc");
  assert.equal(ctx.savesTogether("CRYSTAL", ctx.partyRom(soul), "soul"), false);
  await ctx.chooseCoopRom("CRYSTAL");
  assert.equal(store.usual, "C:/roms/b.gbc");
  assert.equal(ctx.partyRom(coop), "C:/roms/a.gbc");
  assert.equal(ctx.savesTogether("POKEMON Y", "C:/roms/copie.3ds", "y1"), true);
  assert.equal(ctx.partyRom(y1), "C:/roms/y.3ds");
  console.log("ok");
})().catch(error => { console.error(error); process.exit(1); });
"""


@unittest.skipUnless(shutil.which("node"), "node absent")
class PartiesUiTests(unittest.TestCase):
    def test_each_party_keeps_its_own_rom_and_shared_saves_are_known(self):
        result = subprocess.run(["node", "-", str(ROOT / "data" / "social.js")], input=SCRIPT, text=True,
                                capture_output=True, timeout=60, encoding="utf-8")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), "ok")


if __name__ == "__main__":
    unittest.main()
