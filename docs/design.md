# UI design rules (PXD Viewers)

The three viewers share one look. Keep these in sync when changing any of them.

## Subject
Read-only viewers for people who receive .pptx / .xlsx / .docx files and want to read them
right away. The UI stays out of the way; the document is the content.

## Tokens
| Name | Value | Use |
|---|---|---|
| desk | `#DDE2E6` | surface behind documents / slides (windowed) |
| paper | `#FFFFFF` | toolbar, empty state |
| ink | `#22303C` | text |
| muted | `#5B6873` | secondary text, credit |
| rule | `#C3CBD2` | toolbar border, button outlines |
| hover | `#EEF1F3` | button hover |
| accent | P `#C8553D` / X `#2E8B6E` / D `#3B5BA9` | one per app: toolbar strip + letter, primary button, focus ring |
| error | `#A33A2B` | "開けませんでした" messages |

Typeface: **BIZ UDPGothic** (preinstalled on Windows 10+), fallback Noto Sans CJK JP / IPAPGothic.
Sizes: toolbar 13 px, empty-state title 22 px bold, body 14 px, credit 12 px.

## Toolbar (36 px, paper, 1 px rule below)
`[accent strip 4px][letter] file name ……… info | − 100% + | 100% | app buttons | ファイルを開く | © Absolute-Value`

- Buttons: 26 px high, 1 px rule outline, radius 4, paper; hover = hover colour; keyboard focus = 2 px accent ring.
- The accent colour appears only in the strip, the letter, the primary button and focus rings.
- App-specific parts: docx-viewer 「3 ページ」 － 100% ＋ | 100% | 幅に合わせる | 印刷;
  xlsx-viewer － 100% ＋ | 100% (plus a formula bar and sheet tabs below/above the grid);
  pptview 「3 / 12」 | 前へ 次へ | 全画面.
- Narrow windows: nothing wraps; only the file name shrinks (cut with "…"). Parts are hidden in this
  order, all still reachable another way:

  | Window width | Hidden | Still available as |
  |---|---|---|
  | < 900 px | © Absolute-Value | start screen, F1 (pptview) |
  | < 780 px | 「100%」 | Ctrl+0 / Ctrl+wheel |
  | < 680 px | page count (「3 ページ」, 「3 / 12」) | — |
  | < 560 px | zoom (－ 100% ＋); pptview 「全画面」 | Ctrl+wheel; F5 |
  | < 420 px | docx-viewer 「印刷」 | Ctrl+P |
- Update button (when a newer release exists): left of 「ファイルを開く」, accent fill, white bold
  text 「v1.2.3 に更新」 → 「更新を準備中…」 (disabled); on error 「更新できませんでした」 in the error
  colour, which opens the release page. Never hidden in narrow windows.
- pptview hides the toolbar in full screen (slides on black, as in a presentation).
- Icons: `python scripts/make-icons.py BIZUDPGothic-Bold.ttf` (same colours).

## Empty state (no file)
Centered column: 64 px accent square with the white letter, app name + version, one line
".xxx ファイルをここにドロップするか、「ファイルを開く」を押してください。",
primary button 「ファイルを開く」, then the credit (PXD Viewers © Absolute-Value / URL / ライセンス: CC BY-ND 4.0).

## Words
- The open action is always 「ファイルを開く」 (toolbar and empty state), shortcut Ctrl+O.
- Errors: 「開けませんでした: <reason>」.
- Sentence-style Japanese, no emoji, no decorative symbols.
- Zoom buttons use full-width 「－」「＋」: BIZ UDPGothic has no U+2212.
