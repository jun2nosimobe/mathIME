"""数学の文章を語に切り、語の並びを書き出す。tools/word_counts.py で数えるための元。

learn_math_japanese の v2 (文章・語の切り方・読み付け) を使うので、WSL のその中で動かす:
    .venv/bin/python /mnt/c/.../tools/corpus_tokens.py 出力.tsv
1 行が 1 文: 種類 (tex = 自分のノート / pdf / txt) <TAB> 文書の番号 <TAB> 評価用に外す文書か (0/1) <TAB> 語…
語は「表記/読み/品詞/基本形」。数式は $//数式/、英字は A//英字/、数字は 0//数/ と書く。文書の名前は書かない。
"""
import json
import os
import re
import sys

sys.path.insert(0, os.path.join(os.getcwd(), "v2"))
from common import CORPUS_JSONL, is_holdout  # noqa: E402
from segment import TAG, load_kanji_readings, load_seed, make_tagger, noun_runs, token_reading, tokenize  # noqa: E402

MARK = {"MATH": "$//数式/", "LETTER": "$//数式/", "ENG": "A//英字/", "NUM": "0//数/"}
tagger, seed, kr = make_tagger(), load_seed(), load_kanji_readings()
n = 0
with open(CORPUS_JSONL, encoding="utf-8") as f, open(sys.argv[1], "w", encoding="utf-8", newline="\n") as out:
    for number, line in enumerate(f):
        d = json.loads(line)
        for s in d["units"]:
            # tokenize はタグを「、」に置き換えるので、「、」の順番で元に戻す
            marks = [MARK[m.group(1)] if m.group(1) else None for m in re.finditer(TAG.pattern + "|、", s)]
            tokens = tokenize(tagger, s)
            inside = {k for i, j in noun_runs(tokens) if j - i >= 2 for k in range(i, j)}
            words = []
            for k, t in enumerate(tokens):
                if t.surface == "、" and marks:
                    m = marks.pop(0)
                    words.append(m or "、//記号/")
                    continue
                r = token_reading(t, k in inside, seed, kr, noun=k in inside) or ""
                words.append(f"{t.surface}/{r}/{t.pos[0]}/{t.base if t.base != chr(42) else t.surface}")
            if words and not any("\t" in w or " " in w for w in words):
                out.write(f"{d['kind']}\t{number}\t{int(is_holdout(d['doc']))}\t{' '.join(words)}\n")
                n += 1
print(n, "文")
