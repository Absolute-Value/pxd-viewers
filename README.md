# DOCX Viewer

A lightweight, Rust-based viewer that displays .docx files with Word-style page layout.

- Binary size: about 1.2 MB (release build, Linux x86_64)
- Uses the OS's built-in WebView for display (Windows: WebView2 / macOS: WKWebView / Linux: WebKitGTK), so no browser engine is bundled
- Read-only (viewing, zoom, print and save as PDF)

## Usage

```
docx-viewer [file.docx]                  # open a window (drag & drop and Ctrl+O also work)
docx-viewer --html out.html in.docx      # convert to HTML only (no window)
```

Shortcuts: Ctrl+O open / Ctrl+P print (PDF) / Ctrl++, Ctrl+-, Ctrl+0 zoom / Ctrl+wheel zoom

## Build

```
cargo build --release                         # GUI version
cargo build --release --no-default-features   # converter only (no GUI dependencies)
```

- Windows: works as is (WebView2 is preinstalled on Windows 10/11)
- macOS: works as is
- Linux: requires `libwebkit2gtk-4.1-dev libgtk-3-dev`

## Releases (GitHub Actions)

Pushing a tag that starts with `v` builds the Windows and Linux versions and publishes them on GitHub Releases
(`.github/workflows/release.yml`).

```
git tag v0.1.0
git push origin v0.1.0
```

Running the workflow by hand from the Actions tab only builds; the files are kept as artifacts of that run.

## How it works

1. **Rust (src/)** – unpacks the docx (zip) and resolves the XML
   - Style inheritance (docDefaults → table style → paragraph style → character style → direct formatting), theme fonts and colors
   - Paragraphs: indents (including character-unit indents), spacing before/after, line spacing (single, multiple, exact, at least), **line grid (docGrid)**, contextual spacing, borders, shading, tab stops
   - Characters: bold, italic, underline styles, strikethrough, color, highlight, superscript/subscript, emphasis marks, ruby, character spacing, character scaling, East Asian / Latin font switching
   - Numbering and bullets (numbering.xml, including Japanese formats such as 一二三, ①, アイウ and イロハ)
   - Tables: grid widths, horizontal and vertical merges, borders, table style conditional formatting (first row, banded rows and so on), repeated header rows
   - Images (inline, wrapped, floating and behind text), text boxes, page and section breaks, multiple sections (portrait/landscape), columns
   - Shapes: DrawingML preset shapes (rectangles, rounded rectangles, ellipses, triangles, diamonds, arrows, lines and connectors with arrowheads and so on) and free-form shapes (custGeom) drawn as SVG, groups and drawing canvases, VML shapes, groups, shape types and WordArt
   - Headers and footers (first page, even/odd pages), page number fields, footnotes and endnotes, tracked changes (shown as final)
2. **JavaScript (src/assets/viewer.js)** – measures the real layout and paginates like Word
   - Splits paragraphs line by line (widow/orphan control), splits tables row by row, keep with next, keep lines together
   - Places footnotes at the bottom of each page, computes tab stops (right/center/decimal alignment and dot leaders), positions floating objects

## Verification (tests/)

| Test | Content | Result |
|---|---|---|
| Feature-by-feature test docs (`tests/features/gen.py`) | 16 docs covering characters, paragraphs, tabs, numbering, tables, images, headers/footers, sections, footnotes, pagination, line grid, empty documents, 3000 paragraphs and more, with 89 automatic assertions on positions and sizes | Chromium: all pass / WebKitGTK: all pass |
| Real-document corpus | 1543 real .docx files from LibreOffice's Word compatibility tests. Checks: crashes, text missing or extra (against independently extracted text), overflow and overlap, elements past the page edge, JS errors, page count compared with LibreOffice | See below |
| WebKitGTK | Same checks in the Linux display engine (`tests/webkit_check.py`) | See below |

How to run:
```
python3 tests/features/gen.py OUT && python3 tests/run.py OUT WORK --asserts OUT/asserts.json
python3 tests/run.py DOCX_DIR WORK [--lo LIBREOFFICE_PDF_DIR]
xvfb-run python3 tests/webkit_check.py WORK/manifest0.json out.jsonl
```

**Not verified**: display on real Windows, macOS and Word (no Word or Windows machine is available in the build environment). Windows uses WebView2 (Chromium-based), the same engine as the tests.

## Known limitations

- Fonts: an exact match needs the fonts the document uses (MS Mincho, Yu Mincho, Calibri and so on) installed on the PC.
  If they are missing, metric-compatible substitutes (Carlito, Liberation and others) are used.
- Not supported / approximate: EMF/WMF images (shown as placeholders), charts and SmartArt (placeholders), equations (plain text only),
  vertical text sections, text wrapping that spans multiple paragraphs, comment display, splitting a single table row across pages,
  3D and shadow effects on shapes, gradients (only the first color is used)
- Linux / macOS (WebKit): WebKit rounds line heights down to whole pixels, so in long documents with fractional line heights
  (e.g. 12.6pt) page breaks can move by a line or so per page. Windows (WebView2) is not affected.
- Encrypted documents, .doc (old format) and .odt cannot be opened (an explanatory message is shown).
- Pictures linked to external files (not embedded) are shown as placeholders.
