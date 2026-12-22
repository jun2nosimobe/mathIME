"""数学の文章の語の並び (tools/corpus_tokens.py の出力) から、辞書づくりに使う回数と語の組を数える。

使い方: python -I tools/word_counts.py data/src/tokens.tsv data/src [ノートの語 (tools/note_tokens.py の出力) …]
    counts.tsv  読み・表記・品詞・回数。数学の文章に出ない語 (血) を下げるのに使う。余弦・準同型 のような名詞の続き (5 語まで) も数える
    pairs.tsv   前の語・次の語・安くする分。続きやすい組 (関数 の 値、数式 の 次数)。前の語が = の行は、組を見るときに飛ばす語
評価用に外した文書は数えない。ノートの語は、どちらの回数にも足す (KEPT の表記は除く)。表記の好み (settings/notation.tsv) は、これでは変わらない。
"""
import math
import os
import re
import sys
from collections import Counter, defaultdict

OWN_NOTES = 3  # 自分のノートの 1 回を、ほかの文章の何回分に数えるか
KANA_RATIO = 3  # かなの表記がこれ倍以上多い語 (事・出来る) は、かなの語と同じく飛ばす
MIN_PAIR = 2
SPLIT = {"付き"}  # かなと漢字で割れる語。どちらで書いても同じに扱うため、かなの語と同じく飛ばす
# 最近のノートでは逆の表記 (交叉・気づく・下ろす・取り換える) が多くても、今の好みを変えない。ノートの分は数えない
KEPT = re.compile("交差|気付|気が付|降ろ|取り替")
MIN_BONUS, MAX_BONUS = 100, 3000
# 数式・数字・英字の後の組で、偶然に続く見込みの回数に足す回数 (セメスター・壺 が 2 回続いただけで大きく安くならないように)
PRIOR = 2
MARKS = ("$", "0", "A")
HIRAGANA = re.compile(r"^[ぁ-んー]+$")
JAPANESE = re.compile(r"^[ぁ-んァ-ヶー一-龥々]+$")
KANJI = re.compile(r"[一-龥々]")

source, out = sys.argv[1:3]


def read(path):
    for line in open(path, encoding="utf-8"):
        kind, _, held, words = line.rstrip("\n").split("\t")
        if kind == "tex" or held == "0":
            yield kind == "tex", [w.split("/") for w in words.split(" ")]


sentences = list(read(source))
notes = [(own, [["×"] if KEPT.search(w[0]) else w for w in words]) for path in sys.argv[3:] for own, words in read(path)]

counts, kana, kanji, readings = Counter(), Counter(), Counter(), defaultdict(set)
for _, words in sentences:
    for w in words:
        if len(w) != 4 or not w[1]:
            continue
        if w[0] == w[1]:
            kana[w[0]] += 1
        else:
            kanji[w[0]] += 1
            readings[w[0]].add(w[1])


def noun(w):
    return len(w) == 4 and w[1] and w[2] in ("名詞", "接頭詞")


for own, words in sentences + notes:
    weight = OWN_NOTES if own else 1
    for i, w in enumerate(words):
        if len(w) != 4 or not w[1]:
            continue
        text, reading = w[:2]
        if HIRAGANA.match(reading) and KANJI.search(text):
            counts[(reading, text, w[2])] += weight
        for x in words[i + 1 : i + 5] if noun(w) else []:
            if not noun(x):
                break
            text, reading = text + x[0], reading + x[1]
            if HIRAGANA.match(reading) and KANJI.search(text):
                counts[(reading, text, "名詞")] += weight
skip = SPLIT | {t for t in kanji if JAPANESE.match(t) and any(kana[r] >= max(3, KANA_RATIO * kanji[t]) for r in readings[t])}

pairs, total, before = Counter(), Counter(), Counter()
for own, words in sentences + notes:
    weight, last = OWN_NOTES if own else 1, None
    for w in words:
        if len(w) != 4:
            last = None
            continue
        text, reading, pos, _ = w
        if not reading and text in MARKS:
            last = text
        elif HIRAGANA.match(text) or text in skip:
            continue
        elif pos == "記号" or not JAPANESE.match(text):
            last = None
        else:
            total[text] += weight
            if last:
                pairs[(last, text)] += weight
                before[last] += weight
            last = text

with open(os.path.join(out, "counts.tsv"), "w", encoding="utf-8", newline="\n") as f:
    f.writelines(f"{r}\t{t}\t{p}\t{n}\n" for (r, t, p), n in sorted(counts.items()) if n >= 2)
everything, kept = sum(total.values()), 0
with open(os.path.join(out, "pairs.tsv"), "w", encoding="utf-8", newline="\n") as f:
    f.writelines(f"=\t{t}\t0\n" for t in sorted(skip))
    for (a, b), n in sorted(pairs.items()):
        # 偶然に続く見込みより、どれだけ多いか。数式・数字・英字の後は、見込みに PRIOR 回を足して控えめにする
        # (数回しか出ない語が 2 回続いただけで、上限近くまで安くなっていた。ふつうの語の組は、控えめにすると評価が下がる)
        if a in MARKS:
            bonus = 500 * math.log(n / (before[a] * total[b] / everything + PRIOR))
        else:
            bonus = 500 * math.log((n - 0.5) / before[a] / (total[b] / everything))
        if n >= MIN_PAIR and bonus >= MIN_BONUS:
            f.write(f"{a}\t{b}\t{int(min(MAX_BONUS, bonus))}\n")
            kept += 1
print(f"語 {len(counts)} / 組 {kept} / 飛ばす語 {len(skip)}")
