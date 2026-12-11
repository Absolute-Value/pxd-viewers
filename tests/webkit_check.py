"""Run the same checks as check.js, but in WebKitGTK (the engine of the Linux
build; macOS uses WebKit too). Needs an X display (use xvfb-run).

usage: xvfb-run /usr/bin/python3.12 tests/webkit_check.py manifest.json out.jsonl
"""
import json
import os
import re
import sys
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("WebKit2", "4.1")
from gi.repository import GLib, Gtk, WebKit2  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = open(os.path.join(HERE, "check.js"), encoding="utf-8").read()
INSPECT = re.search(r"(function inspect\(\) \{.*?\n\})", SRC, re.S).group(1)
PRELUDE = re.search(r"const PRELUDE = `(.*?)`;", SRC, re.S).group(1)


def keep(s):
    return "".join(c for c in s if c.isalnum())


def compare(expected, rendered):
    from collections import Counter
    R = keep(rendered)
    ce, cr = Counter(expected["text"]), Counter(R)
    missing = sum(max(0, n - cr.get(c, 0)) for c, n in ce.items())
    extra = sum(max(0, n - ce.get(c, 0)) for c, n in cr.items())
    mp = [p[:40] for p in expected["paras"] if len(p) >= 4 and p not in R][:3]
    return {"expChars": len(expected["text"]), "gotChars": len(R), "missing": missing, "extra": extra, "missingParas": mp}


class Runner:
    def __init__(self, items, out):
        self.items = items
        self.out = open(out, "a")
        self.win = Gtk.OffscreenWindow()
        ucm = WebKit2.UserContentManager()
        ucm.add_script(WebKit2.UserScript.new(
            "window.__errs=[];addEventListener('error',e=>__errs.push(String(e.message)));"
            "addEventListener('unhandledrejection',e=>__errs.push(String(e.reason)));",
            WebKit2.UserContentInjectedFrames.TOP_FRAME, WebKit2.UserScriptInjectionTime.START, None, None))
        self.view = WebKit2.WebView.new_with_user_content_manager(ucm)
        s = self.view.get_settings()
        s.set_allow_file_access_from_file_urls(True)
        s.set_enable_write_console_messages_to_stdout(False)
        self.view.set_size_request(1100, 1200)
        self.win.add(self.view)
        self.win.show_all()
        self.i = -1
        self.next()

    def js(self, code, cb):
        def done(view, res):
            try:
                v = view.evaluate_javascript_finish(res)
                cb(v.to_string() if v is not None else None, None)
            except Exception as e:  # noqa: BLE001
                cb(None, str(e)[:200])
        self.view.evaluate_javascript(code, -1, None, None, None, done)

    def next(self):
        self.i += 1
        if self.i >= len(self.items):
            self.out.close()
            Gtk.main_quit()
            return
        self.item = self.items[self.i]
        self.res = {"name": self.item["name"], "engine": "webkitgtk"}
        self.t0 = time.time()
        # capture script errors through a global handler installed on load
        self.view.load_uri("file://" + self.item["html"])
        GLib.timeout_add(200, self.poll)

    def poll(self):
        if time.time() - self.t0 > 90:
            self.res["fatal"] = "timeout"
            self.finish()
            return False

        def got(v, err):
            if v == "1":
                self.res["layoutMs"] = int((time.time() - self.t0) * 1000)
                self.inspect()
            else:
                GLib.timeout_add(200, self.poll)
        self.js("document.body && document.body.dataset.ready === '1' ? '1' : '0'", got)
        return False

    def inspect(self):
        def got(v, err):
            if err or v is None:
                self.res["fatal"] = err or "inspect returned nothing"
                self.finish()
                return
            d = json.loads(v)
            text = d.pop("text")
            self.res["errors"] = d.pop("errs")
            self.res.update(d)
            self.res.update(compare(self.item["expected"], text))
            self.asserts()
        self.js(f"JSON.stringify(Object.assign(({INSPECT})(), {{errs: window.__errs || []}}))", got)

    def asserts(self):
        probe = os.environ.get("PROBE")
        if probe and "probe" not in self.res:
            def gotp(v, err):
                self.res["probe"] = v if v is not None else err
                self.asserts()
            self.js("(function(){" + PRELUDE + "\nreturn (" + probe + ");})()", gotp)
            return
        items = self.item.get("asserts") or []
        if not items:
            self.finish()
            return
        code = PRELUDE + "\nJSON.stringify(" + json.dumps([a[1] for a in items]) + ".map(js => { try { return [!!(0, eval)(js), null]; } catch (e) { return [false, String(e)]; } }))"

        def got(v, err):
            if v is None:
                self.res["asserts"] = [{"desc": a[0], "ok": False, "err": err} for a in items]
            else:
                self.res["asserts"] = [{"desc": a[0], "ok": ok, "err": e} for a, (ok, e) in zip(items, json.loads(v))]
            self.finish()
        self.js(code, got)

    def finish(self):
        self.res.setdefault("errors", [])
        self.out.write(json.dumps(self.res, ensure_ascii=False) + "\n")
        self.out.flush()
        GLib.idle_add(lambda: (self.next(), False)[1])


if __name__ == "__main__":
    items = json.load(open(sys.argv[1]))
    Runner(items, sys.argv[2])
    Gtk.main()
