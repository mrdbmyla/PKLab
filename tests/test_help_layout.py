from pathlib import Path
import unittest

from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / "github" / "docs"
if not DOCS.is_dir():
    DOCS = ROOT / "docs"
HELP = DOCS / "fr" / "help.html"


class HelpLayoutTests(unittest.TestCase):
    def test_sidebar_does_not_overlap_content_on_wide_desktop(self):
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(headless=True)
            page = browser.new_page(viewport={"width": 2000, "height": 1000})
            page.goto(HELP.as_uri(), wait_until="load")
            layout = page.evaluate("""() => {
                const sidebar = document.querySelector('.aide aside').getBoundingClientRect();
                const main = document.querySelector('.aide main');
                const contentLeft = main.getBoundingClientRect().left + parseFloat(getComputedStyle(main).paddingLeft);
                return {sidebarRight: sidebar.right, contentLeft};
            }""")
            browser.close()
        self.assertLessEqual(layout["sidebarRight"], layout["contentLeft"])


if __name__ == "__main__":
    unittest.main()
