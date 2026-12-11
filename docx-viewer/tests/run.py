"""Run the viewer over a folder of .docx files and check every result.

usage: python3 -I tests/run.py DOCX_DIR WORK_DIR [--lo PDF_DIR] [--jobs 4] [--shots]
Writes WORK_DIR/results.jsonl and prints a summary.
"""
import argparse
import json
import os
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from expected_text import extract  # noqa: E402

BIN = os.path.join(HERE, "..", "target", "release", "docx-viewer")


def convert(path, html):
    t0 = time.time()
    try:
        p = subprocess.run([BIN, "--html", html, path], capture_output=True, timeout=120)
        err = p.stderr.decode("utf-8", "replace").strip()[-300:]
        return p.returncode, err, int((time.time() - t0) * 1000)
    except subprocess.TimeoutExpired:
        return -1, "TIMEOUT", 120000


def lo_pages(pdf_dir, name):
    if not pdf_dir:
        return None
    pdf = os.path.join(pdf_dir, os.path.splitext(name)[0] + ".pdf")
    if not os.path.exists(pdf):
        return None
    try:
        out = subprocess.run(["pdfinfo", pdf], capture_output=True, timeout=30).stdout.decode()
        for line in out.splitlines():
            if line.startswith("Pages:"):
                return int(line.split()[1])
    except Exception:
        return None
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("docs")
    ap.add_argument("work")
    ap.add_argument("--lo")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--shots", action="store_true")
    ap.add_argument("--only", nargs="*")
    ap.add_argument("--asserts")
    a = ap.parse_args()
    os.makedirs(os.path.join(a.work, "html"), exist_ok=True)
    os.makedirs(os.path.join(a.work, "shots"), exist_ok=True)
    names = sorted(n for n in os.listdir(a.docs) if n.lower().endswith(".docx"))
    if a.only:
        names = [n for n in names if any(o in n for o in a.only)]

    pre = {}
    asserts = json.load(open(a.asserts)) if a.asserts else {}

    def prep(name):
        path = os.path.join(a.docs, name)
        html = os.path.join(a.work, "html", name + ".html")
        rec = {"name": name}
        try:
            rec["expected"] = extract(path)
        except Exception as e:
            rec["expected"] = {"paras": [], "text": ""}
            rec["expectedError"] = str(e)[:200]
        rc, err, ms = convert(path, html)
        rec.update(rc=rc, stderr=err, convertMs=ms, html=os.path.abspath(html))
        rec["lo"] = lo_pages(a.lo, name)
        if asserts.get(os.path.splitext(name)[0]) is not None:
            rec["asserts"] = asserts[os.path.splitext(name)[0]]
        if a.shots:
            rec["shot"] = os.path.abspath(os.path.join(a.work, "shots", name))
        return rec

    with ThreadPoolExecutor(a.jobs) as ex:
        for rec in ex.map(prep, names):
            pre[rec["name"]] = rec

    ok_items = [r for r in pre.values() if r["rc"] == 0]
    chunks = [ok_items[i::a.jobs] for i in range(a.jobs)]
    out_path = os.path.join(a.work, "browser.jsonl")
    if os.path.exists(out_path):
        os.remove(out_path)
    procs = []
    for i, ch in enumerate(chunks):
        mf = os.path.join(a.work, f"manifest{i}.json")
        with open(mf, "w") as f:
            json.dump([{k: r[k] for k in ("name", "html", "expected", "asserts") if k in r} | ({"shot": r["shot"]} if "shot" in r else {}) for r in ch], f)
        procs.append(subprocess.Popen(["node", os.path.join(HERE, "check.js"), mf, out_path]))
    for p in procs:
        p.wait()

    results = []
    browser = {}
    if os.path.exists(out_path):
        for line in open(out_path):
            try:
                d = json.loads(line)
                browser[d["name"]] = d
            except Exception:
                pass
    for name in names:
        r = pre[name]
        b = browser.get(name, {})
        rec = {k: v for k, v in r.items() if k not in ("expected", "html", "shot", "asserts")}
        rec.update(b)
        results.append(rec)
    with open(os.path.join(a.work, "results.jsonl"), "w") as f:
        for r in results:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    summarize(results)


def problems(r):
    p = []
    if r.get("rc") != 0:
        p.append("convert-fail")
    if r.get("fatal"):
        p.append("layout-fatal")
    if r.get("errors"):
        p.append("js-error")
    exp = r.get("expChars") or 0
    if exp and r.get("missing", 0) > max(2, exp * 0.002):
        p.append("text-missing")
    if exp and r.get("extra", 0) > max(5, exp * 0.01):
        p.append("text-extra")
    for k in ("overflow", "overlap", "positioned", "tableBreak", "horiz"):
        if r.get(k + "N"):
            p.append(k)
    lo, pg = r.get("lo"), r.get("pages")
    if lo and pg and abs(lo - pg) > max(1, lo * 0.2):
        p.append("pagecount")
    if any(not x["ok"] for x in r.get("asserts") or []):
        p.append("assert-fail")
    if r.get("convertMs", 0) + r.get("layoutMs", 0) > 15000:
        p.append("slow")
    return p


def summarize(results):
    from collections import Counter
    c = Counter()
    clean = 0
    for r in results:
        ps = problems(r)
        if not ps:
            clean += 1
        c.update(ps)
    print(f"documents: {len(results)}  clean: {clean}")
    for k, v in c.most_common():
        print(f"  {k:14s} {v}")


if __name__ == "__main__":
    main()
