"""Write THIRD_PARTY_LICENSES.txt for the three executables.

    cargo install cargo-about --locked --features cli
    python scripts/third-party-licenses.py OUT_FILE

Runs cargo-about for each app, merges identical license texts, and adds the notices for
components that are not Rust crates.
"""

import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APPS = ["pptview", "xlsx-viewer", "docx-viewer"]

EXTRA = """\
-----------------------------------------------------------------------
ECMA-376 preset shape definitions (used by pptview)
-----------------------------------------------------------------------
pptview contains presetShapeDefinitions.xml from ECMA-376 "Office Open XML File
Formats", Part 1. Copyright (c) Ecma International.
https://ecma-international.org/publications-and-standards/standards/ecma-376/

-----------------------------------------------------------------------
Microsoft Edge WebView2 SDK (used by docx-viewer on Windows)
-----------------------------------------------------------------------
docx-viewer.exe links WebView2LoaderStatic.lib from the Microsoft.Web.WebView2 package.
Copyright (C) Microsoft Corporation. Licensed under the terms that come with that package:
https://www.nuget.org/packages/Microsoft.Web.WebView2
"""


def about(app):
    out = subprocess.run(
        ["cargo", "about", "generate", "--format", "json", "-c", os.path.join(ROOT, "about.toml"),
         "-m", os.path.join(ROOT, app, "Cargo.toml")],
        check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def main():
    out_path = sys.argv[1] if len(sys.argv) > 1 else "THIRD_PARTY_LICENSES.txt"
    merged = {}  # (license id, text) -> {crate: set(apps)}
    for app in APPS:
        for lic in about(app)["licenses"]:
            key = (lic["id"], lic["text"].strip())
            users = merged.setdefault(key, {})
            for u in lic["used_by"]:
                c = u["crate"]
                users.setdefault(f'{c["name"]} {c["version"]}', set()).add(app)
    lines = [
        "THIRD-PARTY SOFTWARE NOTICES",
        "",
        "pptview.exe, xlsx-viewer.exe and docx-viewer.exe (PXD Viewers, https://github.com/Absolute-Value/pxd-viewers)",
        "include the following third-party components. Each is licensed under the terms below.",
        "The Rust crates are used unmodified; their source code is available at https://crates.io/crates/<name>.",
        "",
        EXTRA,
    ]
    for (lic_id, text), users in sorted(merged.items(), key=lambda kv: (kv[0][0], sorted(kv[1]))):
        lines.append("-" * 71)
        lines.append(f"{lic_id}, used by:")
        for crate in sorted(users):
            lines.append(f"  {crate}  ({', '.join(a for a in APPS if a in users[crate])})")
        lines.append("-" * 71)
        lines.append(text)
        lines.append("")
    with open(out_path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines))
    print(f"{out_path}: {len(merged)} license texts, {sum(len(u) for u in merged.values())} crate entries")


if __name__ == "__main__":
    main()
