"""数学のノート (.tex) から文を取り出し、自分で書いたノートと AI が書いたノートに分けて書き出す。
tools/note_tokens.py で語に切り、tools/word_counts.py・tools/phrases.py で数える。

learn_math_japanese の中で動かす (文の切り方は data/src/build_cases_big.py と同じ):
    .venv/bin/python /mnt/c/.../tools/note_sentences.py ノートのフォルダ /mnt/c/.../data/src/own_notes.txt 出力.tsv
1 行が 1 文: 種類 (tex = 自分のノート / ai = AI が書いたノート) <TAB> 文 <TAB> 文書の番号。文書の名前は書かない。
own_notes.txt は、自分で書いたノートのフォルダかファイル (ノートのフォルダからの相対パス) を 1 行に 1 つ。それ以外は AI が書いたノートとみなす。
フォルダ名がノートの中身を表すので git に入れない。古いコーパス (learn_math_japanese の tex_files) に入っている文は除く。
"""
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "data", "src"))
MATH, own_list, out_path = sys.argv[1:4]
sys.argv = sys.argv[:1]
import build_cases_big as b  # noqa: E402

SKIP = {"node_modules", ".git", ".next"}

own = [line.strip().strip("/") for line in open(own_list, encoding="utf-8") if line.strip() and not line.startswith("#")]


def is_own(rel):
    return any(rel == o or rel.startswith(o + "/") for o in own)


def read(path):
    try:
        return open(path, encoding="utf-8").read()
    except (OSError, UnicodeDecodeError):
        return ""


old = set()
for d, _, fs in os.walk(b.CORPUS_SRC):
    for f in fs:
        if f.endswith(".tex"):
            old |= set(b.sentences(b.clean(read(os.path.join(d, f)))))

seen, counts, number = set(), {"tex": 0, "ai": 0}, 0
with open(out_path, "w", encoding="utf-8", newline="\n") as out:
    for d, sub, fs in os.walk(MATH):
        sub[:] = sorted(x for x in sub if x not in SKIP)
        for f in sorted(fs):
            if not f.endswith(".tex") or "preamble" in f:
                continue
            path = os.path.join(d, f)
            kind = "tex" if is_own(os.path.relpath(path, MATH).replace(os.sep, "/")) else "ai"
            number += 1
            # 同じ文は 1 回だけ (版違いのファイルが同じ文を持つ)
            for s in b.sentences(b.clean(read(path))):
                if b.acceptable(s) and s not in old and s not in seen:
                    seen.add(s)
                    out.write(f"{kind}\t{s}\t{number}\n")
                    counts[kind] += 1
print("文書", number, "自分のノートの文", counts["tex"], "AI のノートの文", counts["ai"])
