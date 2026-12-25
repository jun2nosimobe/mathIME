"""辞書と学習データから個人情報を消す。

使い方: python -X utf8 tools/scrub_private.py [data/src/private.tsv]
       python -X utf8 tools/scrub_private.py --check ファイル …   (残っていないかを見るだけ。tools/package.ps1 が使う)

規則は data/src/private.tsv に書く (data/ の下なので git に入らない。規則そのものが個人情報なので)。
1 行 1 規則で、種類 <TAB> 前 <TAB> 後 [<TAB> 文書]。# で始まる行は注釈。

    語    前の語の並び (表記を空白で区切る)    置き換える語 (表記/読み/品詞/原形 を空白で区切る)
          tokens.tsv と notes/*.tsv の文で、並びが一致した所を置き換える。前にある語と同じ表記の語は、元の語をそのまま残す
          文書 (種類:番号 を空白で区切る。例 pdf:99 txt:146) を書くと、その文書の文だけを置き換える。規則は上の行から順に試す
    辞書  消す語の表記                        (空)
          mydict.db からその表記の語を消す。日常の辞書の元 (mozc_oss/*.txt) は Mozc の元の辞書のまま触らない
          (ふつうの人名が Mozc のコストで入っているだけで、ノートから来たものではない)
    出典  正規表現                            置き換える名前 ({n} は通し番号)
          cases_raw.tsv の出典の列で、ファイル名が正規表現に合うものを置き換える

置き換えたあとは tools/word_counts.py と tools/runs.py を回し、mk build-dict で辞書を作り直す。
"""

import re
import sqlite3
import sys
from pathlib import Path

SRC = Path("data/src")


def rules(path):
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if line and not line.startswith("#"):
            kind, before, after, docs = (line.split("\t") + ["", ""])[:4]
            yield kind, before, after, set(docs.split())


def rewrite(path, change):
    text = path.read_text(encoding="utf-8")
    lines = text.split("\n")
    new = [change(line) for line in lines]
    n = sum(a != b for a, b in zip(lines, new))
    if n:
        path.write_text("\n".join(new), encoding="utf-8", newline="\n")
    print(f"{path}: {n} 行")


def words(table):
    def change(line):
        parts = line.split("\t")
        if len(parts) != 4:
            return line
        tokens = parts[3].split(" ")
        here = [(b, a) for b, a, docs in table if not docs or f"{parts[0]}:{parts[1]}" in docs]
        out, i = [], 0
        while i < len(tokens):
            for before, after in here:
                m = len(before)
                if [t.split("/")[0] for t in tokens[i : i + m]] == before:
                    kept = {t.split("/")[0]: t for t in tokens[i : i + m]}
                    out += [kept.get(a.split("/")[0], a) if "/" not in a else a for a in after]
                    i += m
                    break
            else:
                out.append(tokens[i])
                i += 1
        parts[3] = " ".join(out)
        return "\t".join(parts)

    return change


def sources(patterns):
    names = {}

    def change(line):
        parts = line.split("\t")
        if len(parts) < 4 or line.startswith("#"):
            return line
        path = parts[3]
        folder, _, name = path.rpartition("/")
        for pattern, after in patterns:
            if re.search(pattern, name):
                if path not in names:
                    names[path] = (folder + "/" if folder else "") + after.format(n=len(names) + 1)
                parts[3] = names[path]
                break
        return "\t".join(parts)

    return change


def mozc_words(texts):
    """texts のうち、Mozc の元の辞書の語の表記に含まれるもの"""
    found = set()
    for path in sorted((SRC / "mozc_oss").glob("dictionary*.txt")):
        for line in open(path, encoding="utf-8"):
            text = line.rstrip("\n").split("\t")[-1]
            found |= {t for t in texts - found if t in text}
    return found


def from_mozc(path):
    """Mozc の元の辞書だけから作るファイル (日常の辞書と、その元)"""
    path = Path(path)
    return path.name == "daily.dict" or "mozc_oss" in path.parts


def check(table, files):
    """規則に出てくる個人情報の表記が、files に残っていないかを見る。残っていれば 1 で終わる。
    日常の辞書とその元では、Mozc の元の辞書にある語は見逃す (Mozc の人名がそのまま入っているだけ)"""
    texts = {b.replace(" ", "") for k, b, _, docs in table if k in ("語", "辞書") and not docs}
    public = mozc_words(texts) if any(from_mozc(f) for f in files) else set()
    bad = [(f, t) for f in files for t in texts - (public if from_mozc(f) else set()) if t.encode("utf-8") in Path(f).read_bytes()]
    for f, t in bad:
        print(f"{f}: 個人情報が残っている ({len(t)} 文字の語)")
    sys.exit(1 if bad else 0)


def main():
    args = sys.argv[1:]
    if args[:1] == ["--check"]:
        path = SRC / "private.tsv"
        if path.exists():
            check(list(rules(path)), args[1:])
        sys.exit(0)
    table = list(rules(args[0] if args else SRC / "private.tsv"))
    runs = [(b.split(" "), a.split(" "), docs) for k, b, a, docs in table if k == "語"]
    if runs:
        for path in [SRC / "tokens.tsv", *sorted((SRC / "notes").glob("*.tsv"))]:
            rewrite(path, words(runs))
    patterns = [(b, a) for k, b, a, _ in table if k == "出典"]
    if patterns:
        rewrite(SRC / "cases_raw.tsv", sources(patterns))
    gone = [b for k, b, _, _ in table if k == "辞書"]
    if gone:
        db = sqlite3.connect(SRC / "mydict.db")
        n = db.executemany("delete from dictionary where word = ?", [(w,) for w in gone]).rowcount
        db.commit()
        db.execute("vacuum")
        print(f"mydict.db: {n} 語を消した")


main()
