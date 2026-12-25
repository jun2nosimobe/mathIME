"""英語の辞書 (mk build-dict の 4 つ目の引数) を、arXiv の要旨と SCOWL の単語表だけから作る。

使い方: python -I tools/english_words.py data/src/arxiv_abstracts.jsonl data/src/scowl 元の英語の辞書.db 出力.db
    arxiv_abstracts.jsonl  数学の論文の題名と要旨 (ime_eng の fetch_arxiv_abstracts.py で取る。arXiv のメタデータは CC0)
    scowl                  SCOWL (http://wordlist.aspell.net/) の final/ から english-words.10・.20 と american-words.10・.20
    元の英語の辞書.db       TeX の命令の表 (type=1) だけを写す。英単語 (type=0) は作り直す
重み = −100·log10 (要旨での割合)。要旨に出ない一般の語は SCOWL の段ごとに決めた重み。
以前は一般の英語の頻度に wordfreq (CC BY-SA) を混ぜていたが、配る辞書の条件を緩くするために外した (docs/公開の準備.md)。
"""
import json
import math
import os
import re
import sqlite3
import sys
from collections import Counter, defaultdict

MIN_COUNT = 2  # 3 文字以上の語が、要旨にこれだけ出れば入れる
SHORT = 20  # 2 文字の語は、これだけ出れば入れる (of・is・we。偶然の略語を入れない)
CASE_SHARE = 0.7  # 文の途中でこの割合以上が大文字始まりなら、大文字始まりで入れる (Riemann)
TIERS = [("10", 530), ("20", 565)]  # SCOWL の段と重み。以前の辞書で、要旨に出ない一般の語の重みの中央値
TEX_UNSEEN = 800  # 要旨に出ない TeX の命令の名前
# 大文字始まりの形でも、ふつうの英単語 (SCOWL) と同じ綴りなら小文字で入れる (you・song・earth)。ただし数学で人名として使うものは大文字のまま
NAMES = {"Lie", "Killing", "Hardy", "Young", "Hall", "Green", "Gross", "Holder", "Smith", "Polish", "Monster", "Born", "Brown", "Ward"}
# KaTeX の色 (blueA・kaBlue) と、文書で打たない内部の命令。TeX の命令の表 (type=1) には残る
TEX_SKIP = {f"{c}{x}" for c, xs in [("blue", "ABCDE"), ("gold", "ABCDE"), ("gray", "ABCDEFGHI"), ("green", "ABCDE"),
                                    ("maroon", "ABCDE"), ("mint", "ABC"), ("purple", "ABCDE"), ("red", "ABCDE"), ("teal", "ABCDE")]
            for x in xs} | {"kaBlue", "kaGreen", "DOTSB", "DOTSI", "DOTSX", "TextOrMath", "trivlist", "endtrivlist", "errmessage",
                            "ignorespaces", "expandafter", "noexpand", "everymath", "tmspace", "imunit", "opluss", "otimess",
                            "minuss", "pluss", "timess", "minuso", "dydxn"}
# 修飾の付いた人名が、要旨の TeX の書き方 (H\"{o}lder) で割れた切れ端。人名は settings/accents.tsv にある
FRAGMENTS = set("Carath odory Erd Fej llmer chet redi rding teaux ttsche bner jek lder rmander hler nig Lindel Lov bius ller "
                "Nystr ojasiewicz cker Poincar lya nyi Schr dinger Sierpi Szeg Szemer Teichm Tur vorono zout andr Ces Cram ech".lower().split())
BLOCK = {"fuck", "fucking", "fucked", "shit", "bitch", "dick", "pussy", "cock", "porn", "sex", "sexy", "nigga",
         "nigger", "whore", "slut", "cunt", "asshole", "bullshit", "damn", "penis", "vagina", "boobs"}

MATH = re.compile(r"\$\$.*?\$\$|\$.*?\$|\\\(.*?\\\)|\\\[.*?\\\]", re.S)
TEX_CMD = re.compile(r"\\[A-Za-z]+")
WORD = re.compile(r"[A-Za-z]+(?:-[A-Za-z]+)*")
SENT_START = re.compile(r"(?:^|[.!?:;]\s+)$")

abstracts, scowl, source, out_path = sys.argv[1:5]
common = {line.strip() for level, _ in TIERS for name in ("english-words", "american-words")
          for line in open(os.path.join(scowl, f"{name}.{level}"), encoding="latin-1")}
rows = [json.loads(line) for line in open(abstracts, encoding="utf-8")]


def tokens(text):
    """(語, 文頭か)。数式と TeX の命令は除く。"""
    text = TEX_CMD.sub(" ", MATH.sub(" ", text))
    for m in WORD.finditer(text):
        yield m.group(), bool(SENT_START.search(text[max(0, m.start() - 3):m.start()]))


# 題名は語ごとに大文字で始める書き方が多いので、綴りには要旨だけを使う
total, forms = Counter(), defaultdict(Counter)
for r in rows:
    for w, _ in tokens(r["title"]):
        total[w.lower()] += 1
    for w, start in tokens(r["summary"]):
        total[w.lower()] += 1
        if not start:
            forms[w.lower()][w] += 1
n = sum(total.values())
# 何本の要旨に出たか。略語や大文字の混じる名前 (CraftSPH・FedOAG) が 1 本にしか出なければ、その論文だけの名前として入れない
papers = Counter()
for r in rows:
    papers.update({w.lower() for w, _ in tokens(r["title"] + " " + r["summary"])})


def surface(key):
    if key == "i":
        return "I"
    f = forms.get(key)
    if not f:
        return key
    other = Counter({w: c for w, c in f.items() if w != key})
    if sum(f.values()) >= 3 and sum(other.values()) / sum(f.values()) >= CASE_SHARE:
        best = other.most_common(1)[0][0]
        if not (best.isupper() and len(best) > 6) and (key not in common or best in NAMES):
            return best
    return key


words = {}
for key, c in total.items():
    if key in BLOCK or key in FRAGMENTS or (len(key) < 2 and key not in ("a", "i")) or c < (SHORT if len(key) == 2 else MIN_COUNT):
        continue
    w = surface(key)
    if papers[key] < 2 and key not in common and (re.search("[a-z][A-Z]", w) or (len(w) > 1 and w.rstrip("s").isupper())):
        continue
    words[w] = min(words.get(w, 10**6), round(-100 * math.log10(c / n)))
for level, weight in TIERS:
    for name in ("english-words", "american-words"):
        for line in open(os.path.join(scowl, f"{name}.{level}"), encoding="latin-1"):
            w = line.strip()
            if re.fullmatch(r"[a-z]+", w) and w not in total and w not in BLOCK:
                words.setdefault(w, weight)

# TeX の命令の名前 (\ なし: mathbb、frac) も英単語として打てるように
db = sqlite3.connect(source)
tex = db.execute("SELECT word, weight FROM english_math_dictionary WHERE type = 1").fetchall()
raw = Counter(c for r in rows for c in TEX_CMD.findall(r["title"] + " " + r["summary"]))
have = {w.lower() for w in words}
for command, _ in tex:
    name = command[1:]
    if name.isalpha() and name.lower() not in have and name not in TEX_SKIP:
        k = raw.get(command, 0)
        words[name] = round(-100 * math.log10(k / n)) if k else TEX_UNSEEN

if os.path.exists(out_path):
    os.remove(out_path)
out = sqlite3.connect(out_path)
out.execute("CREATE TABLE english_math_dictionary (word TEXT PRIMARY KEY, type INTEGER, weight INTEGER)")
out.executemany("INSERT INTO english_math_dictionary VALUES (?, 0, ?)", sorted(words.items()))
out.executemany("INSERT INTO english_math_dictionary VALUES (?, 1, ?)", tex)
out.commit()
print(f"英単語 {len(words):,} 語 (要旨 {len(rows):,} 件) / TeX {len(tex):,}")
