"""Wikipedia の記事の 20 本に 1 本を評価用に外し、その文から評価の文を作る。手元の文だけでは、辞書に無い分野の弱さが見えないため。

    python -I tools/wiki_cases.py data/wiki/sentences.tsv data/wiki/tokens.tsv 読み付きの文.tsv
    mk make-cases 読み付きの文.tsv data/src/cases_wiki.tsv
    MK_CASES=data/src/cases_wiki.tsv mk eval
tokens.tsv の外した記事に印 (3 列目を 1) を付けるので、この後に word_counts.py と phrases.py を動かす。何度動かしても同じ記事になる。
読みは自動で付けたもの。文は CC BY-SA 4.0 なので git に入れない。
"""
import re
import sys

HELD = 20  # 記事の番号がこれの倍数なら外す
SHORTEST, LONGEST = 12, 70  # 文の長さ
PLAIN = re.compile(r"^(?:[ぁ-んァ-ヶー一-龥々、。]|\$x\$)+$")  # 括弧・数字・英字のある文は、打ち方が決まらないので使わない

sentences, tokens, out = sys.argv[1:4]


def reading(want, words):
    """文の読み (数式と句読点はそのまま)。語の列と合わないか、読みの無い語があれば None。"""
    text, at = "", 0
    for surface, kana, *_ in (w.split("/") for w in words.split(" ")):
        if surface == "$":
            surface = kana = "$x$"
        elif surface == "、":  # 記号はどれも 、 になっている
            surface = kana = want[at : at + 1]
        if not kana or not want.startswith(surface, at):
            return None
        text, at = text + kana, at + len(surface)
    return text if at == len(want) else None


lines = open(tokens, encoding="utf-8").read().splitlines()
texts = open(sentences, encoding="utf-8").read().splitlines()
assert len(lines) == len(texts), "sentences.tsv と tokens.tsv の行が合わない"
cases, marked = {}, []
for text, line in zip(texts, lines):
    kind, doc, _, words = line.split("\t")
    held = int(doc) % HELD == 0
    marked.append(f"{kind}\t{doc}\t{int(held)}\t{words}\n")
    want = re.sub(r"\$[^$]*\$", "$x$", text.split("\t")[1])
    if held and SHORTEST <= len(want) <= LONGEST and PLAIN.match(want):
        if kana := reading(want, words):
            cases[want] = kana
with open(tokens, "w", encoding="utf-8", newline="\n") as f:
    f.writelines(marked)
with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.writelines(f"wiki\t{want}\t{kana}\n" for want, kana in cases.items())
print(f"評価の文 {len(cases)}")
