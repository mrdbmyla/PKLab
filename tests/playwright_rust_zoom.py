from pathlib import Path

from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[1]
ZOOM = (ROOT / "rust" / "crates" / "pklab-app" / "src" / "zoom.js").read_text(encoding="utf-8")


def main():
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True)
        page = browser.new_page()
        page.route("http://pklab.test/**", lambda route: route.fulfill(status=200, content_type="text/html", body="<html><body></body></html>"))
        page.add_init_script("window.__zoomMessages = []; window.ipc = {postMessage: value => window.__zoomMessages.push(value)};" + ZOOM)
        page.goto("http://pklab.test/")
        assert page.evaluate("window.__zoomMessages") == ["pklab:zoom:1"]
        page.keyboard.press("Control+Equal")
        page.keyboard.press("Control+Shift+Equal")
        assert page.evaluate("window.__zoomMessages.slice(-2)") == ["pklab:zoom:1.1", "pklab:zoom:1.2"]
        page.keyboard.press("Control+Minus")
        page.keyboard.down("Control")
        page.mouse.wheel(0, -100)
        page.keyboard.up("Control")
        assert page.evaluate("window.__zoomMessages.slice(-2)") == ["pklab:zoom:1.1", "pklab:zoom:1.2"]
        page.keyboard.press("Control+0")
        assert page.evaluate("window.__zoomMessages.at(-1)") == "pklab:zoom:1"

        def layout_key(key, code):
            return page.evaluate("""args => dispatchEvent(new KeyboardEvent('keydown',
                {...args, ctrlKey: true, cancelable: true}))""", {"key": key, "code": code})

        assert not layout_key("-", "Digit6")
        assert page.evaluate("window.__zoomMessages.at(-1)") == "pklab:zoom:0.9"
        assert not layout_key("+", "BracketRight")
        assert page.evaluate("window.__zoomMessages.at(-1)") == "pklab:zoom:1"
        for _ in range(15):
            page.keyboard.press("Control+Equal")
        assert page.evaluate("window.__zoomMessages.at(-1)") == "pklab:zoom:2"
        for _ in range(20):
            page.keyboard.press("Control+Minus")
        assert page.evaluate("window.__zoomMessages.at(-1)") == "pklab:zoom:0.5"
        page.reload()
        assert page.evaluate("window.__zoomMessages.at(-1)") == "pklab:zoom:0.5"
        browser.close()


if __name__ == "__main__":
    main()
