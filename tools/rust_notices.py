"""exe と DLL に入る Rust の部品のライセンス文を、notices/rust-crates.txt にまとめる。どの部品も MIT を選ぶ。

使い方: python -I tools/rust_notices.py   (cargo と、部品を落としてある ~/.cargo/registry を使う)
"""
import glob
import json
import os
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
run = lambda *a: subprocess.run(a, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True).stdout
tree = run("cargo", "tree", "-p", "mk-server", "-p", "mk-tip", "-e", "normal", "--prefix", "none", "--target", "x86_64-pc-windows-msvc")
want = {tuple(line.split(" (")[0].split(" v")) for line in tree.splitlines() if " v" in line and not line.startswith("mk-")}
meta = json.loads(run("cargo", "metadata", "--format-version", "1"))
out = ["mathkeyboard の exe と DLL に入る (またはビルドに使う) Rust の部品。どれも MIT を選べるので、MIT の条件で使う。\n"]
for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
    if (p["name"], p["version"]) not in want:
        continue
    if "MIT" not in (p["license"] or ""):
        raise SystemExit(f"MIT を選べない部品: {p['name']} {p['license']}")
    folder = os.path.dirname(p["manifest_path"])
    files = [f for f in glob.glob(os.path.join(folder, "LICENSE*")) if "MIT" in os.path.basename(f).upper()] or glob.glob(os.path.join(folder, "LICENSE"))
    if not files:
        raise SystemExit(f"ライセンス文が見つからない: {p['name']}")
    text = open(files[0], encoding="utf-8").read().strip()
    out.append(f"{'=' * 72}\n{p['name']} {p['version']} ({p['license']}) {p.get('repository') or ''}\n{'=' * 72}\n{text}\n")
os.makedirs(os.path.join(ROOT, "notices"), exist_ok=True)
with open(os.path.join(ROOT, "notices", "rust-crates.txt"), "w", encoding="utf-8", newline="\n") as f:
    f.write("\n".join(out))
print(f"{len(out) - 1} 個")
