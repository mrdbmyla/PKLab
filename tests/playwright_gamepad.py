import unittest

from playwright.sync_api import expect, sync_playwright
from playwright_library import ORIGIN, respond


class GamepadNavigation(unittest.TestCase):
    def setUp(self):
        self.pw = sync_playwright().start()
        self.browser = self.pw.chromium.launch(headless=True)
        self.page = self.browser.new_page(viewport={"width": 1920, "height": 1009}, offline=True)
        self.page.route("**/*", respond)
        self.page.add_init_script("""{
            for (const [k,v] of Object.entries({welcomed:1,langChosen:1,lang:'fr',seenVersion:'1.0.7'}))
                localStorage.setItem('pklab.'+k,v);
            window.pad = {mapping:'standard', connected:true, buttons:Array.from({length:17},()=>({pressed:false})), axes:[0,0,0,0]};
            Object.defineProperty(navigator, 'getGamepads', {value:()=>[window.pad]});
            window.padFocus = true;
            document.hasFocus = () => window.padFocus;
        }""")
        self.page.goto(ORIGIN + "/pklab.html")
        expect(self.page.locator("#libraryScreen")).to_be_visible()
        expect(self.page.locator("#majGate")).to_be_hidden(timeout=15000)
        self.page.evaluate("window.dispatchEvent(new Event('gamepadconnected'))")
        self.page.wait_for_timeout(100)

    def tearDown(self):
        self.browser.close()
        self.pw.stop()

    def press(self, button, duration=100):
        self.page.evaluate("(b) => pad.buttons[b].pressed = true", button)
        self.page.wait_for_timeout(duration)
        self.page.evaluate("(b) => pad.buttons[b].pressed = false", button)
        self.page.wait_for_timeout(100)

    def test_cards_activation_and_focus_gate(self):
        cards = self.page.locator(".lib-card")
        cards.nth(0).focus()
        self.press(15)
        expect(cards.nth(1)).to_be_focused()
        self.page.screenshot(path="C:/Users/xKiiN/AppData/Local/Temp/opencode/gamepad-focus.png")
        self.page.evaluate("window.clicked = 0; document.activeElement.addEventListener('click', () => window.clicked++)")
        self.press(0)
        self.assertEqual(self.page.evaluate("window.clicked"), 1)
        cards.nth(0).focus()
        self.page.evaluate("window.padFocus = false")
        self.press(15)
        expect(cards.nth(0)).to_be_focused()

    def test_dialog_and_text_input(self):
        self.page.evaluate("""() => {
            let d = document.createElement('div');
            d.setAttribute('role','dialog'); d.setAttribute('aria-modal','true');
            d.style.cssText = 'position:fixed;z-index:99999;top:100px;left:100px;background:white';
            d.innerHTML = '<input id="padInput"><button id="padButton">OK</button>';
            document.body.append(d);
            d.addEventListener('keydown', e => { if (e.key === 'Escape') d.remove(); });
            document.querySelector('#padInput').focus();
        }""")
        self.press(15)
        expect(self.page.locator("#padInput")).to_be_focused()
        self.press(1)
        expect(self.page.locator("#padInput")).to_have_count(0)

    def test_deadzone_repeat_and_nonstandard(self):
        cards = self.page.locator(".lib-card")
        cards.nth(0).focus()
        self.page.evaluate("pad.axes[0] = 0.3")
        self.page.wait_for_timeout(200)
        expect(cards.nth(0)).to_be_focused()
        self.page.evaluate("pad.axes[0] = 1")
        self.page.wait_for_timeout(650)
        self.page.evaluate("pad.axes[0] = 0")
        self.assertGreater(self.page.evaluate("[...document.querySelectorAll('.lib-card')].indexOf(document.activeElement)"), 1)
        cards.nth(0).focus()
        self.page.evaluate("pad.mapping = ''")
        self.press(15)
        expect(cards.nth(0)).to_be_focused()

    def test_focus_stays_inside_dialog(self):
        self.page.evaluate("""() => {
            let d = document.createElement('div');
            d.setAttribute('role','dialog'); d.setAttribute('aria-modal','true');
            d.style.cssText = 'position:fixed;z-index:99999;top:100px;left:100px;background:white';
            d.innerHTML = '<button id="padFirst">A</button><button id="padSecond">B</button>';
            document.body.append(d);
            d.querySelector('button').focus();
        }""")
        self.press(15)
        expect(self.page.locator("#padSecond")).to_be_focused()
        self.press(15)
        expect(self.page.locator("#padSecond")).to_be_focused()

    def test_existing_dialog_escape(self):
        self.page.evaluate("() => { s4InfoAsk(); }")
        self.page.locator("#s4InfoCancel").focus()
        self.press(1)
        expect(self.page.locator("#s4Info")).to_be_hidden()


if __name__ == "__main__":
    unittest.main()
