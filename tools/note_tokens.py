"""ノートの文 (種類 <TAB> 文 <TAB> 読み) を語に切り、tools/corpus_tokens.py と同じ形で書き出す。

learn_math_japanese の中で動かす:
    .venv/bin/python /mnt/c/.../tools/note_tokens.py 文.tsv 出力.tsv
"""
import os
import re
import sys

sys.path.insert(0, os.path.join(os.getcwd(), "v2"))
from segment import load_kanji_readings, load_seed, make_tagger, noun_runs, token_reading, tokenize  # noqa: E402

tagger, seed, kr = make_tagger(), load_seed(), load_kanji_readings()
PIECE = re.compile(r"(\$[^$]*\$)|([A-Za-z][A-Za-z\-]*)|([0-9][0-9.]*)|([ -~、。]+?)|([^ -~、。]+)")
n = 0
with open(sys.argv[2], "w", encoding="utf-8", newline="\n") as out:
    for number, line in enumerate(open(sys.argv[1], encoding="utf-8")):
        words = []
        for m in PIECE.finditer(line.split("\t")[1]):
            kind = m.lastindex
            if kind < 4:
                words.append(["$//数式/", "A//英字/", "0//数/"][kind - 1])
            elif kind == 4:
                if m.group().strip():
                    words.append("、//記号/")
            else:
                tokens = tokenize(tagger, m.group())
                inside = {k for i, j in noun_runs(tokens) if j - i >= 2 for k in range(i, j)}
                for k, t in enumerate(tokens):
                    r = token_reading(t, k in inside, seed, kr, noun=k in inside) or ""
                    words.append(f"{t.surface}/{r}/{t.pos[0]}/{t.base if t.base != chr(42) else t.surface}")
        if words and not any(" " in w or "\t" in w for w in words):
            out.write(f"tex\tn{number}\t0\t{' '.join(words)}\n")
            n += 1
print(n, "文")
