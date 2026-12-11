// Layout checker: loads rendered HTML files in Chromium and reports problems.
// usage: node check.js manifest.json out.jsonl
// manifest: [{name, html, expected: {paras, text}, shot?: "path-prefix"}]
const fs = require("fs");
const { chromium } = require("playwright");

// Runs inside the page after pagination has finished.
function inspect() {
  const PX = 96 / 72;
  const out = { pages: 0, overflow: [], overlap: [], positioned: [], tableBreak: [], horiz: [], emptyPages: 0, text: "" };
  const pages = [...document.querySelectorAll("#pages > .page")];
  out.pages = pages.length;
  const allowedAbs = (el) => el.matches(".content, .page > .hdr, .page > .ftr, .fnarea, .pgborder, .anc, .crop img, .crop, .gch, .shpwrap > svg, .shpwrap > .txbx");
  const desc = (el) => {
    const t = (el.textContent || "").replace(/\s+/g, " ").trim().slice(0, 50);
    return el.tagName.toLowerCase() + "." + (el.className || "") + " «" + t + "»";
  };
  pages.forEach((page, pi) => {
    const pr = page.getBoundingClientRect();
    const content = page.querySelector(".content");
    const cr = content.getBoundingClientRect();
    const fn = content.querySelector(".fnarea");
    const limit = cr.bottom - (fn ? fn.offsetHeight : 0);
    const flows = [...content.querySelectorAll(":scope > .flow")];
    let blocks = 0;
    for (const flow of flows) {
      const multi = flow.classList.contains("mc");
      const kids = [...flow.children];
      blocks += kids.length;
      kids.forEach((el, i) => {
        if (multi) return;
        const r = el.getBoundingClientRect();
        const padB = el.classList.contains("p") ? parseFloat(getComputedStyle(el).paddingBottom) || 0 : 0;
        const onlyBlock = kids.length === 1 && flows.length === 1;
        if (r.bottom - padB > limit + 2 && !onlyBlock && !(i === 0 && flow === flows[0]))
          out.overflow.push({ page: pi + 1, by: Math.round((r.bottom - padB - limit) / PX), el: desc(el) });
        if (i > 0) {
          const pr2 = kids[i - 1].getBoundingClientRect();
          if (r.top < pr2.bottom - 2 && r.height > 0 && pr2.height > 0)
            out.overlap.push({ page: pi + 1, by: Math.round((pr2.bottom - r.top) / PX), el: desc(el) });
        }
      });
    }
    if (!blocks && !page.querySelector(".hdr .p, .ftr .p")) out.emptyPages++;
    for (const el of page.querySelectorAll("*")) {
      const cs = getComputedStyle(el);
      if ((cs.position === "absolute" || cs.position === "fixed") && !allowedAbs(el)) out.positioned.push({ page: pi + 1, el: desc(el) });
    }
    for (const t of page.querySelectorAll("table.t")) {
      const tr = t.getBoundingClientRect();
      for (const row of t.rows) {
        const rr = row.getBoundingClientRect();
        if (rr.top < tr.top - 1 || rr.bottom > tr.bottom + 1 || rr.left < tr.left - 1 || rr.right > tr.right + 1) {
          out.tableBreak.push({ page: pi + 1, el: desc(row) });
          break;
        }
      }
    }
    for (const p of page.querySelectorAll(".flow .p")) {
      if (p.closest(".anc, .flt, .txbx")) continue;
      const r = p.getBoundingClientRect();
      if (r.width > 0 && (r.right > pr.right + 2 || r.left < pr.left - 2)) { out.horiz.push({ page: pi + 1, el: desc(p) }); }
    }
  });
  // visible body text (excluding generated labels, numbers, repeated rows, endnotes)
  const skip = ".lbl, .fnref, .enref, .fld-page, .fld-pages, .fld-secpages, .notenum, rt, .endnotes, tr[data-clone], .ph";
  const parts = [];
  for (const flow of document.querySelectorAll("#pages .flow")) {
    const w = document.createTreeWalker(flow, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => (n.parentElement.closest(skip) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
    });
    let n;
    while ((n = w.nextNode())) parts.push(n.data);
  }
  out.text = parts.join("");
  for (const k of ["overflow", "overlap", "positioned", "tableBreak", "horiz"]) out[k + "N"] = out[k].length, out[k] = out[k].slice(0, 3);
  return out;
}


const PRELUDE = `
window.PX = 96 / 72;
const flowNodes = (scope) => { const out = []; for (const root of document.querySelectorAll(scope || '#pages .flow')) { const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, { acceptNode: n => n.parentElement.closest('rt, tr[data-clone], .lbl') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT }); let n; while ((n = w.nextNode())) out.push(n); } return out; };
window.findText = (t, scope) => { for (const n of flowNodes(scope)) { const i = n.data.indexOf(t); if (i >= 0) return { node: n, offset: i }; } return null; };
window.styleOf = (t) => getComputedStyle(findText(t).node.parentElement);
window.paraOf = (t) => { const ps = [...document.querySelectorAll('#pages .p')].filter(p => p.textContent.includes(t)); return ps.find(p => !ps.some(q => q !== p && p.contains(q))) || null; };
window.cellOf = (t) => { const cs = [...document.querySelectorAll('#pages td')].filter(c => !c.closest('tr[data-clone]') && c.textContent.includes(t)); return cs.find(c => !cs.some(q => q !== c && c.contains(q))) || null; };
window.rowOf = (t) => cellOf(t).parentElement;
const rangeRect = (t) => { const f = findText(t); const r = document.createRange(); r.setStart(f.node, f.offset); r.setEnd(f.node, f.offset + t.length); const rr = r.getClientRects(); return rr[0]; };
const contentLeft = (t) => findText(t).node.parentElement.closest('.page').querySelector('.content').getBoundingClientRect().left;
window.leftOf = (t) => (rangeRect(t).left - contentLeft(t)) / PX;
window.rightOf = (t) => (rangeRect(t).right - contentLeft(t)) / PX;
window.centerOf = (t) => { const r = rangeRect(t); return ((r.left + r.right) / 2 - contentLeft(t)) / PX; };
window.textWidth = (t) => rangeRect(t).width / PX;
window.pagesN = () => document.querySelectorAll('#pages > .page').length;
window.pageEl = (n) => document.querySelectorAll('#pages > .page')[n - 1];
window.pageOf = (t) => { const f = findText(t); if (!f) return -1; return [...document.querySelectorAll('#pages > .page')].indexOf(f.node.parentElement.closest('.page')) + 1; };
window.pageText = (n, sel) => [...pageEl(n).querySelectorAll(sel)].map(e => e.textContent).join('');
window.countText = (t, scope) => { const s = flowNodes(scope).map(n => n.data).join(''); let c = 0, i = 0; while ((i = s.indexOf(t, i)) >= 0) { c++; i += t.length; } return c; };
window.labels = () => [...document.querySelectorAll('#pages .lbl')].map(l => l.textContent);
window.noOverflow = () => [...document.querySelectorAll('#pages > .page')].every(pg => { const c = pg.querySelector('.content'); const lim = c.getBoundingClientRect().bottom - pg.querySelector('.fnarea').offsetHeight; const kids = [...c.querySelectorAll('.flow > *')]; return kids.length <= 1 || kids.every(b => b.getBoundingClientRect().bottom - (parseFloat(b.style.paddingBottom) || 0) * PX <= lim + 2); });
`;

const keep = (s) => [...s].filter((c) => /[\p{L}\p{N}]/u.test(c)).join("");

function compareText(expected, rendered) {
  const R = keep(rendered);
  const count = (s) => { const m = new Map(); for (const c of s) m.set(c, (m.get(c) || 0) + 1); return m; };
  const ce = count(expected.text), cr = count(R);
  let missing = 0, extra = 0;
  for (const [c, n] of ce) missing += Math.max(0, n - (cr.get(c) || 0));
  for (const [c, n] of cr) extra += Math.max(0, n - (ce.get(c) || 0));
  const missingParas = expected.paras.filter((p) => p.length >= 4 && !R.includes(p)).slice(0, 3).map((p) => p.slice(0, 40));
  return { expChars: expected.text.length, gotChars: R.length, missing, extra, missingParas };
}

(async () => {
  const [, , manifestPath, outPath] = process.argv;
  const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  const browser = await chromium.launch();
  const out = fs.createWriteStream(outPath, { flags: "a" });
  for (const item of manifest) {
    const page = await browser.newPage({ viewport: { width: 1100, height: 1200 } });
    const errors = [];
    page.on("console", (m) => { if (m.type() === "error") errors.push(m.text().slice(0, 200)); });
    page.on("pageerror", (e) => errors.push(String(e).slice(0, 200)));
    const t0 = Date.now();
    let res = { name: item.name };
    try {
      await page.goto("file://" + item.html, { timeout: 60000 });
      await page.waitForSelector("body[data-ready]", { timeout: 60000 });
      res.layoutMs = Date.now() - t0;
      const r = await page.evaluate(inspect);
      const text = r.text; delete r.text;
      Object.assign(res, r, compareText(item.expected, text));
      if (item.asserts) {
        await page.evaluate(PRELUDE => { (0, eval)(PRELUDE); }, PRELUDE);
        res.asserts = [];
        for (const [desc, js] of item.asserts) {
          let ok = false, err = null;
          try { ok = await page.evaluate((js) => !!(0, eval)(js), js); } catch (e) { err = String(e).split("\n")[0].slice(0, 160); }
          res.asserts.push({ desc, ok, err });
        }
      }
      if (item.shot) {
        const ps = await page.$$("#pages > .page");
        for (let i = 0; i < Math.min(ps.length, item.shotPages || 2); i++) await ps[i].screenshot({ path: `${item.shot}-${i + 1}.png` });
      }
    } catch (e) {
      res.fatal = String(e).split("\n")[0].slice(0, 200);
    }
    res.errors = errors;
    out.write(JSON.stringify(res) + "\n");
    await page.close();
  }
  out.end();
  await browser.close();
})();
