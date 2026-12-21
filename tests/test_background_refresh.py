from pathlib import Path
import shutil
import subprocess
import unittest


HTML = (Path(__file__).resolve().parents[1] / "pklab.html").read_text("utf8")


class BackgroundRefresh(unittest.TestCase):
    def test_hidden_battle_keeps_alerts_without_rendering(self):
        body = HTML.split("const poll = guardedRefresh(", 1)[1].split("let lastCheatsKey", 1)[0]
        self.assertIn("if (document.hidden)", body)
        hidden = body.split("if (document.hidden)", 1)[1].split("return;", 1)[0]
        self.assertIn("checkForShinyAlert(data.mons)", hidden)
        self.assertNotIn("renderColumn(", hidden)
        self.assertLess(body.index("if (document.hidden)"), body.index("renderColumn("))

    @unittest.skipUnless(shutil.which("node"), "Node.js")
    def test_shiny_schedule(self):
        start = HTML.index("function shiny4Tick(")
        source = HTML[start:HTML.index("\n}", start) + 2]
        subprocess.run(["node"], input=(source + """
const assert = require("node:assert/strict");
let calls = 0, now = 0, shiny4Next = 4200, shiny4Active = false;
const document = {hidden:false}, shiny4Refresh = () => calls++;
Date.now = () => now;
for (now = 700; now <= 4200; now += 700) shiny4Tick();
assert.equal(calls, 1);
document.hidden = true;
shiny4Tick();
assert.equal(calls, 1);
shiny4Active = true;
shiny4Tick();
assert.equal(calls, 2);
""").encode(), check=True, timeout=10)
