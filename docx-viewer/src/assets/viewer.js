// Pagination engine: takes the galley produced by the Rust renderer (#src) and
// lays it out on pages the way Word does, by measuring the real layout.
(function () {
  "use strict";
  const PX = 96 / 72; // CSS px per point
  const meta = window.DOCMETA || {};
  const pagesEl = document.getElementById("pages");
  const src = document.getElementById("src");
  const fnSrc = document.getElementById("fn-src");
  const pages = [];
  let cur = null;
  let pageNum = 0;

  const mk = (tag, cls, parent) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (parent) parent.appendChild(e);
    return e;
  };

  // ------------------------------------------------------------------ numbers
  function roman(n, upper) {
    if (n <= 0) return String(n);
    const t = [[1000, "m"], [900, "cm"], [500, "d"], [400, "cd"], [100, "c"], [90, "xc"], [50, "l"], [40, "xl"], [10, "x"], [9, "ix"], [5, "v"], [4, "iv"], [1, "i"]];
    let s = "";
    for (const [v, r] of t) while (n >= v) { s += r; n -= v; }
    return upper ? s.toUpperCase() : s;
  }
  function fmtNum(n, fmt) {
    if (!(n >= 0 && n < 100000)) return String(n);
    switch (fmt) {
      case "upperRoman": return roman(n, true);
      case "lowerRoman": return roman(n, false);
      case "upperLetter": return String.fromCharCode(65 + ((n - 1) % 26)).repeat(Math.floor((n - 1) / 26) + 1);
      case "lowerLetter": return String.fromCharCode(97 + ((n - 1) % 26)).repeat(Math.floor((n - 1) / 26) + 1);
      case "numberInDash": case "dash": return "- " + n + " -";
      case "decimalFullWidth": return String(n).replace(/[0-9]/g, (d) => String.fromCharCode(0xff10 + +d));
      default: return String(n);
    }
  }

  // ------------------------------------------------------------------ tabs
  function doTabs(p) {
    const tabs = [...p.querySelectorAll(".tab")].filter((t) => t.closest(".p") === p);
    if (!tabs.length) return;
    let stops = [];
    try { stops = JSON.parse(p.dataset.tabs || "[]").map(([pos, kind, lead]) => ({ pos, kind, lead })); } catch (e) { }
    stops = stops.filter((s) => s.kind !== "bar" && s.kind !== "clear").sort((a, b) => a.pos - b.pos);
    const cs = getComputedStyle(p);
    const pr = p.getBoundingClientRect();
    const originX = pr.left - (parseFloat(cs.marginLeft) || 0);
    const fullW = (pr.width + (parseFloat(cs.marginLeft) || 0) + (parseFloat(cs.marginRight) || 0)) / PX;
    const deftab = meta.deftab || 36;
    // Word lets a tab reach a stop beyond the right indent: the text runs into the margin.
    // Widen the paragraph only for stops that a tab actually uses.
    const baseMR = (parseFloat(cs.marginRight) || 0) / PX;
    let extended = 0;
    for (const t of tabs) t.style.width = "0px";
    const range = document.createRange();
    for (let i = 0; i < tabs.length; i++) {
      const t = tabs[i];
      const x = (t.getBoundingClientRect().left - originX) / PX;
      let stop;
      if (t.dataset.ptab) {
        const a = t.dataset.ptab;
        stop = { pos: a === "center" ? fullW / 2 : a === "right" ? fullW : 0, kind: a === "center" ? "center" : a === "right" ? "right" : "left", lead: t.dataset.lead || "none" };
      } else {
        stop = stops.find((s) => s.pos > x + 0.3);
        if (!stop) {
          const pos = (Math.floor((x + 0.3) / deftab) + 1) * deftab;
          // past the right edge a default stop does not exist: the text wraps
          stop = { pos: pos > fullW + extended ? Math.max(x, fullW + extended) : pos, kind: "left", lead: "none", deflt: true };
        }
      }
      if (!stop.deflt && !t.dataset.ptab && stop.pos > fullW + 0.5 && stop.pos - fullW > extended) {
        extended = stop.pos - fullW;
        p.style.marginRight = (baseMR - extended) + "pt";
      }
      const kind = stop.kind === "end" ? "right" : stop.kind === "start" ? "left" : stop.kind;
      let segW = 0;
      if (kind === "right" || kind === "center" || kind === "decimal") {
        range.setStartAfter(t);
        const next = tabs[i + 1];
        if (next) range.setEndBefore(next); else range.setEnd(p, p.childNodes.length);
        segW = range.getBoundingClientRect().width / PX;
        if (kind === "decimal") {
          // measure exactly up to the decimal point
          const walker = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
          let n, found = false;
          while ((n = walker.nextNode())) {
            if (!range.intersectsNode(n)) continue;
            if (next && (next.compareDocumentPosition(n) & Node.DOCUMENT_POSITION_FOLLOWING)) break;
            const k = n.data.search(/[.,．]/);
            if (k >= 0) {
              const r2 = document.createRange();
              r2.setStartAfter(t);
              r2.setEnd(n, k);
              segW = r2.getBoundingClientRect().width / PX;
              found = true;
              break;
            }
          }
          if (!found && !range.toString().length) segW = 0;
        }
      }
      let w = stop.pos - x - (kind === "center" ? segW / 2 : kind === "left" || kind === "hang" || kind === "num" ? 0 : segW);
      if (w < 0) w = kind === "left" || kind === "hang" ? 0 : 0;
      t.style.width = w + "pt";
      if (stop.lead && stop.lead !== "none") t.classList.add("l-" + stop.lead);
    }
  }

  // Character scaling (w:w) uses transform, which keeps the original width:
  // pull the following text back so the line is as long as in Word.
  function fixScaled(root) {
    for (const sp of root.querySelectorAll('span[style*="scaleX"]')) {
      if (sp.dataset.scaled) continue;
      const m = /scaleX\(([\d.]+)\)/.exec(sp.getAttribute("style"));
      if (!m) continue;
      sp.dataset.scaled = "1";
      sp.style.marginRight = (-(1 - parseFloat(m[1])) * sp.offsetWidth) + "px";
    }
  }

  // WordArt: stretch the text to fill its shape, as Word does.
  function fitWordArt(root) {
    for (const w of root.querySelectorAll(".wordart")) {
      const t = w.firstElementChild;
      if (!t || t.dataset.fit) continue;
      t.dataset.fit = "1";
      const sx = w.clientWidth / Math.max(1, t.offsetWidth), sy = w.clientHeight / Math.max(1, t.offsetHeight);
      if (isFinite(sx) && isFinite(sy) && sx > 0 && sy > 0) t.style.transform = "scale(" + sx + "," + sy + ")";
    }
  }

  function prepare(el) {
    if (el.querySelectorAll) { fixScaled(el); fitWordArt(el); }
    if (el.matches && el.matches(".p")) doTabs(el);
    if (el.querySelectorAll) for (const p of el.querySelectorAll(".p")) if (p.querySelector(".tab")) doTabs(p);
  }

  // ------------------------------------------------------------------ pages
  function hfTemplate(cfg, kind, secPage, num) {
    const set = cfg[kind];
    let id = set.default;
    if (cfg.titlePg && secPage === 0) id = set.first;
    else if (meta.evenOdd && num % 2 === 0) id = set.even;
    return id == null ? null : document.getElementById("hf-" + id);
  }

  function setPageFields(root, num, fmt) {
    for (const f of root.querySelectorAll(".fld-page")) f.textContent = fmtNum(num, f.dataset.fmt || fmt);
  }

  function newPage(cfg, newSection) {
    const secPage = newSection || !cur ? 0 : cur.secPage + 1;
    pageNum = newSection && cfg.pgStart != null ? cfg.pgStart : pageNum + 1;
    const page = mk("div", "page", pagesEl);
    page.style.width = cfg.w + "pt";
    page.style.height = cfg.h + "pt";
    if (meta.bg) page.style.background = meta.bg;
    page._cfg = cfg;
    page._num = pageNum;
    page._sect = cfg;
    let top = Math.abs(cfg.mt), bottom = Math.abs(cfg.mb);
    const H = hfTemplate(cfg, "hdr", secPage, pageNum);
    if (H) {
      const h = mk("div", "hdr", page);
      h.style.left = cfg.ml + "pt"; h.style.width = (cfg.w - cfg.ml - cfg.mr) + "pt"; h.style.top = cfg.hd + "pt";
      h.appendChild(H.content.cloneNode(true));
      setPageFields(h, pageNum, cfg.pgFmt);
      prepare(h);
      if (cfg.mt >= 0) top = Math.max(top, cfg.hd + h.offsetHeight / PX);
    }
    const F = hfTemplate(cfg, "ftr", secPage, pageNum);
    if (F) {
      const f = mk("div", "ftr", page);
      f.style.left = cfg.ml + "pt"; f.style.width = (cfg.w - cfg.ml - cfg.mr) + "pt"; f.style.bottom = cfg.ft + "pt";
      f.appendChild(F.content.cloneNode(true));
      setPageFields(f, pageNum, cfg.pgFmt);
      prepare(f);
      if (cfg.mb >= 0) bottom = Math.max(bottom, cfg.ft + f.offsetHeight / PX);
    }
    if (cfg.pgBorder) {
      const b = cfg.pgBorder, d = mk("div", "pgborder", page);
      if (b.page) { d.style.left = b.sl + "pt"; d.style.top = b.st + "pt"; d.style.right = b.sr + "pt"; d.style.bottom = b.sb + "pt"; }
      else { d.style.left = (cfg.ml - b.sl - 4) + "pt"; d.style.top = (cfg.mt - b.st - 4) + "pt"; d.style.right = (cfg.mr - b.sr - 4) + "pt"; d.style.bottom = (cfg.mb - b.sb - 4) + "pt"; }
      d.style.borderTop = b.t; d.style.borderRight = b.r; d.style.borderBottom = b.b; d.style.borderLeft = b.l;
    }
    const content = mk("div", "content", page);
    content.style.left = cfg.ml + "pt";
    content.style.top = top + "pt";
    content.style.width = (cfg.w - cfg.ml - cfg.mr) + "pt";
    content.style.height = Math.max(36, cfg.h - top - bottom) + "pt";
    const fnArea = mk("div", "fnarea", content);
    cur = { page, content, cfg, fnArea, secPage, flow: null, fnKey: "" };
    pages.push(page);
    newFlow(cfg);
  }

  function usedHeight() {
    const cr = cur.content.getBoundingClientRect();
    let bottom = cr.top;
    for (const f of cur.content.querySelectorAll(":scope > .flow")) bottom = Math.max(bottom, f.getBoundingClientRect().bottom);
    return bottom - cr.top;
  }

  // Smallest height at which the columns still hold everything (same result in
  // every engine, unlike column-fill: balance).
  function balanceColumns(f) {
    const fits = () => {
      const fr = f.getBoundingClientRect();
      for (const el of f.children) for (const r of el.getClientRects()) if (r.width > 0 && (r.left > fr.right - 1 || r.bottom > fr.bottom + 1)) return false;
      return true;
    };
    let hi = f.getBoundingClientRect().height;
    if (!(hi > 0) || !fits()) { f.style.height = ""; f.style.columnFill = "balance"; return; }
    let lo = 0;
    for (let i = 0; i < 14 && hi - lo > 1; i++) {
      const mid = (lo + hi) / 2;
      f.style.height = mid + "px";
      if (fits()) hi = mid; else lo = mid;
    }
    f.style.height = Math.ceil(hi) + "px";
  }

  function newFlow(cfg) {
    if (cur.flow && cur.flow.classList.contains("mc")) {
      // a section ends mid-page: Word balances its columns
      balanceColumns(cur.flow);
    }
    const used = cur.flow ? usedHeight() : 0;
    const f = mk("div", "flow");
    cur.content.insertBefore(f, cur.fnArea);
    if (cfg.cols > 1) {
      f.classList.add("mc");
      f.style.columnCount = cfg.cols;
      f.style.columnGap = cfg.colSp + "pt";
      f.style.columnFill = "auto";
      if (cfg.colSep) f.style.columnRule = "0.5pt solid #000";
      f.style.height = (cur.content.getBoundingClientRect().height - used - cur.fnArea.offsetHeight) + "px";
    }
    cur.flow = f;
  }

  const limitBottom = () => cur.content.getBoundingClientRect().bottom - cur.fnArea.offsetHeight;
  const firstOnPage = (el) => cur.content.querySelector(".flow > *") === el;

  function overflows(el) {
    const lim = limitBottom();
    if (cur.flow.classList.contains("mc")) {
      const fr = cur.flow.getBoundingClientRect();
      // content pushed past the last column, or below the page (a table wider than
      // its column may stick out to the right, as in Word)
      for (const r of el.getClientRects()) if ((r.width > 0 && r.left > fr.right - 1) || r.bottom > lim + 1) return true;
      return false;
    }
    const r = el.getBoundingClientRect();
    const padB = el.classList.contains("p") ? parseFloat(el.style.paddingBottom) * PX || 0 : 0;
    if (r.bottom - padB > lim + 0.5) return true;
    // floats/anchored blocks hanging below the paragraph
    for (const f of el.querySelectorAll(".flt")) if (f.getBoundingClientRect().bottom > lim + 0.5) return true;
    return false;
  }

  function syncFootnotes() {
    const ids = [...cur.content.querySelectorAll(".flow .fnref")].map((r) => r.dataset.fn);
    const key = ids.join(",");
    if (cur.fnKey === key) return;
    cur.fnKey = key;
    cur.fnArea.textContent = "";
    if (!ids.length) return;
    mk("div", "fnsep", cur.fnArea);
    for (const id of ids) {
      const s = fnSrc && fnSrc.querySelector('.fn[data-fn="' + id + '"]');
      if (s) { const c = s.cloneNode(true); cur.fnArea.appendChild(c); prepare(c); }
    }
  }

  // ------------------------------------------------------------------ splitting
  function textNodes(p) {
    const out = [];
    const w = document.createTreeWalker(p, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => n.parentElement.closest(".anc,.flt,.txbx,rt,.tab") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
    });
    let n;
    while ((n = w.nextNode())) if (n.length) out.push(n);
    return out;
  }

  function splitPara(p, limit) {
    if (p.dataset.kl) return null;
    const nodes = textNodes(p);
    const starts = [];
    let total = 0;
    for (const n of nodes) { starts.push(total); total += n.length; }
    if (total < 2) return null;
    const range = document.createRange();
    const locate = (i) => {
      let lo = 0, hi = nodes.length - 1;
      while (lo < hi) { const m = (lo + hi + 1) >> 1; if (starts[m] <= i) lo = m; else hi = m - 1; }
      return [nodes[lo], i - starts[lo]];
    };
    const rect = (i) => {
      const [n, o] = locate(i);
      range.setStart(n, o); range.setEnd(n, o + 1);
      const rs = range.getClientRects();
      return rs.length ? rs[rs.length - 1] : range.getBoundingClientRect();
    };
    if (rect(0).bottom > limit + 0.5) return null;
    let lo = 0, hi = total - 1;
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (rect(m).bottom <= limit + 0.5) lo = m; else hi = m - 1; }
    let split = lo + 1;
    if (split >= total) return null;
    const lineStart = (i) => { // first index on the same line as i
      const b = rect(i).bottom;
      let j = i;
      while (j > 0 && Math.abs(rect(j - 1).bottom - b) < 1) j--;
      return j;
    };
    split = lineStart(split);
    if (split <= 0) return null;
    if (!p.dataset.nowc) {
      const firstB = rect(0).bottom;
      const lastB = rect(total - 1).bottom;
      if (Math.abs(rect(split - 1).bottom - firstB) < 1) return null;   // orphan: a single line would stay
      if (Math.abs(rect(split).bottom - lastB) < 1) {                   // widow: a single line would move
        const s2 = lineStart(split - 1);
        if (s2 <= 0 || Math.abs(rect(s2 - 1).bottom - firstB) < 1) return null;
        split = s2;
      }
    }
    const [n, o] = locate(split);
    range.setStart(n, o);
    range.setEndAfter(p.lastChild);
    const frag = range.extractContents();
    const p2 = p.cloneNode(false);
    p2.appendChild(frag);
    p2.style.paddingTop = "0";
    p2.style.textIndent = "0";
    p2.style.borderTop = "none";
    delete p2.dataset.pbb;
    p.style.paddingBottom = "0";
    p.style.borderBottom = "none";
    delete p.dataset.kn;
    if (getComputedStyle(p).textAlign === "justify") p.style.textAlignLast = "justify";
    // the fragment repeats floats/anchors only once: keep them on the first part
    return p2;
  }

  function splitTable(t, limit) {
    const body = t.tBodies[0];
    if (!body) return null;
    const rows = [...body.rows];
    let idx = rows.findIndex((r) => r.getBoundingClientRect().bottom > limit + 0.5);
    let h = 0;
    while (h < rows.length && rows[h].classList.contains("thr")) h++;
    // never split inside a vertically merged block
    let changed = true;
    while (changed && idx > 0) {
      changed = false;
      for (let i = 0; i < idx; i++) for (const c of rows[i].cells) if (c.rowSpan > 1 && i + c.rowSpan > idx) { idx = i; changed = true; }
    }
    if (idx <= 0 || idx <= h) return null;
    const t2 = t.cloneNode(false);
    const cg = t.querySelector("colgroup");
    if (cg) t2.appendChild(cg.cloneNode(true));
    const tb = mk("tbody", null, t2);
    for (let i = 0; i < h; i++) { const c = rows[i].cloneNode(true); c.dataset.clone = "1"; tb.appendChild(c); }
    for (let i = idx; i < rows.length; i++) tb.appendChild(rows[i]);
    return t2;
  }

  // ------------------------------------------------------------------ placement
  function place(el) {
    let guard = 0;
    while (el && guard++ < 500) {
      if (el.classList.contains("pb")) { newPage(cur.cfg, false); return; }
      if (el.classList.contains("cb")) {
        if (cur.flow.classList.contains("mc")) { mk("div", "colbreak", cur.flow); return; }
        newPage(cur.cfg, false); return;
      }
      if (el.dataset.pbb && cur.content.querySelector(".flow > *")) newPage(cur.cfg, false);
      cur.flow.appendChild(el);
      prepare(el);
      syncFootnotes();
      if (!overflows(el)) return;
      const multi = cur.flow.classList.contains("mc");
      let rest = null;
      if (!multi) {
        const limit = limitBottom();
        if (el.classList.contains("p")) rest = splitPara(el, limit);
        else if (el.tagName === "TABLE") rest = splitTable(el, limit);
      }
      if (rest) {
        syncFootnotes();
        newPage(cur.cfg, false);
        el = rest;
        continue;
      }
      if (firstOnPage(el)) return; // too big for any page: let it overflow, like Word clipping
      // move to the next page, dragging along "keep with next" predecessors
      const moving = [el];
      let prev = el.previousElementSibling;
      while (prev && prev.dataset && prev.dataset.kn && prev.previousElementSibling && moving.length < 6) { moving.unshift(prev); prev = prev.previousElementSibling; }
      if (moving.length > 1 && firstOnPage(moving[0])) moving.splice(0, moving.length - 1);
      for (const m of moving) m.remove();
      syncFootnotes();
      newPage(cur.cfg, false);
      for (let i = 0; i < moving.length - 1; i++) place(moving[i]);
      el = moving[moving.length - 1];
    }
  }

  // ------------------------------------------------------------------ anchors
  function positionAnchor(a) {
    const page = a.closest(".page");
    if (!page) return;
    const cfg = page._cfg;
    const pr = page.getBoundingClientRect();
    const W = cfg.w, H = cfg.h;
    const mL = cfg.ml, mT = Math.abs(cfg.mt), cW = cfg.w - cfg.ml - cfg.mr, cH = cfg.h - Math.abs(cfg.mt) - Math.abs(cfg.mb);
    const w = +a.dataset.w || 0, h = +a.dataset.h || 0;
    const host = a.closest(".p") || a.parentElement;
    const hr = host.getBoundingClientRect();
    const hrel = a.dataset.hrel, vrel = a.dataset.vrel;
    let bx = mL, bw = cW;
    if (hrel === "page") { bx = 0; bw = W; }
    else if (hrel === "leftMargin" || hrel === "insideMargin") { bx = 0; bw = mL; }
    else if (hrel === "rightMargin" || hrel === "outsideMargin") { bx = W - cfg.mr; bw = cfg.mr; }
    else if (hrel === "character") { bx = (hr.left - pr.left) / PX; }
    let x;
    const ha = a.dataset.ha;
    if (ha) x = ha === "left" || ha === "inside" ? bx : ha === "right" || ha === "outside" ? bx + bw - w : bx + (bw - w) / 2;
    else x = bx + (parseFloat(a.dataset.hoff) || 0);
    let by, bh = 0;
    if (vrel === "page") { by = 0; bh = H; }
    else if (vrel === "margin") { by = mT; bh = cH; }
    else if (vrel === "topMargin") { by = 0; bh = mT; }
    else if (vrel === "bottomMargin") { by = H - Math.abs(cfg.mb); bh = Math.abs(cfg.mb); }
    else { by = (hr.top - pr.top) / PX + (parseFloat(host.style && host.style.paddingTop) || 0); }
    let y;
    const va = a.dataset.va;
    if (va && bh) y = va === "top" || va === "inside" ? by : va === "bottom" || va === "outside" ? by + bh - h : by + (bh - h) / 2;
    else y = by + (parseFloat(a.dataset.voff) || 0);
    const cb = a.offsetParent || page;
    const cbr = cb.getBoundingClientRect();
    a.style.left = (x - (cbr.left - pr.left) / PX) + "pt";
    a.style.top = (y - (cbr.top - pr.top) / PX) + "pt";
  }

  function finalize() {
    const total = pages.length;
    const bySect = new Map();
    for (const p of pages) bySect.set(p._sect, (bySect.get(p._sect) || 0) + 1);
    for (const p of pages) {
      for (const f of p.querySelectorAll(".fld-pages")) f.textContent = total;
      for (const f of p.querySelectorAll(".fld-secpages")) f.textContent = bySect.get(p._sect);
      setPageFields(p, p._num, p._cfg.pgFmt);
    }
    for (const a of pagesEl.querySelectorAll(".anc:not(.tb)")) positionAnchor(a);
    const first = pages[0];
    if (first) {
      const st = document.createElement("style");
      st.textContent = "@page{size:" + first._cfg.w + "pt " + first._cfg.h + "pt;margin:0}";
      document.head.appendChild(st);
    }
    src.remove();
    window.dispatchEvent(new CustomEvent("docx-ready", { detail: { pages: total } }));
  }

  function layout() {
    const sects = [...src.querySelectorAll(":scope > .sect")];
    sects.forEach((s) => {
      const cfg = JSON.parse(s.dataset.cfg);
      const blocks = [...s.querySelector(".blocks").children];
      if (!cur) newPage(cfg, true);
      else if (cfg.type === "continuous" && cur.cfg.w === cfg.w && cur.cfg.h === cfg.h) {
        newFlow(cfg);
        cur.cfg = cfg;
      } else {
        if ((cfg.type === "evenPage" && (pageNum + 1) % 2 === 1) || (cfg.type === "oddPage" && (pageNum + 1) % 2 === 0)) newPage(cfg, true);
        newPage(cfg, true);
      }
      for (const b of blocks) place(b);
    });
    if (!cur) newPage({ w: 595.3, h: 841.9, mt: 72, mb: 72, ml: 72, mr: 72, hd: 36, ft: 36, cols: 1, hdr: {}, ftr: {}, pgFmt: "decimal" }, true);
    finalize();
  }

  window.__docxLayout = layout;
})();

// ------------------------------------------------------------------ UI
(function () {
  "use strict";
  const pagesEl = document.getElementById("pages");
  const info = document.getElementById("info");
  const zoomEl = document.getElementById("zoom");
  let zoom = 1;
  const setZoom = (z) => {
    zoom = Math.min(5, Math.max(0.25, z));
    if (pagesEl) pagesEl.style.zoom = zoom;
    if (zoomEl) zoomEl.textContent = Math.round(zoom * 100) + "%";
  };
  const fitWidth = () => {
    const p = pagesEl && pagesEl.querySelector(".page");
    if (!p) return;
    const vw = document.getElementById("viewport").clientWidth - 40;
    setZoom(vw / p.offsetWidth);
  };
  const ipc = (msg) => { if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(msg); };

  function openFile() {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".docx,.docm,.dotx,application/vnd.openxmlformats-officedocument.wordprocessingml.document";
    input.onchange = () => input.files[0] && loadFile(input.files[0]);
    input.click();
  }
  function loadFile(f) {
    const r = new FileReader();
    r.onload = () => {
      const b64 = String(r.result).split(",")[1] || "";
      if (window.ipc) ipc("load:" + encodeURIComponent(f.name) + ":" + b64);
    };
    r.readAsDataURL(f);
  }

  const btn = (id, fn) => { const b = document.getElementById(id); if (b) b.onclick = fn; };
  btn("b-open", openFile);
  btn("b-open2", openFile);
  btn("b-update", () => ipc("update"));
  // update button (state comes from the app; see pxd-update)
  window.__pxdUpdate = (u) => {
    const b = document.getElementById("b-update");
    if (!b) return;
    b.hidden = !u;
    if (!u) return;
    b.textContent = u.label;
    b.title = u.hint || "";
    b.disabled = !!u.busy;
    b.classList.toggle("failed", !!u.failed);
  };
  ipc("ready");
  btn("b-zout", () => setZoom(zoom / 1.1));
  btn("b-zin", () => setZoom(zoom * 1.1));
  btn("b-fit", fitWidth);
  btn("b-100", () => setZoom(1));
  btn("b-print", () => window.print());
  if (!window.ipc) for (const id of ["b-open", "b-open2"]) { const b = document.getElementById(id); if (b) b.style.display = "none"; }

  document.addEventListener("keydown", (e) => {
    const mod = e.ctrlKey || e.metaKey;
    if (!mod) return;
    if (e.key === "o") { e.preventDefault(); openFile(); }
    else if (e.key === "p") { e.preventDefault(); window.print(); }
    else if (e.key === "=" || e.key === "+") { e.preventDefault(); setZoom(zoom * 1.1); }
    else if (e.key === "-") { e.preventDefault(); setZoom(zoom / 1.1); }
    else if (e.key === "0") { e.preventDefault(); setZoom(1); }
  });
  document.addEventListener("wheel", (e) => {
    if (e.ctrlKey) { e.preventDefault(); setZoom(zoom * (e.deltaY < 0 ? 1.1 : 1 / 1.1)); }
  }, { passive: false });

  // drag & drop inside the page (the native window also handles dropped paths)
  const drop = document.querySelector(".drop");
  document.addEventListener("dragover", (e) => { e.preventDefault(); if (drop) drop.classList.add("over"); });
  document.addEventListener("dragleave", () => drop && drop.classList.remove("over"));
  document.addEventListener("drop", (e) => {
    e.preventDefault();
    const f = e.dataTransfer && e.dataTransfer.files[0];
    if (f) loadFile(f);
  });

  // links: in-document bookmarks scroll, external ones open in the system browser
  document.addEventListener("click", (e) => {
    const a = e.target.closest && e.target.closest("a.hl");
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute("href") || "";
    if (href.startsWith("#")) {
      const t = document.getElementById(decodeURIComponent(href.slice(1)));
      if (t) t.scrollIntoView({ block: "start" });
    } else if (window.ipc) ipc("open:" + href);
    else window.open(href, "_blank");
  });

  if (window.__docxLayout) {
    const run = () => {
      try { window.__docxLayout(); } catch (err) { console.error(err); }
      const n = pagesEl.querySelectorAll(".page").length;
      if (info) info.textContent = n + " ページ";
      const l = document.getElementById("loading");
      if (l) l.remove();
      document.body.dataset.ready = "1";
    };
    const go = () => (document.fonts && document.fonts.ready ? document.fonts.ready.then(run) : run());
    if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", go); else go();
  }
})();
