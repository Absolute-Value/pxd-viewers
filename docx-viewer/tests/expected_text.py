"""Extract the text a viewer must show in the document body, independently of
the Rust renderer, so the two can be compared.

Usage: python3 -I expected_text.py FILE.docx   -> JSON {"paras": [...], "text": "..."}
Only letters and digits matter for the comparison; layout characters are ignored.
"""
import json
import sys
import zipfile
import xml.etree.ElementTree as ET

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
MC = "{http://schemas.openxmlformats.org/markup-compatibility/2006}"
SKIP_SUBTREES = {W + "del", W + "moveFrom", W + "rt", W + "instrText", W + "delText",
                 MC + "Fallback", W + "footnoteReference", W + "endnoteReference",
                 # charts / SmartArt are not rendered as text by design
                 "{http://schemas.openxmlformats.org/drawingml/2006/chart}chart"}
V = "{urn:schemas-microsoft-com:vml}"
VML_SHAPES = {V + k for k in ("shape", "rect", "roundrect", "oval")}
PAGE_FIELDS = ("PAGE", "NUMPAGES", "SECTIONPAGES")


def main_part(z):
    try:
        rels = ET.fromstring(z.read("_rels/.rels"))
        for r in rels:
            if r.get("Type", "").endswith("/officeDocument"):
                return r.get("Target").lstrip("/")
    except KeyError:
        pass
    return "word/document.xml"


def hidden_char_styles(z):
    out = set()
    try:
        st = ET.fromstring(z.read("word/styles.xml"))
    except KeyError:
        return out
    for s in st.iter(W + "style"):
        rpr = s.find(W + "rPr")
        if rpr is not None:
            v = rpr.find(W + "vanish")
            if v is not None and v.get(W + "val") not in ("0", "false"):
                out.add(s.get(W + "styleId"))
    return out


def hidden_para_styles(z):
    out = set()
    try:
        st = ET.fromstring(z.read("word/styles.xml"))
    except KeyError:
        return out
    by_id = {s.get(W + "styleId"): s for s in st.iter(W + "style")}
    def hidden(sid, depth=0):
        s = by_id.get(sid)
        if s is None or depth > 20:
            return False
        rpr = s.find(W + "rPr")
        v = rpr.find(W + "vanish") if rpr is not None else None
        if v is not None:
            return v.get(W + "val") not in ("0", "false")
        b = s.find(W + "basedOn")
        return hidden(b.get(W + "val"), depth + 1) if b is not None else False
    return {sid for sid, s in by_id.items() if s.get(W + "type") == "paragraph" and hidden(sid)}


def run_hidden(r, hidden_styles, para_hidden=False):
    rpr = r.find(W + "rPr")
    if rpr is None:
        return para_hidden
    v = rpr.find(W + "vanish")
    if v is not None:
        return v.get(W + "val") not in ("0", "false")
    rs = rpr.find(W + "rStyle")
    return (rs is not None and rs.get(W + "val") in hidden_styles) or para_hidden


def extract(path):
    z = zipfile.ZipFile(path)
    root = ET.fromstring(z.read(main_part(z)))
    body = root.find(W + "body")
    hidden_styles = hidden_char_styles(z)
    hidden_paras = hidden_para_styles(z)
    paras = []
    fields = []  # stack of [instr, in_result, suppressed]

    def suppressed():
        return any((not f[1]) or f[2] for f in fields)

    def walk(node, buf, para_hidden):
        tag = node.tag
        if tag in SKIP_SUBTREES:
            return
        if tag == W + "p":
            own = []
            ppr = node.find(W + "pPr")
            ps = ppr.find(W + "pStyle") if ppr is not None else None
            para_hidden = ps is not None and ps.get(W + "val") in hidden_paras
            mark_hidden = False
            if ppr is not None:
                rpr = ppr.find(W + "rPr")
                if rpr is not None and rpr.find(W + "vanish") is not None and rpr.find(W + "vanish").get(W + "val") not in ("0", "false"):
                    mark_hidden = True
            for c in node:
                walk(c, own, para_hidden)
            paras.append("".join(own))
            return
        if tag == W + "r":
            hidden = run_hidden(node, hidden_styles, para_hidden)
            for c in node:
                if c.tag == W + "fldChar":
                    t = c.get(W + "fldCharType")
                    if t == "begin":
                        fields.append(["", False, False])
                    elif t == "separate" and fields:
                        f = fields[-1]
                        f[1] = True
                        if f[0].strip().upper().split(" ")[0] in PAGE_FIELDS:
                            f[2] = True
                    elif t == "end" and fields:
                        fields.pop()
                elif c.tag == W + "instrText":
                    if fields and not fields[-1][1]:
                        fields[-1][0] += c.text or ""
                elif c.tag == W + "t":
                    if not hidden and not suppressed():
                        buf.append(c.text or "")
                else:
                    walk(c, buf, para_hidden)
            return
        if tag == W + "fldSimple":
            instr = (node.get(W + "instr") or "").strip().upper().split(" ")[0]
            if instr in PAGE_FIELDS:
                return
        if tag == W + "t":
            return  # only reached through runs
        if tag == "{http://schemas.openxmlformats.org/officeDocument/2006/math}t":
            if not suppressed():
                buf.append(node.text or "")
            return
        if tag == W + "sectPr":
            return
        if tag in VML_SHAPES and node.find(V + "textpath") is not None and node.find(V + "textbox") is None:
            # WordArt: the text is an attribute of the textpath
            if not suppressed():
                buf.append(node.find(V + "textpath").get("string") or "")
            return
        if tag == V + "textpath":
            return
        for c in node:
            walk(c, buf, para_hidden)

    if body is not None:
        walk(body, [], False)
    keep = lambda s: "".join(ch for ch in s if ch.isalnum())
    paras = [keep(p) for p in paras]
    return {"paras": [p for p in paras if p], "text": "".join(paras)}


if __name__ == "__main__":
    print(json.dumps(extract(sys.argv[1]), ensure_ascii=False))
