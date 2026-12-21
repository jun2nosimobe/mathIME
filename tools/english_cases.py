"""辞書に無い英単語の見分けを測る用意をする。英語の辞書から 2 割を抜き、抜いた語を日本語の文に挟む。

使い方: python -I tools/english_cases.py 出力先のフォルダ [乱数の種]
    mk build-dict data/src/mydict.db data/src/matrix.dat data/src/id.def 出力先/eng.db   (MK_ROOT=出力先 を付ける)
    mk eval                                                  (MK_ROOT=出力先 MK_CASES=出力先/held.tsv を付け、「区切り」を見る)
"""
import os
import random
import re
import shutil
import sqlite3
import sys

out, seed = sys.argv[1], int((sys.argv + ["7"])[2])
root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
random.seed(seed)
for d in ("data", "tests"):
    os.makedirs(os.path.join(out, d), exist_ok=True)
shutil.copy(os.path.join(root, "tests", "regress.tsv"), os.path.join(out, "tests"))
db = os.path.join(out, "eng.db")
shutil.copy(os.path.join(root, "data", "src", "eng_dict.db"), db)
con = sqlite3.connect(db)
words = [w for (w,) in con.execute("select word from english_math_dictionary where type=0 order by word") if re.fullmatch("[a-z]{3,}", w)]
random.shuffle(words)
held, known = words[: len(words) // 5], words[len(words) // 5 :]
con.executemany("delete from english_math_dictionary where word=?", [(w,) for w in held])
con.commit()
FRAMES = [
    ("{}nakanwokangaeru", "{}な環を考える"),
    ("{}noteigi", "{}の定義"),
    ("sokode{}wotukau", "そこで{}を使う"),
    ("subeteno{}nitaisite", "すべての{}に対して"),
    ("koreha{}tonaru", "これは{}となる"),
    ("{}seiwosimesu", "{}性を示す"),
    ("tugino{}hajuuyoudearu", "次の{}は重要である"),
    ("iwayuru{}dearu", "いわゆる{}である"),
]
for name, some in (("held", held), ("known", known[:6000])):
    with open(os.path.join(out, name + ".tsv"), "w", encoding="utf-8", newline="\n") as f:
        for i, w in enumerate(some):
            keys, want = FRAMES[i % len(FRAMES)]
            f.write(f"en_{i % len(FRAMES)}\t{want.format(w)}\t{keys.format(w)}\n")
print("抜いた語", len(held), "/ 残した語", len(known))
