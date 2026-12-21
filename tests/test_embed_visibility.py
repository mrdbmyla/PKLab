from pathlib import Path
import unittest


class EmbedVisibility(unittest.TestCase):
    def test_skip_card_mutations_but_keep_mixed_batches(self):
        html = (Path(__file__).resolve().parents[1] / "pklab.html").read_text("utf8")
        observer = html.rsplit("const soon =", 1)[1].split("</script>", 1)[0]
        self.assertIn("records.some(", observer)
        self.assertIn('!target.closest("#columns, #statusText, #speedWrap .sp-val', observer)
        self.assertIn("observe(document.body", observer)
        self.assertIn('["hidden", "open", "class", "style"]', observer)
        self.assertIn("childList: true", observer)
        self.assertNotIn("#socialDialog", observer)
