"""Generate small sample documents for the CI smoke tests.

    pip install python-pptx python-docx openpyxl
    python scripts/make-samples.py OUT_DIR

Writes sample.pptx, sample.xlsx and sample.docx (plus a few extra .docx files) to OUT_DIR.
"""

import os
import sys

from docx import Document
from docx.shared import Pt, RGBColor
from openpyxl import Workbook
from openpyxl.chart import BarChart, Reference
from openpyxl.styles import Alignment, Border, Font, PatternFill, Side
from pptx import Presentation
from pptx.chart.data import CategoryChartData
from pptx.dml.color import RGBColor as PptColor
from pptx.enum.chart import XL_CHART_TYPE
from pptx.enum.shapes import MSO_SHAPE
from pptx.util import Inches
from pptx.util import Pt as PptPt


def make_pptx(path):
    prs = Presentation()
    s = prs.slides.add_slide(prs.slide_layouts[0])
    s.shapes.title.text = "サンプル プレゼンテーション"
    s.placeholders[1].text = "Office Viewers smoke test"

    s = prs.slides.add_slide(prs.slide_layouts[1])
    s.shapes.title.text = "箇条書き"
    body = s.placeholders[1].text_frame
    body.text = "1 つ目の項目"
    for t, lvl in (("2 つ目の項目", 0), ("下の階層", 1), ("English text", 0)):
        p = body.add_paragraph()
        p.text = t
        p.level = lvl

    s = prs.slides.add_slide(prs.slide_layouts[5])
    s.shapes.title.text = "図形と表"
    for i, kind in enumerate((MSO_SHAPE.ROUNDED_RECTANGLE, MSO_SHAPE.OVAL, MSO_SHAPE.RIGHT_ARROW)):
        sh = s.shapes.add_shape(kind, Inches(0.5 + i * 3), Inches(1.8), Inches(2.5), Inches(1.4))
        sh.fill.solid()
        sh.fill.fore_color.rgb = PptColor(0x44, 0x72, 0xC4 - i * 0x30)
        sh.text_frame.text = f"図形 {i + 1}"
    tbl = s.shapes.add_table(3, 3, Inches(0.5), Inches(3.8), Inches(9), Inches(1.5)).table
    for r in range(3):
        for c in range(3):
            tbl.cell(r, c).text = "見出し" if r == 0 else f"{r}-{c}"

    s = prs.slides.add_slide(prs.slide_layouts[5])
    s.shapes.title.text = "グラフ"
    data = CategoryChartData()
    data.categories = ["1月", "2月", "3月", "4月"]
    data.add_series("東京", (12, 18, 15, 21))
    data.add_series("大阪", (9, 11, 16, 14))
    s.shapes.add_chart(XL_CHART_TYPE.COLUMN_CLUSTERED, Inches(1), Inches(1.6), Inches(8), Inches(5), data)
    prs.save(path)


def make_xlsx(path):
    wb = Workbook()
    ws = wb.active
    ws.title = "売上"
    ws.append(["月", "東京", "大阪", "合計"])
    values = [(120, 95), (135, 88), (150, 102), (142, 110), (160, 120), (171, 99),
              (158, 131), (166, 125), (149, 118), (175, 140), (182, 133), (199, 150)]
    for m, (a, b) in enumerate(values, 1):
        ws.append([f"{m}月", a, b, a + b])  # values, not formulas: viewers show saved results
    head = Font(bold=True, color="FFFFFF")
    fill = PatternFill("solid", fgColor="107C41")
    thin = Side(style="thin")
    for c in ws[1]:
        c.font, c.fill, c.alignment = head, fill, Alignment(horizontal="center")
    for row in ws.iter_rows(min_row=2, max_row=13, min_col=1, max_col=4):
        for c in row:
            c.border = Border(left=thin, right=thin, top=thin, bottom=thin)
            if c.column > 1:
                c.number_format = "#,##0"
    ch = BarChart()
    ch.title = "月別売上"
    ch.add_data(Reference(ws, min_col=2, min_row=1, max_col=3, max_row=13), titles_from_data=True)
    ch.set_categories(Reference(ws, min_col=1, min_row=2, max_row=13))
    ws.add_chart(ch, "F2")
    wb.save(path)


def make_docx(path):
    d = Document()
    d.add_heading("サンプル文書", 0)
    p = d.add_paragraph("これは Office Viewers の動作確認用の文書です。")
    r = p.add_run("太字")
    r.bold = True
    p.add_run("、")
    r = p.add_run("赤い文字")
    r.font.color.rgb = RGBColor(0xC0, 0, 0)
    p.add_run("、")
    r = p.add_run("大きな文字")
    r.font.size = Pt(16)
    p.add_run("。")
    d.add_heading("箇条書き", 1)
    for t in ("項目 1", "項目 2", "項目 3"):
        d.add_paragraph(t, style="List Bullet")
    d.add_heading("表", 1)
    t = d.add_table(rows=4, cols=3)
    t.style = "Table Grid"
    for r in range(4):
        for c in range(3):
            t.cell(r, c).text = "見出し" if r == 0 else f"{r}-{c}"
    d.add_page_break()
    d.add_heading("2 ページ目", 1)
    for i in range(30):
        d.add_paragraph(f"{i + 1}. 長い文書の段落です。改ページと行送りの確認に使います。" * 2)
    d.save(path)


def make_docx_table(path):
    d = Document()
    d.add_heading("繰り返し見出し行のある表", 1)
    t = d.add_table(rows=60, cols=4)
    t.style = "Table Grid"
    for c in range(4):
        t.cell(0, c).text = f"列 {c + 1}"
    t.rows[0]._tr.get_or_add_trPr().append(
        t.rows[0]._tr.makeelement("{http://schemas.openxmlformats.org/wordprocessingml/2006/main}tblHeader", {}))
    for r in range(1, 60):
        for c in range(4):
            t.cell(r, c).text = f"{r}-{c + 1}"
    d.save(path)


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "samples"
    os.makedirs(out, exist_ok=True)
    make_pptx(os.path.join(out, "sample.pptx"))
    make_xlsx(os.path.join(out, "sample.xlsx"))
    make_docx(os.path.join(out, "sample.docx"))
    make_docx_table(os.path.join(out, "table_header.docx"))
    for f in sorted(os.listdir(out)):
        print(f, os.path.getsize(os.path.join(out, f)))


if __name__ == "__main__":
    main()
