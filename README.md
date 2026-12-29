# PXD Viewers — 軽量 pptx / xlsx / docx ビューア（Rust）

.pptx・.xlsx・.docx ファイルを**閲覧するだけ**の、軽量な単体 EXE 3 つをまとめたリポジトリです。
Microsoft Office や LibreOffice は不要です。どの EXE もランタイムなしで動き、GPU も不要です。

作者: [Absolute-Value](https://github.com/Absolute-Value) ／ ライセンス: [CC BY-ND 4.0](#ライセンス)

| アプリ | 対象 | EXE のサイズ（目安） | 表示の仕組み | 詳細 |
|---|---|---|---|---|
| `pptview.exe` | .pptx / .pptm / .ppsx | 約 4 MB | 自前描画（tiny-skia、GPU 不要） | [pptview/README.md](pptview/README.md) |
| `xlsx-viewer.exe` | .xlsx / .xlsm / .csv / .tsv | 約 4 MB | egui の描画結果を CPU で描画（GPU 不要） | [xlsx-viewer/README.md](xlsx-viewer/README.md) |
| `docx-viewer.exe` | .docx / .docm | 約 1 MB | OS 内蔵の WebView2（Windows 10/11 に標準搭載） | [docx-viewer/README.md](docx-viewer/README.md) |

## インストール（Windows 10 / 11）

1. [Releases](../../releases) から `PXDViewers-Setup-<バージョン>.exe` をダウンロードして実行します。
2. 次のチェックはいずれも最初から ON になっています。
   - **pptx / xlsx / docx などをダブルクリックでこのビューアで開く**
   - **インストール先を PATH に追加する**（コマンドプロンプトなどから `pptview`、`xlsx-viewer`、`docx-viewer` を実行できます）
3. 完了後、.pptx・.xlsx・.docx をダブルクリックすると、それぞれのビューアで開きます。

- .csv・.tsv はダブルクリックでは開きません（Excel やテキストエディターで開く人も多いため）。右クリック →「プログラムから開く」で「XLSX ビューア (xlsx-viewer)」を選ぶと開けます。
- 管理者権限は不要です（既定は「自分だけにインストール」で、`%LOCALAPPDATA%\Programs\PXDViewers` に入ります）。
  インストーラーの最初の画面で「すべてのユーザー」を選ぶと `C:\Program Files\PXDViewers` に入ります。
- アンインストールは「設定 → アプリ」から行えます。PATH と関連付けも元に戻ります。
- **Microsoft Office がインストール済みの PC で、Office を「常に使う」アプリとして選んでいる場合**は、
  Windows の仕様により、インストーラーから既定のアプリを書き換えることはできません。その場合は次のどちらかを行ってください。
  - ファイルを右クリック →「プログラムから開く」→「別のプログラムを選択」→ ビューアを選び、「常にこのアプリを使う」にチェックを入れる
  - 「設定 → アプリ → 既定のアプリ」で「PPTX ビューア (pptview)」などを選び、拡張子ごとに設定する
- インストールせずに使いたい場合は、`PXDViewers-<バージョン>-windows-x64-portable.zip` を展開して EXE をそのまま実行してください。

## アップデート

新しいバージョンが出ると、ツールバーに「v1.2.3 に更新」ボタンが表示されます（Windows 版）。

- ボタンを押すと、インストーラーをダウンロードして実行します。アプリはいったん閉じ、更新が終わると同じファイルで開き直します。インストール先や関連付けなどの設定はそのまま引き継がれます。
- 新しいバージョンの確認は、アプリの起動時に 1 日 1 回まで行います。接続先は GitHub（`api.github.com` とリリースのダウンロード先）だけで、利用状況などの情報は送りません。
- 確認をやめるには、インストーラーの「起動時に新しいバージョンを確認する」のチェックを外して、もう一度インストールします。ポータブル版では、環境変数 `PXD_NO_UPDATE_CHECK` を設定すると確認しません。
- 手動で更新する場合は、[Releases](../../releases) から新しいインストーラーをダウンロードして実行するだけです（アンインストールは不要です）。
- Linux 版はボタンを押すとリリースのページを開きます。

## ビルド

3 つのアプリは、それぞれ独立した Cargo プロジェクトです（最適化の設定がアプリごとに違うため、ワークスペースにはまとめていません）。

```
cargo build --release --manifest-path pptview/Cargo.toml
cargo build --release --manifest-path xlsx-viewer/Cargo.toml
cargo build --release --manifest-path docx-viewer/Cargo.toml
```

Linux では docx-viewer に `libwebkit2gtk-4.1-dev libgtk-3-dev` が必要です。

インストーラーは [Inno Setup 6](https://jrsoftware.org/isinfo.php) で作ります（`installer/PXDViewers.iss`）。

```
iscc /DAppVersion=1.0.0 /DNumVersion=1.0.0.0 /DBinDir=C:\path\to\exes installer\PXDViewers.iss
```

## 自動ビルド（GitHub Actions）

`.github/workflows/build.yml`

- **push とプルリクエストのたびに**次を行います。
  1. Windows 版の EXE 3 つとインストーラーをビルドする
  2. インストーラーを実際にサイレントでインストールし、ファイル・PATH・関連付けを確認してから、アンインストール後に元に戻ったことを確認する（自分だけ／すべてのユーザーの両方）
  3. Linux 版をビルドし、サンプルを PNG・HTML に変換して動作を確認する

  成果物は、Actions の実行結果ページの「Artifacts」からダウンロードできます。
- **`v` で始まるタグを push すると**、インストーラー・ポータブル zip・Linux 版を添付した GitHub Release を作ります。

  ```
  git tag v1.0.0
  git push origin v1.0.0
  ```

  Actions タブの「Run workflow」でタグ名（例：`v1.0.0`）を入力して実行しても、同じようにリリースを作れます。

## 構成

```
pptview/        PPTX ビューア
xlsx-viewer/    XLSX ビューア
docx-viewer/    DOCX ビューア
installer/      Inno Setup スクリプト、アイコン、インストーラーのテスト
common/         3 つのアプリで共有するコード（pxd-update: 更新の確認と更新）
scripts/        CI 用のサンプル文書・アイコン・第三者ライセンス一覧の生成
.github/        GitHub Actions
```

3 つのアプリは、もともと別々のリポジトリで開発していたものを、コミット履歴ごとこのリポジトリにまとめました。

## ライセンス

© Absolute-Value — [Creative Commons 表示 - 改変禁止 4.0 国際（CC BY-ND 4.0）](https://creativecommons.org/licenses/by-nd/4.0/deed.ja)。全文は [LICENSE.txt](LICENSE.txt) を参照してください。

- 改変していないもの（EXE・インストーラーを含む）は、個人・業務を問わず無料で使用・再配布できます。
  再配布するときは、作者名（Absolute-Value）と、このリポジトリの URL・ライセンスを明記してください。
- 改変したものを配布することはできません。
- EXE に含まれる第三者のライブラリ等は、それぞれのライセンスに従います（配布物の `THIRD_PARTY_LICENSES.txt` に記載しています）。

Microsoft、PowerPoint、Excel、Word は Microsoft グループ各社の商標です。本ソフトウェアは Microsoft と提携・関係するものではありません。
