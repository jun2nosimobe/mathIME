"""ノートの文 (種類 <TAB> 文 <TAB> 文書の番号。tools/note_sentences.py の出力) を語に切り、tools/corpus_tokens.py と同じ形で書き出す。
種類 (tex = 自分のノート / ai = AI が書いたノート / wiki = Wikipedia、tools/wiki_sentences.py) と文書の番号は、そのまま引き継ぐ。3 列目が番号でなければ、行の番号を使う。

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
        cols = line.rstrip("\n").split("\t")
        source = cols[0] if cols[0] in ("ai", "wiki") else "tex"
        doc = cols[2] if len(cols) > 2 and cols[2].isdigit() else f"n{number}"
        words = []
        for m in PIECE.finditer(cols[1]):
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
            out.write(f"{source}\t{doc}\t0\t{' '.join(words)}\n")
            n += 1
print(n, "文")
