"""Synthetic account data only. Run with Playwright and Google Chrome."""
import os
from pathlib import Path
import time
import unittest

from playwright.sync_api import sync_playwright


class Rings(unittest.TestCase):
    def test_accounts(self):
        now = int(time.time())
        teams = ["claude", "codex", "claude2"]

        def account(used):
            return dict(at=now, limits=[dict(kind="week", used=used, resets=now + 7200),
                                        dict(kind="session", used=6, resets=now + 900)])

        plan = dict(now="Die Teams prüfen den neuen Stand.", goal="Kapazitäten gleichmäßig nutzen.",
                    steps=[dict(when=label, do="Arbeit nach Bedarf verteilen.") for label in
                           ["Über 20 Punkte", "Ab 10 Punkten", "Ausgeglichen", "Codex vorn"]],
                    areas=[dict(team=t, area=a, note="In Arbeit") for t, a in
                           zip(teams, ["System", "Werkzeuge", "Anwendungen"])])
        usage = dict(**account(52), codex=account(41), claude2=account(100), balance=plan)
        agents = [dict(id=t, name=n, team=t, working=True, last=now, said="Prüfung abgeschlossen.")
                  for t, n in zip(teams, ["anyOS Master", "Codex Tools", "Claude 2"])]
        messages = [dict(n=i, agent=a["id"], text=a["said"], time=now) for i, a in enumerate(agents, 1)]
        errors = []
        with sync_playwright() as pw:
            browser = pw.chromium.launch(channel="chrome")
            page = browser.new_page()
            page.on("pageerror", lambda error: errors.append(str(error)))
            def route(request):
                url = request.request.url
                if "/api/chat?" in url:
                    request.fulfill(json=dict(usage=usage, available=True, run="sample", ready=True,
                                              latest=3, agents=agents, messages=[] if "after=" in url else messages))
                elif url.startswith("https://preview.test/") and url.split("/")[-1] in (
                        "index.html", "chat.css", "chat.js", "icons.js", "asks.js", "remote.js",
                        "awake.js", "talk.js", "release.js", "lab.js"):
                    request.fulfill(path=Path(__file__).with_name(url.split("/")[-1]))
                else:
                    request.abort()
            page.route("**/*", route)
            page.goto("https://preview.test/index.html#agents")
            page.wait_for_selector("#usage", timeout=5000)
            page.evaluate("clearTimeout(chat.timer); $('#awake').hidden=false; $('#asked').hidden=false; $('#asked').textContent='12'")
            self.assertEqual(page.locator(".who .team").all_text_contents(), ["Claude", "Codex", "Claude 2"])
            self.assertEqual(page.locator("#usage b").all_text_contents(), ["64"])
            arcs = page.eval_on_selector_all("#usage .used", "a => a.map(e => [e.style.strokeDasharray, e.style.strokeDashoffset].map(parseFloat))")
            self.assertEqual([[round(x) for x in arc] for arc in arcs], [[17, 0], [14, -17], [33, -31], [0, -64]])
            self.assertEqual(page.evaluate("getComputedStyle($('#usage .used[data-team=claude3]')).display"), "none")
            self.assertIn("Zusammen 64,33 %", page.locator("#usage").get_attribute("title"))
            self.assertEqual(page.locator("#agents .mark[data-team=claude2]").count(), 1)
            for width in (280, 320, 360, 375, 390, 430, 451, 540, 640, 641, 768, 960, 961, 1280):
                page.set_viewport_size(dict(width=width, height=800))
                page.evaluate("$('#awake').hidden=false")
                self.assertTrue(page.evaluate("""() => {
                    const row = document.querySelector('header .wrap');
                    return row.scrollWidth <= row.clientWidth &&
                        [...row.querySelectorAll('button:not([hidden]), #usage span:not([hidden])')]
                        .every(el => el.getBoundingClientRect().right <= innerWidth);
                }"""), width)
                if width not in (320, 390, 540, 1280):
                    continue
                for scheme in ("light", "dark"):
                    page.emulate_media(color_scheme=scheme)
                    if folder := os.getenv("RING_SCREENSHOTS"):
                        page.screenshot(path=Path(folder) / f"{width}-{scheme}-chat.png")
                    page.locator("#usage").click()
                    self.assertTrue(page.locator("#limits").is_visible())
                    self.assertTrue(page.evaluate("$('#limits').scrollWidth <= $('#limits').clientWidth"), width)
                    self.assertIn("Anwendungen", page.locator("#limits .assignments section").nth(2).inner_text())
                    self.assertEqual(page.locator("#limits li[aria-current] b").inner_text().split("Aktuell")[0].strip(), "Ab 10 Punkten")
                    if folder := os.getenv("RING_SCREENSHOTS"):
                        page.screenshot(path=Path(folder) / f"{width}-{scheme}.png")
                        page.locator("#limits .assignments").scroll_into_view_if_needed()
                        page.screenshot(path=Path(folder) / f"{width}-{scheme}-areas.png")
                        page.evaluate("$('#limits').scrollTop=0")
                    page.keyboard.press("Escape")
            page.evaluate("drawUsage({claude2:{at:1, limits:[{kind:'week',used:0}]}})")
            self.assertEqual(page.locator("#usage b").inner_text(), "0")
            page.evaluate("drawUsage({at:1,limits:[{kind:'week',used:10}]})")
            self.assertEqual(page.locator("#usage b").inner_text(), "10")
            self.assertEqual(page.eval_on_selector_all("#usage .used", "a => a.map(e => e.style.display)"), ["", "none", "none", "none"])
            page.evaluate("drawUsage(null)")
            self.assertFalse(page.locator("#usage").is_visible())
            self.assertFalse(errors)
            browser.close()
