import re
from pathlib import Path
from playwright.sync_api import expect, sync_playwright

root = Path(__file__).resolve().parents[4]
out = root / "_3dstest" / "panneau"
out.mkdir(parents=True, exist_ok=True)
html = (root / "pklab.html").read_text(encoding="utf-8")
styles = "".join(re.findall(r"<style\b[^>]*>.*?</style>", html, re.S))
with sync_playwright() as pw:
    browser = pw.chromium.launch(headless=True)
    page = browser.new_page(offline=True, viewport={"width": 1280, "height": 720})
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.set_content(f'<html lang="fr">{styles}<body><div id="embeddedMenuBar"><button class="dsm-menu-label">Menu</button></div></body></html>')
    page.evaluate("""() => {
        const ds = {A:88,B:90,X:83,Y:65,L:81,R:87,Start:13,Select:8,Up:38,Down:40,Left:37,Right:39};
        const ctr = {...ds, CircleUp:38,CircleDown:40,CircleLeft:37,CircleRight:39,Up:84,Down:71,Left:70,Right:72};
        const pad3ds = {A:'East',B:'South',X:'North',Y:'West',L:'LeftTrigger',R:'RightTrigger',Start:'Start',Select:'Select'};
        const pad = {...pad3ds};
        for(const d of ['Up','Down','Left','Right']) {
            pad3ds[d]='DPad'+d; pad3ds['Circle'+d]='Stick'+d; pad[d]=['DPad'+d,'Stick'+d];
        }
        const screens = {ScreenSizing:0,ScreenLayout:0,ScreenRotation:0,ScreenGap:0};
        window.state={ok:true,model:'ds',on3ds:true,settings:{ds,ctr,pad,pad3ds,gb:ds,screens,screens3ds:screens,shortcuts:{}},
            preview:[{top:true,x:60,y:0,width:120,height:80},{top:false,x:60,y:80,width:120,height:80}]};
        window.live={pads:[],held:[]}; window.posts=[];
        window.fetch=async (url,opt) => {
            if(opt.body) posts.push(JSON.parse(opt.body));
            return {json:async()=>url.endsWith('pads') ? live : state};
        };
    }""")
    page.add_script_tag(path=str(root / "rust/crates/pklab-app/src/panel.js"))

    def show():
        page.evaluate("document.querySelector('.dsm-menu-label').click()")
        expect(page.locator("#gamePanel")).to_be_visible()

    def spot(name):
        return page.locator(f'#gamePanel [data-spot="{name}"]')

    def capture(name):
        assert page.evaluate("Array.from(document.querySelectorAll('#gamePanel .gp-body,#gamePanel .tm-card')).every(e=>e.scrollWidth<=e.clientWidth+1)")
        page.locator("#gamePanel .tm-card").screenshot(path=out / f"{name}.png")

    show()
    expect(spot("tab-pad")).to_be_visible(timeout=1500)
    page.evaluate("live.pads=['DualSense Wireless Controller']")
    expect(page.locator(".gp-pads")).to_contain_text("DualSense")
    expect(spot("pad3ds-A-0")).to_have_accessible_name("A, Manette : Rond")
    expect(spot("pad3ds-A-0").locator("svg g circle")).to_be_visible()
    page.evaluate("live.held=['DPadUp']")
    expect(spot("pad3ds-Up-0")).to_have_class(re.compile("down"))
    page.evaluate("live.held=[];live.pads=[]")
    expect(page.locator(".gp-pads")).to_contain_text("non connectée")
    page.evaluate("live.pads=['DualSense Wireless Controller']")
    expect(page.locator(".gp-pads")).to_contain_text("DualSense")
    for ctr in (True, False):
        if not ctr:
            page.keyboard.press("Escape")
            page.evaluate("state.on3ds=false;live.pads=['Xbox Wireless Controller']")
            show()
            expect(page.locator(".gp-pads")).to_contain_text("Xbox")
            expect(spot("pad-A-0")).to_have_text("B")
        for tab in ("pad", "key", "shortcuts", "screens"):
            spot("tab-" + tab).click()
            capture(("3ds-" if ctr else "ds-") + tab)
        spot("tab-pad").click()
        if ctr:
            spot("pad3ds-CircleUp-0").click()
            capture("capture")
            page.keyboard.press("Escape")
            expect(spot("pad3ds-CircleUp-0")).to_be_focused()
            spot("pad3ds-CircleUp-0").click()
            page.evaluate("live.held=['StickDown']")
            page.wait_for_function("posts.length===1")
            assert page.evaluate("posts[0].button==='CircleUp' && posts[0].input==='StickDown'")
            page.evaluate("live.held=[]")
            spot("move-cross").click()
            page.wait_for_function("posts.some(p=>p.mode==='cross')")
            spot("tab-key").click()
            spot("ctr-Up-0").click()
            page.keyboard.press("j")
            page.wait_for_function("posts.some(p=>p.part==='ctr' && p.code===74)")
            page.evaluate("Object.defineProperty(navigator,'platform',{value:'Linux x86_64', configurable:true})")
            for digit, key, legacy in [(1, "&", 55), (2, "é", 0), (6, "-", 189), (0, "à", 0)]:
                spot("ctr-Up-0").click()
                page.evaluate("""args => dispatchEvent(new KeyboardEvent('keydown', args))""",
                              {"key": key, "code": f"Digit{digit}", "keyCode": legacy})
                assert page.evaluate("posts.at(-1).code") == 48 + digit
            page.evaluate("delete navigator.platform")
            spot("tab-key").focus()
            page.keyboard.press("ArrowRight")
            expect(spot("tab-shortcuts")).to_be_focused()
            spot("shortcut-save-key").click()
            page.keyboard.press("x")
            expect(spot("cancel")).to_be_focused()
            page.keyboard.press("Escape")
            expect(spot("shortcut-save-key")).to_be_focused()
            assert page.evaluate("!posts.some(p=>p.shortcut==='save')")
    page.evaluate("document.documentElement.dataset.fond='clair'")
    page.set_viewport_size({"width": 1920, "height": 1080})
    capture("clair")
    page.set_viewport_size({"width": 370, "height": 620})
    for tab in ("pad", "key", "shortcuts", "screens"):
        spot("tab-" + tab).click()
        capture("etroit-" + tab)
    page.keyboard.press("Escape")
    page.evaluate("state.model='gb';live.pads=[]")
    show()
    expect(spot("tab-screens")).to_have_count(0)
    for language, label in (("en", "Controller"), ("es", "Mando")):
        page.keyboard.press("Escape")
        page.evaluate("lang=>document.documentElement.lang=lang", language)
        show()
        expect(spot("tab-pad")).to_have_text(label)
    assert not errors, errors
    browser.close()
print("Panel OK")
