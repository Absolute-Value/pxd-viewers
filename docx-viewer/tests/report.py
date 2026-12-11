"""Print problems per document from a results.jsonl. usage: python3 -I report.py RESULTS [--all]"""
import json, sys
sys.path.insert(0, __import__("os").path.dirname(__file__))
from run import problems
for line in open(sys.argv[1]):
    r = json.loads(line)
    ps = problems(r)
    if not ps and "--all" not in sys.argv:
        continue
    print(f"== {r['name']}  pages={r.get('pages')} lo={r.get('lo')} {ps}")
    if r.get("rc"): print("   convert:", r.get("stderr"))
    if r.get("fatal"): print("   fatal:", r["fatal"])
    for e in r.get("errors") or []: print("   js:", e)
    if "text-missing" in ps or "text-extra" in ps:
        print(f"   text exp={r.get('expChars')} got={r.get('gotChars')} missing={r.get('missing')} extra={r.get('extra')} paras={r.get('missingParas')}")
    for k in ("overflow", "overlap", "positioned", "tableBreak", "horiz"):
        if r.get(k + "N"): print(f"   {k} x{r[k+'N']}: {r[k][:2]}")
    for a in r.get("asserts") or []:
        if not a["ok"]: print(f"   FAIL {a['desc']}  {a['err'] or ''}")
