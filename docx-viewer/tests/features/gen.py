"""Generate one .docx per feature, written as raw WordprocessingML, plus the
assertions each rendered result must satisfy (tests/features/asserts.json).

usage: python3 -I tests/features/gen.py OUT_DIR
"""
import json
import os
import struct
import sys
import zipfile
import zlib

NS = ('xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" '
      'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" '
      'xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" '
      'xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" '
      'xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"')
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"

STYLES = f'''<w:styles {NS}>
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Century" w:hAnsi="Century" w:eastAsia="ＭＳ 明朝"/><w:sz w:val="21"/></w:rPr></w:rPrDefault>
<w:pPrDefault><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:jc w:val="both"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/>
 <w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:rFonts w:asciiTheme="majorHAnsi" w:eastAsiaTheme="majorEastAsia"/><w:b/><w:sz w:val="32"/><w:color w:val="1F3864"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Heading1"/><w:rPr><w:sz w:val="26"/><w:i/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="ListPara"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:leftChars="400" w:left="840"/><w:contextualSpacing/><w:spacing w:after="240"/></w:pPr></w:style>
<w:style w:type="character" w:styleId="Strong"><w:name w:val="Strong"/><w:rPr><w:b/><w:color w:val="C00000"/></w:rPr></w:style>
<w:style w:type="character" w:styleId="StrongBig"><w:name w:val="Strong Big"/><w:basedOn w:val="Strong"/><w:rPr><w:sz w:val="28"/></w:rPr></w:style>
<w:style w:type="character" w:styleId="Hidden"><w:name w:val="Hidden"/><w:rPr><w:vanish/></w:rPr></w:style>
<w:style w:type="character" w:styleId="FootnoteReference"><w:name w:val="footnote reference"/><w:rPr><w:vertAlign w:val="superscript"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="FootnoteText"><w:name w:val="footnote text"/><w:basedOn w:val="Normal"/><w:rPr><w:sz w:val="18"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Header"><w:name w:val="header"/><w:basedOn w:val="Normal"/><w:pPr><w:tabs><w:tab w:val="center" w:pos="4252"/><w:tab w:val="right" w:pos="8504"/></w:tabs></w:pPr></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/><w:tblPr><w:tblBorders>
 <w:top w:val="single" w:sz="4" w:color="000000"/><w:left w:val="single" w:sz="4" w:color="000000"/><w:bottom w:val="single" w:sz="4" w:color="000000"/>
 <w:right w:val="single" w:sz="4" w:color="000000"/><w:insideH w:val="single" w:sz="4" w:color="000000"/><w:insideV w:val="single" w:sz="4" w:color="000000"/></w:tblBorders></w:tblPr></w:style>
<w:style w:type="table" w:styleId="Banded"><w:name w:val="Banded"/><w:basedOn w:val="TableGrid"/>
 <w:tblStylePr w:type="firstRow"><w:rPr><w:b/><w:color w:val="FFFFFF"/></w:rPr><w:tcPr><w:shd w:val="clear" w:fill="4472C4"/></w:tcPr></w:tblStylePr>
 <w:tblStylePr w:type="band1Horz"><w:tcPr><w:shd w:val="clear" w:fill="D9E2F3"/></w:tcPr></w:tblStylePr></w:style>
</w:styles>'''

THEME = '''<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t"><a:themeElements>
<a:clrScheme name="c"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
<a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1></a:clrScheme>
<a:fontScheme name="f"><a:majorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Jpan" typeface="ＭＳ ゴシック"/></a:majorFont>
<a:minorFont><a:latin typeface="Century"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Jpan" typeface="ＭＳ 明朝"/></a:minorFont></a:fontScheme>
<a:fmtScheme name="x"/></a:themeElements></a:theme>'''


def png(w, h, color):
    raw = b"".join(b"\x00" + bytes(color) * w for _ in range(h))
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def esc(s):
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def r(text, rpr=""):
    return f'<w:r>{f"<w:rPr>{rpr}</w:rPr>" if rpr else ""}<w:t xml:space="preserve">{esc(text)}</w:t></w:r>'


def p(content="", ppr=""):
    if content and not content.startswith("<"):
        content = r(content)
    return f'<w:p>{f"<w:pPr>{ppr}</w:pPr>" if ppr else ""}{content}</w:p>'


def sect(extra="", w=11906, h=16838, top=1985, bottom=1701, left=1701, right=1701, hf=""):
    return (f'<w:sectPr>{hf}<w:pgSz w:w="{w}" w:h="{h}"/><w:pgMar w:top="{top}" w:right="{right}" w:bottom="{bottom}" '
            f'w:left="{left}" w:header="851" w:footer="992" w:gutter="0"/>{extra}</w:sectPr>')


def sect_inner(*a, **k):
    return sect(*a, **k)[len("<w:sectPr>"):-len("</w:sectPr>")]


def tc(content, tcpr="", w=2000):
    if not content.startswith("<w:"):
        content = p(content)
    return f'<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>{tcpr}</w:tcPr>{content}</w:tc>'


def tbl(rows, grid, style="TableGrid", tblpr=""):
    g = "".join(f'<w:gridCol w:w="{x}"/>' for x in grid)
    return f'<w:tbl><w:tblPr><w:tblStyle w:val="{style}"/><w:tblW w:w="0" w:type="auto"/>{tblpr}<w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid>{g}</w:tblGrid>{"".join(rows)}</w:tbl>'


def tr(cells, trpr=""):
    return f'<w:tr>{f"<w:trPr>{trpr}</w:trPr>" if trpr else ""}{"".join(cells)}</w:tr>'


def inline_img(rid, cx, cy, i=1):
    return (f'<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{i}" name="p{i}"/>'
            f'<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{i}" name="p"/><pic:cNvPicPr/></pic:nvPicPr>'
            f'<pic:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>'
            f'<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>')


def anchor_img(rid, cx, cy, wrap, hpos, vpos, behind=0, i=2):
    return (f'<w:r><w:drawing><wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="1" behindDoc="{behind}" locked="0" layoutInCell="1" allowOverlap="1">'
            f'<wp:simplePos x="0" y="0"/>{hpos}{vpos}<wp:extent cx="{cx}" cy="{cy}"/>{wrap}<wp:docPr id="{i}" name="a{i}"/>'
            f'<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{i}" name="p"/><pic:cNvPicPr/></pic:nvPicPr>'
            f'<pic:blipFill><a:blip r:embed="{rid}"/></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"/></pic:spPr></pic:pic>'
            f'</a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>')


def textbox(text, cx, cy, hpos, vpos, i=3):
    return (f'<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="2" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">'
            f'<wp:simplePos x="0" y="0"/>{hpos}{vpos}<wp:extent cx="{cx}" cy="{cy}"/><wp:wrapNone/><wp:docPr id="{i}" name="t{i}"/>'
            f'<a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/>'
            f'<wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="FFF2CC"/></a:solidFill>'
            f'<a:ln w="12700"><a:solidFill><a:srgbClr val="BF9000"/></a:solidFill></a:ln></wps:spPr>'
            f'<wps:txbx><w:txbxContent>{p(text)}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice>'
            f'<mc:Fallback><w:pict><v:shape style="position:absolute;width:100pt;height:40pt"><v:textbox><w:txbxContent>{p(text)}</w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r>')


def fld(instr, cached="1", rpr=""):
    rp = f"<w:rPr>{rpr}</w:rPr>" if rpr else ""
    return (f'<w:r>{rp}<w:fldChar w:fldCharType="begin"/></w:r><w:r>{rp}<w:instrText xml:space="preserve"> {instr} </w:instrText></w:r>'
            f'<w:r>{rp}<w:fldChar w:fldCharType="separate"/></w:r><w:r>{rp}<w:t>{cached}</w:t></w:r><w:r>{rp}<w:fldChar w:fldCharType="end"/></w:r>')


LOREM = ("吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。"
         "吾輩はここで始めて人間というものを見た。")
EN = "The quick brown fox jumps over the lazy dog while the cat watches from the windowsill. "


class Doc:
    def __init__(self, name):
        self.name = name
        self.body = []
        self.rels = []
        self.files = {}
        self.footnotes = []
        self.endnotes = []
        self.numbering = None
        self.settings = ""
        self.sect = sect()

    def add(self, *xs):
        self.body.extend(xs)

    def rel(self, kind, target, path=None, data=None, external=False):
        rid = f"rId{100 + len(self.rels)}"
        self.rels.append((rid, kind, target, external))
        if path:
            self.files[path] = data
        return rid

    def image(self, w=60, h=30, color=(40, 120, 200)):
        n = len(self.files) + 1
        return self.rel("image", f"media/img{n}.png", f"word/media/img{n}.png", png(w, h, color))

    def part(self, kind, xml_root, inner):
        n = len(self.files) + 1
        fname = f"{kind}{n}.xml"
        xml = f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{xml_root} {NS}>{inner}</w:{xml_root}>'
        return self.rel(kind, fname, f"word/{fname}", xml.encode())

    def save(self, out_dir):
        path = os.path.join(out_dir, self.name + ".docx")
        z = zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED)
        ct = ['<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>',
              '<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>',
              '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>']
        z.writestr("_rels/.rels", '<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                   '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>')
        rels = [("rIdS", "styles", "styles.xml", False), ("rIdT", "theme", "theme/theme1.xml", False), ("rIdSet", "settings", "settings.xml", False)] + self.rels
        z.writestr("word/styles.xml", STYLES)
        z.writestr("word/theme/theme1.xml", THEME)
        z.writestr("word/settings.xml", f'<w:settings {NS}><w:defaultTabStop w:val="840"/>{self.settings}<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>')
        if self.numbering:
            z.writestr("word/numbering.xml", f'<w:numbering {NS}>{self.numbering}</w:numbering>')
            rels.append(("rIdN", "numbering", "numbering.xml", False))
        for kind, items in (("footnotes", self.footnotes), ("endnotes", self.endnotes)):
            if items:
                tag = kind[:-1]
                body = (f'<w:{tag} w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:{tag}>'
                        f'<w:{tag} w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:{tag}>')
                for i, t in enumerate(items, 1):
                    ref = "footnoteRef" if tag == "footnote" else "endnoteRef"
                    body += (f'<w:{tag} w:id="{i}"><w:p><w:pPr><w:pStyle w:val="FootnoteText"/></w:pPr><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:{ref}/></w:r>'
                             f'{r(" " + t)}</w:p></w:{tag}>')
                z.writestr(f"word/{kind}.xml", f'<w:{kind} {NS}>{body}</w:{kind}>')
                rels.append((f"rId{kind}", kind, f"{kind}.xml", False))
        for path, data in self.files.items():
            z.writestr(path, data)
        rx = "".join(f'<Relationship Id="{i}" Type="{REL}{k}" Target="{t}"{" TargetMode=\"External\"" if ext else ""}/>' for i, k, t, ext in rels)
        z.writestr("word/_rels/document.xml.rels", f'<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rx}</Relationships>')
        z.writestr("[Content_Types].xml", f'<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">{"".join(ct)}</Types>')
        z.writestr("word/document.xml", f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NS}><w:body>{"".join(self.body)}{self.sect}</w:body></w:document>')
        z.close()


ASSERTS = {}


def expect(doc, desc, js):
    ASSERTS.setdefault(doc.name, []).append([desc, js])


def build(out):
    docs = []

    # ---------------------------------------------------------------- styles / characters
    d = Doc("01_char_format"); docs.append(d)
    d.add(p(r("太字", "<w:b/>") + r("斜体", "<w:i/>") + r("二重取消", "<w:dstrike/>") + r("取消線", "<w:strike/>")
            + r("下線二重", '<w:u w:val="double"/>') + r("波線", '<w:u w:val="wave"/>') + r("赤", '<w:color w:val="FF0000"/>')
            + r("黄色", '<w:highlight w:val="yellow"/>') + r("網掛け", '<w:shd w:val="clear" w:fill="CCCCCC"/>')
            + r("x") + r("2", '<w:vertAlign w:val="superscript"/>') + r("H") + r("2", '<w:vertAlign w:val="subscript"/>') + r("O")))
    d.add(p(r("small caps", "<w:smallCaps/>") + r(" all caps", "<w:caps/>") + r(" 字間広め", '<w:spacing w:val="60"/>')
            + r(" 傍点", '<w:em w:val="dot"/>') + r(" 長体50%", '<w:w w:val="50"/>') + r(" 隠し文字", "<w:vanish/>") + r("スタイル隠し", '<w:rStyle w:val="Hidden"/>')
            + r(" 文字スタイル", '<w:rStyle w:val="Strong"/>') + r(" 派生スタイル", '<w:rStyle w:val="StrongBig"/>')))
    d.add(p('<w:r><w:ruby><w:rubyPr><w:rubyAlign w:val="distributeSpace"/><w:hps w:val="10"/><w:hpsRaise w:val="18"/><w:hpsBaseText w:val="21"/><w:lid w:val="ja-JP"/></w:rubyPr>'
            '<w:rt><w:r><w:t>かんじ</w:t></w:r></w:rt><w:rubyBase><w:r><w:t>漢字</w:t></w:r></w:rubyBase></w:ruby></w:r>' + r("にルビ")))
    d.add(p(r("ＭＳゴシック指定", '<w:rFonts w:ascii="ＭＳ ゴシック" w:eastAsia="ＭＳ ゴシック" w:hAnsi="ＭＳ ゴシック"/>') + r(" Arial and 日本語", '<w:rFonts w:ascii="Arial" w:hAnsi="Arial"/>')))
    expect(d, "hidden text not shown", "!document.querySelector('#pages').textContent.includes('隠し文字') && !document.querySelector('#pages').textContent.includes('スタイル隠し')")
    expect(d, "bold run is bold", "styleOf('太字').fontWeight >= 700")
    expect(d, "character style colour", "styleOf('文字スタイル').color === 'rgb(192, 0, 0)'")
    expect(d, "derived char style size 14pt and bold", "Math.abs(parseFloat(styleOf('派生スタイル').fontSize) - 14*PX) < 0.05 && styleOf('派生スタイル').fontWeight >= 700")
    expect(d, "superscript smaller than base", "parseFloat(styleOf('2').fontSize) < 14")
    expect(d, "ruby rendered", "!!document.querySelector('#pages ruby rt') && document.querySelector('#pages ruby rt').textContent === 'かんじ'")
    expect(d, "highlight", "styleOf('黄色').backgroundColor === 'rgb(255, 255, 0)'")
    expect(d, "50% scaled text does not leave a gap", "(() => { const sp = findText(' 長体50%').node.parentElement; const nx = findText(' 文字スタイル').node.parentElement; return Math.abs(nx.getBoundingClientRect().left - sp.getBoundingClientRect().right) < 1.5; })()")
    expect(d, "caps", "styleOf(' all caps').textTransform === 'uppercase'")

    # ---------------------------------------------------------------- paragraphs
    d = Doc("02_paragraph_format"); docs.append(d)
    d.add(p("見出し１のテスト", '<w:pStyle w:val="Heading1"/>'))
    d.add(p("見出し２は見出し１を継承", '<w:pStyle w:val="Heading2"/>'))
    d.add(p("中央揃え", '<w:jc w:val="center"/>'), p("右揃え", '<w:jc w:val="right"/>'))
    d.add(p("均等割り付け", '<w:jc w:val="distribute"/><w:ind w:right="6000"/>'))
    d.add(p("字下げ一文字：" + LOREM, '<w:ind w:firstLineChars="100" w:firstLine="210"/>'))
    d.add(p("ぶら下げ：" + LOREM, '<w:ind w:left="840" w:hanging="420"/>'))
    d.add(p("左右インデント：" + LOREM, '<w:ind w:leftChars="200" w:left="420" w:rightChars="200" w:right="420"/>'))
    d.add(p("固定行間20pt：" + LOREM, '<w:spacing w:line="400" w:lineRule="exact"/>'))
    d.add(p("2行：" + LOREM, '<w:spacing w:line="480" w:lineRule="auto"/>'))
    d.add(p("段落前後12pt", '<w:spacing w:before="240" w:after="240"/>'))
    d.add(p("枠線と網掛け：" + LOREM, '<w:pBdr><w:top w:val="single" w:sz="12" w:space="1" w:color="FF0000"/><w:left w:val="double" w:sz="4" w:space="4" w:color="0000FF"/>'
            '<w:bottom w:val="dotted" w:sz="8" w:space="1" w:color="00AA00"/><w:right w:val="single" w:sz="4" w:space="4"/></w:pBdr><w:shd w:val="clear" w:fill="EEEEEE"/>'))
    d.add(p("リスト段落A", '<w:pStyle w:val="ListPara"/>'), p("リスト段落B（間隔なし）", '<w:pStyle w:val="ListPara"/>'), p("通常段落"))
    expect(d, "heading font from theme major", "styleOf('見出し１のテスト').fontFamily.includes('Arial')")
    expect(d, "heading2 inherits bold + italic", "styleOf('見出し２は見出し１を継承').fontWeight >= 700 && styleOf('見出し２は見出し１を継承').fontStyle === 'italic'")
    expect(d, "first line indent 1 char = 10.5pt", "Math.abs(parseFloat(paraOf('字下げ一文字').style.textIndent) - 10.5) < 0.1")
    expect(d, "hanging indent", "parseFloat(paraOf('ぶら下げ').style.textIndent) === -21 && parseFloat(paraOf('ぶら下げ').style.marginLeft) === 42")
    expect(d, "char indents 2 chars = 21pt", "Math.abs(parseFloat(paraOf('左右インデント').style.marginLeft) - 21) < 0.1")
    expect(d, "exact line height 20pt", "paraOf('固定行間20pt').style.lineHeight === '20pt'")
    expect(d, "contextual spacing removes gap between list paras", "!paraOf('リスト段落A').style.paddingBottom && paraOf('リスト段落B').style.paddingBottom === '12pt'")
    expect(d, "right aligned", "getComputedStyle(paraOf('右揃え')).textAlign === 'right'")

    # ---------------------------------------------------------------- tabs
    d = Doc("03_tabs"); docs.append(d)
    tabs = '<w:tabs><w:tab w:val="left" w:pos="2000"/><w:tab w:val="center" w:pos="4250"/><w:tab w:val="right" w:leader="dot" w:pos="8504"/></w:tabs>'
    d.add(p(r("A") + "<w:r><w:tab/></w:r>" + r("left") + "<w:r><w:tab/></w:r>" + r("center") + "<w:r><w:tab/></w:r>" + r("right"), tabs))
    d.add(p(r("第1章　はじめに") + "<w:r><w:tab/></w:r>" + r("12"), '<w:tabs><w:tab w:val="right" w:leader="dot" w:pos="8504"/></w:tabs>'))
    d.add(p(r("既定") + "<w:r><w:tab/></w:r>" + r("次")))
    d.add(p(r("既定タブ") + "<w:r><w:tab/></w:r>" + r("次の次")))
    d.add(p(r("小数点") + "<w:r><w:tab/></w:r>" + r("123.45"), '<w:tabs><w:tab w:val="decimal" w:pos="5000"/></w:tabs>'))
    expect(d, "right tab ends at 425.2pt", "Math.abs(rightOf('right') - 425.2) < 2")
    expect(d, "centre tab centred at 212.5pt", "Math.abs(centerOf('center') - 212.5) < 2")
    expect(d, "left tab at 100pt", "Math.abs(leftOf('left') - 100) < 1.5")
    expect(d, "dot leader present", "!!document.querySelector('#pages .tab.l-dot')")
    expect(d, "default tab stop 42pt", "Math.abs(leftOf('次') - 42) < 1.5")
    expect(d, "text ending exactly on a stop jumps to the next (84pt)", "Math.abs(leftOf('次の次') - 84) < 1.5")
    expect(d, "decimal tab aligns the point at 250pt", "Math.abs(leftOf('123.45') + textWidth('123') - 250) < 3")

    # ---------------------------------------------------------------- numbering
    d = Doc("04_numbering"); docs.append(d)
    d.numbering = ('<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="420" w:hanging="420"/></w:pPr></w:lvl>'
                   '<w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1.%2"/><w:pPr><w:ind w:left="840" w:hanging="420"/></w:pPr></w:lvl>'
                   '<w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="(%3)"/><w:pPr><w:ind w:left="1260" w:hanging="420"/></w:pPr></w:lvl></w:abstractNum>'
                   '<w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val=""/><w:pPr><w:ind w:left="420" w:hanging="420"/></w:pPr><w:rPr><w:rFonts w:ascii="Symbol" w:hAnsi="Symbol" w:hint="default"/></w:rPr></w:lvl></w:abstractNum>'
                   '<w:abstractNum w:abstractNumId="2"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimalEnclosedCircle"/><w:lvlText w:val="%1"/><w:pPr><w:ind w:left="420" w:hanging="420"/></w:pPr></w:lvl></w:abstractNum>'
                   '<w:abstractNum w:abstractNumId="3"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="ideographTraditional"/><w:lvlText w:val="%1．"/><w:suff w:val="space"/></w:lvl>'
                   '<w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="aiueoFullWidth"/><w:lvlText w:val="(%2)"/></w:lvl>'
                   '<w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="japaneseCounting"/><w:lvlText w:val="第%3条"/><w:suff w:val="nothing"/></w:lvl>'
                   '<w:lvl w:ilvl="3"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%4."/></w:lvl></w:abstractNum>'
                   '<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>'
                   '<w:num w:numId="3"><w:abstractNumId w:val="2"/></w:num><w:num w:numId="4"><w:abstractNumId w:val="3"/></w:num>'
                   '<w:num w:numId="5"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num>')
    num = lambda n, l=0: f'<w:numPr><w:ilvl w:val="{l}"/><w:numId w:val="{n}"/></w:numPr>'
    d.add(p("一つ目", num(1)), p("二つ目", num(1)), p("子A", num(1, 1)), p("子B", num(1, 1)), p("孫", num(1, 2)), p("三つ目", num(1)), p("子C", num(1, 1)))
    d.add(p("黒丸", num(2)), p("丸数字1", num(3)), p("丸数字2", num(3)))
    d.add(p("甲", num(4)), p("アイウ", num(4, 1)), p("漢数字", num(4, 2)), p("ローマ", num(4, 3)), p("乙", num(4)))
    d.add(p("5から開始", num(5)), p("6になる", num(5)), p("番号なし", num(0)))
    expect(d, "decimal sequence + restart of level 2", "labels().slice(0,7).join('|') === '1.|2.|2.1|2.2|(a)|3.|3.1'")
    expect(d, "symbol bullet mapped to •", "labels()[7] === '•'")
    expect(d, "enclosed circle", "labels()[8] === '①' && labels()[9] === '②'")
    expect(d, "japanese formats", "labels().slice(10,15).join('|') === '甲．|(ア)|第一条|I.|乙．'")
    expect(d, "startOverride shares counter?", "labels().slice(15).join('|') === '5.|6.'")
    expect(d, "numId 0 has no label", "!paraOf('番号なし').querySelector('.lbl')")
    expect(d, "text after label aligned at indent (21pt)", "Math.abs(leftOf('一つ目') - 21) < 1.5")

    # ---------------------------------------------------------------- tables
    d = Doc("05_tables"); docs.append(d)
    hdr = '<w:tblHeader/>'
    d.add(p("結合と罫線"))
    d.add(tbl([tr([tc("横結合", '<w:gridSpan w:val="2"/>', 4000), tc("C1")]),
               tr([tc("縦結合", '<w:vMerge w:val="restart"/><w:vAlign w:val="center"/>'), tc("B2"), tc("C2", '<w:shd w:val="clear" w:fill="FFFF00"/>')]),
               tr([tc("", '<w:vMerge/>'), tc("B3"), tc("太罫", '<w:tcBorders><w:bottom w:val="single" w:sz="24" w:color="FF0000"/></w:tcBorders>')])],
              [2000, 2000, 2000]))
    d.add(p(""), p("条件付き書式（見出し行と縞）"))
    d.add(tbl([tr([tc(x) for x in ("項目", "値", "備考")])] + [tr([tc(f"行{i}"), tc(str(i * 10)), tc("-")]) for i in range(1, 5)], [2500, 2500, 3000], style="Banded"))
    d.add(p(""), p("入れ子の表と中央寄せ"))
    inner = tbl([tr([tc("内1", w=1000), tc("内2", w=1000)])], [1000, 1000])
    d.add(tbl([tr([tc("外", w=2000), tc(inner + p(""), w=3000)])], [2000, 3000], tblpr='<w:jc w:val="center"/>'))
    d.add(p(""), p("gridBefore と固定高さ"))
    d.add(tbl([tr([tc("A"), tc("B"), tc("C")]), tr([tc("後ろ寄せ"), tc("X")], '<w:gridBefore w:val="1"/><w:trHeight w:val="1000" w:hRule="exact"/>')], [2000, 2000, 2000]))
    d.add(p(""), p("ページをまたぐ長い表（見出し行の繰り返し・縦結合を含む）", '<w:pageBreakBefore/>'))
    rows = [tr([tc("No"), tc("名称"), tc("内容")], hdr)]
    for i in range(1, 91):
        merge = '<w:vMerge w:val="restart"/>' if i % 10 == 1 else '<w:vMerge/>' if i % 10 == 2 else ''
        rows.append(tr([tc(str(i)), tc(f"名称{i}" if i % 10 != 2 else "", merge), tc(f"内容{i} " + "説明文" * (i % 3 + 1))]))
    d.add(tbl(rows, [1200, 2500, 4800]))
    d.add(p("表の後の段落"))
    expect(d, "colspan", "!!cellOf('横結合') && cellOf('横結合').colSpan === 2")
    expect(d, "rowspan", "cellOf('縦結合').rowSpan === 2")
    expect(d, "cell shading", "getComputedStyle(cellOf('C2')).backgroundColor === 'rgb(255, 255, 0)'")
    expect(d, "cell border override 3pt red", "getComputedStyle(cellOf('太罫')).borderBottomColor === 'rgb(255, 0, 0)'")
    expect(d, "banded: first row style", "getComputedStyle(cellOf('項目')).backgroundColor === 'rgb(68, 114, 196)' && styleOf('項目').color === 'rgb(255, 255, 255)'")
    expect(d, "banded: band1 rows shaded, band2 not", "getComputedStyle(cellOf('行1')).backgroundColor === 'rgb(217, 226, 243)' && getComputedStyle(cellOf('行2')).backgroundColor === 'rgba(0, 0, 0, 0)'")
    expect(d, "nested table exists", "!!cellOf('内1') && cellOf('内1').closest('table').parentElement.closest('table') !== null")
    expect(d, "long table spans pages with header repeated", "pageOf('内容90') > pageOf('内容1') && document.querySelectorAll('#pages tr[data-clone]').length >= 1")
    expect(d, "every page after split starts with header row", "[...document.querySelectorAll('#pages .page')].filter(pg => pg.textContent.includes('内容4')).every(pg => !pg.querySelector('table.t') || [...pg.querySelectorAll('table.t')].some(t => t.rows[0].textContent.includes('名称')))")
    expect(d, "rows all present once", "[...Array(90).keys()].every(i => countText('内容' + (i+1) + ' ') === 1)")
    expect(d, "fixed height row is 50pt", "Math.abs(rowOf('後ろ寄せ').getBoundingClientRect().height / PX - 50) < 2")

    # ---------------------------------------------------------------- images, shapes
    d = Doc("06_images"); docs.append(d)
    img = d.image(120, 60)
    big = d.image(10, 10, (200, 50, 50))
    d.add(p(r("インライン画像→") + inline_img(img, 1905000, 952500) + r("←ここ")))
    d.add(p(anchor_img(big, 1270000, 1270000, '<wp:wrapSquare wrapText="bothSides"/>', '<wp:positionH relativeFrom="column"><wp:align>right</wp:align></wp:positionH>',
                       '<wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>') + r("四角形の折り返し：" + LOREM * 3)))
    d.add(p(anchor_img(img, 1905000, 952500, '<wp:wrapNone/>', '<wp:positionH relativeFrom="page"><wp:posOffset>5400000</wp:posOffset></wp:positionH>',
                       '<wp:positionV relativeFrom="page"><wp:posOffset>9000000</wp:posOffset></wp:positionV>', behind=1, i=5) + r("背面の画像（ページ基準）")))
    d.add(p(textbox("テキストボックスの中身", 1800000, 600000, '<wp:positionH relativeFrom="margin"><wp:posOffset>0</wp:posOffset></wp:positionH>',
                    '<wp:positionV relativeFrom="paragraph"><wp:posOffset>200000</wp:posOffset></wp:positionV>') + r("テキストボックスのアンカー段落")))
    d.add(p(""), p(""), p(""))
    huge = d.image(10, 10, (0, 160, 0))
    d.add(p(inline_img(huge, 5400000, 9000000, 9)), p("巨大画像の後"))
    expect(d, "inline image size 150x75pt", "Math.abs(document.querySelector('#pages img.img').getBoundingClientRect().width / PX - 150) < 1")
    expect(d, "square wrap floats right", "getComputedStyle(document.querySelector('#pages .flt')).float === 'right'")
    expect(d, "page-anchored image at x=425.2pt y=708.7pt", "(() => { const a = [...document.querySelectorAll('#pages .anc')].find(a => a.querySelector('img')); const pr = a.closest('.page').getBoundingClientRect(); const r = a.getBoundingClientRect(); return Math.abs((r.left - pr.left)/PX - 425.2) < 1.5 && Math.abs((r.top - pr.top)/PX - 708.66) < 1.5; })()")
    expect(d, "behind-text image has negative z", "[...document.querySelectorAll('#pages .anc')].some(a => getComputedStyle(a).zIndex === '-1')")
    expect(d, "textbox text rendered once", "countText('テキストボックスの中身') === 1")
    expect(d, "textbox 15.75pt below anchor paragraph top", "(() => { const a = document.querySelector('#pages .anc .txbx').parentElement; const pp = paraOf('テキストボックスのアンカー段落'); return Math.abs((a.getBoundingClientRect().top - pp.getBoundingClientRect().top)/PX - 15.75) < 1.5; })()")
    expect(d, "huge image goes to its own page", "pageOf('巨大画像の後') >= 2")

    # ---------------------------------------------------------------- headers, footers, fields
    d = Doc("07_headers_fields"); docs.append(d)
    hdef = d.part("header", "hdr", p(r("通常ヘッダー") + "<w:r><w:tab/></w:r>" + r("中央") + "<w:r><w:tab/></w:r>" + r("右端"), '<w:pStyle w:val="Header"/>'))
    hfirst = d.part("header", "hdr", p("表紙ヘッダー"))
    heven = d.part("header", "hdr", p("偶数ページヘッダー"))
    fdef = d.part("footer", "ftr", p(r("ページ ") + fld("PAGE", "9") + r(" / ") + fld("NUMPAGES", "9"), '<w:jc w:val="center"/>'))
    d.settings = '<w:evenAndOddHeaders/>'
    hf = (f'<w:headerReference w:type="default" r:id="{hdef}"/><w:headerReference w:type="first" r:id="{hfirst}"/><w:headerReference w:type="even" r:id="{heven}"/>'
          f'<w:footerReference w:type="default" r:id="{fdef}"/><w:footerReference w:type="even" r:id="{fdef}"/><w:footerReference w:type="first" r:id="{fdef}"/>')
    d.sect = sect("<w:titlePg/>", hf=hf)
    for i in range(1, 5):
        d.add(p(f"ページ{i}の本文"), p(f'<w:fldSimple w:instr=" PAGE "><w:r><w:t>99</w:t></w:r></w:fldSimple>' + r(" ページ目（fldSimple）")))
        if i < 4:
            d.add(p('<w:r><w:br w:type="page"/></w:r>'))
    expect(d, "4 pages", "pagesN() === 4")
    expect(d, "first page uses first header", "pageText(1, '.hdr').includes('表紙ヘッダー')")
    expect(d, "even page uses even header", "pageText(2, '.hdr').includes('偶数ページヘッダー') && pageText(4, '.hdr').includes('偶数ページヘッダー')")
    expect(d, "odd page uses default header", "pageText(3, '.hdr').includes('通常ヘッダー')")
    expect(d, "footer page numbers", "[1,2,3,4].every(i => pageText(i, '.ftr').replace(/\\s/g,'') === 'ページ' + i + '/4')")
    expect(d, "fldSimple PAGE in body", "pageText(3, '.flow').includes('3 ページ目')")
    expect(d, "header right tab at right margin", "(() => { const h = document.querySelectorAll('#pages .page')[2].querySelector('.hdr'); const e = [...h.querySelectorAll('span')].find(s => s.textContent === '右端'); return Math.abs((e.getBoundingClientRect().right - h.getBoundingClientRect().left)/PX - 425.2) < 2; })()")

    # ---------------------------------------------------------------- sections
    d = Doc("08_sections"); docs.append(d)
    d.add(p("縦向き1ページ目"), p(r("次は横向き"), "<w:sectPr>" + sect_inner() + "</w:sectPr>"))
    d.add(p("横向きのページ"), p("", "<w:sectPr>" + sect_inner(w=16838, h=11906) + "</w:sectPr>"))
    d.add(p("ローマ数字のページ番号から開始"), p("", "<w:sectPr>" + sect_inner('<w:pgNumType w:fmt="lowerRoman" w:start="3"/>', hf=f'<w:footerReference w:type="default" r:id="{d.part("footer", "ftr", p(fld("PAGE", "1")))}"/>') + "</w:sectPr>"))
    d.add(p("段組みの前（1段）"), p("", "<w:sectPr>" + sect_inner('<w:type w:val="continuous"/>') + "</w:sectPr>"))
    for i in range(1, 30):
        d.add(p(f"二段組{i}：" + LOREM[:40]))
    d.add(p("", "<w:sectPr>" + sect_inner('<w:type w:val="continuous"/><w:cols w:num="2" w:space="425" w:sep="1"/>') + "</w:sectPr>"))
    d.add(p("段組みの後（1段に戻る）"))
    d.sect = sect('<w:type w:val="continuous"/>')
    expect(d, "landscape page is wider than tall", "(() => { const pg = pageEl(pageOf('横向きのページ')); return pg.offsetWidth > pg.offsetHeight; })()")
    expect(d, "roman page number iii", "pageText(pageOf('ローマ数字のページ番号から開始'), '.ftr').trim() === 'iii'")
    expect(d, "two columns used", "!!document.querySelector('#pages .flow.mc')")
    expect(d, "single column text on same page before columns", "pageOf('段組みの前（1段）') === pageOf('二段組1：')")
    expect(d, "column 2 is right of column 1", "(() => { const a = paraOf('二段組1：').getBoundingClientRect(), b = paraOf('二段組29：').getBoundingClientRect(); return pageOf('二段組1：') !== pageOf('二段組29：') || b.left > a.left + 100; })()")
    expect(d, "text after columns appears", "countText('段組みの後（1段に戻る）') === 1")

    # ---------------------------------------------------------------- notes
    d = Doc("09_footnotes"); docs.append(d)
    d.footnotes = [f"脚注その{i}。" + ("長い脚注の本文。" * (i % 3)) for i in range(1, 13)]
    d.endnotes = ["文末脚注その1。", "文末脚注その2。"]
    fid = 1
    for i in range(1, 40):
        c = r(f"本文{i}：" + LOREM[:50])
        if i % 3 == 0 and fid <= 12:
            c += f'<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="{fid}"/></w:r>'
            fid += 1
        if i in (10, 20):
            c += f'<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:endnoteReference w:id="{1 if i == 10 else 2}"/></w:r>'
        d.add(p(c))
    expect(d, "every footnote shown once", "[...Array(12).keys()].every(i => countText('脚注その' + (i+1) + '。', '#pages .fnarea') === 1)")
    expect(d, "footnote on same page as its reference", "[...document.querySelectorAll('#pages .fnref')].every(ref => ref.closest('.page').querySelector('.fnarea .fn[data-fn=\"' + ref.dataset.fn + '\"]'))")
    expect(d, "footnote numbers sequential", "[...document.querySelectorAll('#pages .fnref')].map(x => x.textContent).join(',') === '1,2,3,4,5,6,7,8,9,10,11,12'")
    expect(d, "footnote area does not overlap body", "[...document.querySelectorAll('#pages .page')].every(pg => { const f = pg.querySelector('.fnarea'); if (!f.children.length) return true; const fr = f.getBoundingClientRect(); return [...pg.querySelectorAll('.flow > *')].every(b => b.getBoundingClientRect().bottom - (parseFloat(b.style.paddingBottom)||0)*PX <= fr.top + 2); })")
    expect(d, "endnotes at end", "pageText(pagesN(), '.flow').includes('文末脚注その2。')")

    # ---------------------------------------------------------------- pagination controls
    d = Doc("10_pagination"); docs.append(d)
    for i in range(1, 33):
        d.add(p(f"埋め草{i}"))
    d.add(p("次と一緒（見出し）", '<w:pStyle w:val="Heading1"/>'))
    d.add(p("見出しの次の段落。" + LOREM * 2))
    d.add(p("段落を分割しない：" + LOREM * 3, '<w:keepLines/>'))
    d.add(p("改ページ前指定", '<w:pageBreakBefore/>'))
    d.add(p("一段落がページより長い：" + LOREM * 40))
    d.add(p(r("同じ段落の中の改ページ前") + '<w:r><w:br w:type="page"/></w:r>' + r("改ページ後の続き")))
    d.add(p("最後の段落"))
    expect(d, "keepNext heading stays with next paragraph", "pageOf('次と一緒（見出し）') === pageOf('見出しの次の段落。')")
    expect(d, "keepLines paragraph not split", f"paraOf('段落を分割しない').textContent.length === {len('段落を分割しない：' + LOREM * 3)}")
    expect(d, "pageBreakBefore starts page", "pageEl(pageOf('改ページ前指定')).querySelector('.flow > *').textContent.includes('改ページ前指定')")
    expect(d, "very long paragraph split over pages with all text", "countText('一段落がページより長い') === 1 && pageOf('改ページ後の続き') - pageOf('一段落がページより長い') >= 2")
    expect(d, "in-paragraph page break", "pageOf('改ページ後の続き') === pageOf('同じ段落の中の改ページ前') + 1")
    expect(d, "no page is overfull", "noOverflow()")

    # ---------------------------------------------------------------- revisions, sdt, links, misc
    d = Doc("11_misc"); docs.append(d)
    link = d.rel("hyperlink", "https://example.com/", external=True)
    d.add(p(r("挿入前") + '<w:ins w:id="1" w:author="a"><w:r><w:t>挿入された文字</w:t></w:r></w:ins>'
            + '<w:del w:id="2" w:author="a"><w:r><w:delText>削除された文字</w:delText></w:r></w:del>' + r("変更後")))
    d.add('<w:sdt><w:sdtPr><w:alias w:val="block"/></w:sdtPr><w:sdtContent>' + p("コンテンツコントロール内の段落") + '</w:sdtContent></w:sdt>')
    d.add(p(r("インライン") + '<w:sdt><w:sdtPr/><w:sdtContent><w:r><w:t>コントロール</w:t></w:r></w:sdtContent></w:sdt>'))
    d.add(p(f'<w:hyperlink r:id="{link}"><w:r><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr><w:t>外部リンク</w:t></w:r></w:hyperlink>'
            + r("・") + '<w:hyperlink w:anchor="mark1"><w:r><w:t>内部リンク</w:t></w:r></w:hyperlink>'))
    d.add(p('<w:bookmarkStart w:id="0" w:name="mark1"/>' + r("しおり先") + '<w:bookmarkEnd w:id="0"/>'))
    d.add(p(r("記号") + '<w:r><w:sym w:font="Wingdings" w:char="F0FC"/></w:r>' + r("ノーブレーク") + "<w:r><w:noBreakHyphen/></w:r>" + r("ハイフン")))
    d.add(p(r("改行") + "<w:r><w:br/></w:r>" + r("次の行")))
    d.add(p(r("右から左") , '<w:bidi/>'))
    d.add(p(fld('HYPERLINK "https://example.com"', "フィールドの結果テキスト")))
    d.add(p('<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> IF 1 = 1 "</w:instrText></w:r>' + fld("PAGE", "1") + '<w:r><w:instrText>" "x" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>' + r("入れ子フィールド結果") + '<w:r><w:fldChar w:fldCharType="end"/></w:r>'))
    d.add('<w:customXml w:element="x">' + p("customXml内の段落") + '</w:customXml>')
    expect(d, "inserted shown, deleted hidden", "countText('挿入された文字') === 1 && countText('削除された文字') === 0")
    expect(d, "sdt block + inline", "countText('コンテンツコントロール内の段落') === 1 && countText('インラインコントロール') === 1")
    expect(d, "hyperlinks", "document.querySelectorAll('#pages a.hl').length === 2")
    expect(d, "bookmark target", "!!document.getElementById('mark1')")
    expect(d, "wingdings check mark", "document.querySelector('#pages').textContent.includes('記号✓')")
    expect(d, "line break", "paraOf('改行').querySelectorAll('br').length === 1")
    expect(d, "nested field shows only outer result", "countText('入れ子フィールド結果') === 1 && !document.querySelector('#pages').textContent.includes('IF 1')")
    expect(d, "customXml", "countText('customXml内の段落') === 1")

    # ---------------------------------------------------------------- grids
    d = Doc("12_grid"); docs.append(d)
    d.sect = sect('<w:docGrid w:type="linesAndChars" w:linePitch="360" w:charSpace="1453"/>')
    d.add(p("行と文字数を指定：" + LOREM * 2))
    d.add(p(r("BIG文字", '<w:sz w:val="40"/>')))
    d.add(p("グリッド無視：" + LOREM, '<w:snapToGrid w:val="0"/>'))
    expect(d, "grid line height 18pt", "paraOf('行と文字数を指定').style.lineHeight === '18pt'")
    expect(d, "20pt text takes two grid lines (36pt)", "paraOf('BIG文字').style.lineHeight === '36pt'")
    expect(d, "snapToGrid off ignores grid", "paraOf('グリッド無視').style.lineHeight !== '18pt'")
    expect(d, "char spacing applied", "!!paraOf('行と文字数を指定').querySelector('span[style*=\"letter-spacing\"]')")

    # ---------------------------------------------------------------- edge cases
    d = Doc("13_empty"); docs.append(d)
    expect(d, "one blank page", "pagesN() === 1")
    d = Doc("14_only_table"); docs.append(d)
    d.add(tbl([tr([tc("唯一の表")])], [3000]))
    expect(d, "table shown", "countText('唯一の表') === 1")
    d = Doc("15_tall_row"); docs.append(d)
    d.add(tbl([tr([tc("".join(p(f"高い行の中の段落{i}") for i in range(80)))]), tr([tc("次の行")])], [5000]))
    d.add(p("表の後"))
    expect(d, "terminates and shows all", "countText('次の行') === 1 && countText('表の後') === 1")
    d = Doc("16_many_pages"); docs.append(d)
    for i in range(1, 3001):
        d.add(p(f"段落番号{i}。" + EN))
    expect(d, "all paragraphs present", "countText('段落番号3000。') === 1 && countText('段落番号1。') === 1")

    for doc in docs:
        doc.save(out)
    with open(os.path.join(out, "asserts.json"), "w") as f:
        json.dump(ASSERTS, f, ensure_ascii=False, indent=1)
    print(f"{len(docs)} documents")


if __name__ == "__main__":
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    build(out)
