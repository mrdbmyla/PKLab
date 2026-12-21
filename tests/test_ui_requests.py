from pathlib import Path
import shutil
import subprocess
import unittest


ROOT = Path(__file__).resolve().parents[1]
HTML = (ROOT / "pklab.html").read_text("utf8")


class UiRequests(unittest.TestCase):
    def test_guarded_readers_and_coop_timeout(self):
        for name in ("poll", "refreshCheats", "refreshMinimap", "refreshSpeed", "shiny4Refresh"):
            self.assertTrue(f"const {name} = guardedRefresh(" in HTML, name)
        self.assertEqual(HTML.count('fetch("/api/fast-forward", { cache:'), 1)
        social = (ROOT / "data/social.js").read_text("utf8")
        coop = social.split("async function coopApi(", 1)[1].split("const result", 1)[0]
        self.assertIn("AbortSignal.timeout(6500)", coop)

    @unittest.skipUnless(shutil.which("node"), "Node.js")
    def test_one_request_invalidation_and_failure_recovery(self):
        start = HTML.index("function guardedRefresh(")
        source = HTML[start:HTML.index("\n}", start) + 2]
        subprocess.run(["node"], input=(source + """
const assert = require("node:assert/strict");
let detectGeneration = 0, calls = 0, release, applied = 0;
const refresh = guardedRefresh(async current => {
    calls++;
    await new Promise(resolve => { release = resolve; });
    if (current()) applied++;
});
(async () => {
    for (const change of [() => detectGeneration++, () => refresh.invalidate(), () => {}]) {
        const one = refresh(), two = refresh();
        change();
        release();
        await Promise.all([one, two]);
    }
    assert.deepEqual([calls, applied], [3, 1]);
    const fail = guardedRefresh(async () => { calls++; throw Error("offline"); });
    await assert.rejects(fail());
    await assert.rejects(fail());
    assert.equal(calls, 5);
})();
""").encode(), check=True, timeout=10)
