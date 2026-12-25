"""数学の文章の名詞と名詞の並び (共変 関手、線型 汎 関数) を数えて、予測変換 (Tab) の句にする。

使い方: python -I tools/phrases.py data/src/tokens.tsv data/src/phrases.tsv [ノートの語 (tools/note_tokens.py の出力) …]
    phrases.tsv       読み・表記・回数。mk build-dict が数学の辞書の予測用の木に入れる (変換には使わない)
    note_phrases.tsv  (phrases.tsv と同じフォルダ) ノートにだけ多い句の候補。1 列目に ○ を付けた句を phrases.tsv に入れる。
                      作り直しても、付けた ○ と × は残す
    wiki_phrases.tsv  (同じフォルダ) data/wiki/tokens.tsv (Wikipedia の数学の記事、tools/wiki_sentences.py) があれば、そこから足す句。
                      本文が CC BY-SA 4.0 なので、上の 2 つには混ぜない
どちらにも入れない言葉は drop_phrases.txt (同じフォルダ) に書く。
予測は主にこの句から出す (辞書だけにある語は出さない) ので、1 語の名詞 (2 字以上) も入れる。
名詞の並びは、助詞・記号・文の頭の後から始まる、2 語以上の名詞の並びの頭の部分だけを数える。数式・数字・英字や名詞の後から始まるもの
(n 次 斉次 の 次 斉次、同変 ベクトル の 変 ベクトル) は句の頭ではないので数えない。
句にするのは、公開の文章 (tokens.tsv の PDF など) に 2 回以上出たものと、note_phrases.tsv で ○ を付けたもの。
ノート (自分のノート tex と、AI が書いたノート ai) の回数は並べる順に使う。ノートだけの言葉は、人名や身の回りのこと、
AI の作った言い回しがあるので、目で見てから入れる。候補は、2 本以上のノートに出て、どの部品も公開の文章にある語の句。
ほとんどいつも同じ語が後ろに続くもの (線型 汎 → 関数) は、その長い方だけを残す。評価用に外した文書は数えない。
"""
import os
import re
import sys
from collections import Counter, defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from wiki_spelling import spelled  # noqa: E402

OWN_NOTES = 3  # 自分のノートの 1 回を、ほかの文章の何回分に数えるか (tools/word_counts.py と同じ)。AI のノートは 1 回分
LONGEST = 5  # 句の語の数の上限
MIN_COUNT = 2  # 公開の文章での回数
MIN_ARTICLES = 2  # Wikipedia の句にする、出てくる記事の数
MIN_NOTES = 2  # ノートの句の候補にする、出てくるノートの数
FRAGMENT = 0.8  # Wikipedia の名詞の並びで、後ろに (何であれ) 名詞が続く割合がこれ以上なら切れ端 (最大冪零、非可算無限)
CONTINUES = 0.7  # 後ろに同じ語がこの割合以上続く句は、長い方だけ残す
NOUN = ("名詞", "接頭詞")
MARKS = ("$", "0", "A")
# 句の終わりにしない語 (部分集合 全体、範彦 氏、微分方程式 入門) と、句の頭にしない語 (第 二 項、各 開 集合)
TAIL = {"全体", "自身", "自体", "達", "たち", "氏", "入門", "解答", "目次", "以外", "同士", "全て", "程度", "等", "上", "下", "内", "中",
        "間", "後", "前", "時", "際", "場合", "方", "側", "毎", "他", "例", "版", "編", "章", "節", "演習"}
HEAD = {"第", "各", "諸", "本", "該", "前記", "上記", "以下", "章", "節", "年度", "例", "問", "図", "表"}
TEXT = re.compile(r"^[ァ-ヶー一-龥々](?:[ぁ-んァ-ヶー一-龥々]*[ァ-ヶー一-龥々])?$")
# Wikipedia の句の頭と終わりにしない語 (n 次元 多様体 の 次元 多様体、日本 数学 会、数学 的 知識)
WIKI_HEAD = {"次元", "次", "進", "階", "日本", "当時", "現在", "今日", "彼", "同", "約", "全", "英語", "日本語"}
WIKI_TAIL = {"者", "人", "年", "語", "圏", "名", "一覧", "的", "賞", "大学", "教授", "研究所", "参照"}
KATAKANA = re.compile(r"[ァ-ヶ]")
HIRAGANA = re.compile(r"^[ぁ-んー]+$")

source, out = sys.argv[1:3]
review = os.path.join(os.path.dirname(out), "note_phrases.tsv")


def read(path, note):
    """(重み, 公開の文章か, 文書, 語の列)。"""
    for line in open(path, encoding="utf-8"):
        kind, doc, held, words = line.rstrip("\n").split("\t")
        if kind in ("tex", "ai") or held == "0":
            weight = OWN_NOTES if kind == "tex" else 1
            yield weight, not note and kind != "tex", (path, doc) if note else None, [w.split("/") for w in words.split(" ")]


def noun(w):
    return len(w) == 4 and w[1] and w[2] in NOUN


def good(x, text, reading):
    return x[2] == "名詞" and x[0] not in TAIL and TEXT.match(text) and HIRAGANA.match(reading)


counts, public, after = Counter(), Counter(), defaultdict(Counter)
notes, parts, known = defaultdict(set), {}, set()


def tally(sentence):
    weight, open_text, doc, words = sentence
    if open_text:
        known.update(w[0] for w in words if noun(w))

    def count(key, pieces):
        counts[key] += weight
        public[key] += open_text
        if doc:
            notes[key].add(doc)
            parts.setdefault(key, pieces)

    for i, w in enumerate(words):
        if not noun(w):
            continue
        text, reading, last = w[0], w[1], None
        if len(text) >= 2 and good(w, text, reading):
            count((reading, text), (text,))
            if i + 1 < len(words) and noun(words[i + 1]):
                after[(reading, text)][words[i + 1][0]] += weight
        before = words[i - 1] if i else None
        if w[0] in HEAD or (before and (noun(before) or before[0] in MARKS)):
            continue
        pieces = [w[0]]
        for j in range(i + 1, min(len(words), i + LONGEST)):
            x = words[j]
            if not noun(x):
                break
            if last:
                after[last][x[0]] += weight
            text, reading, last = text + x[0], reading + x[1], None
            pieces.append(x[0])
            if good(x, text, reading):
                count((reading, text), tuple(pieces))
                last = (reading, text)


for path, note in [(source, False)] + [(p, True) for p in sys.argv[3:]]:
    for sentence in read(path, note):
        tally(sentence)

# 出さない語 (drop_phrases.txt): そのままの表記、* を付けた部品の語 (Wikipedia の句だけ)、+ を付けた残す句
dropped = set()
listed = os.path.join(os.path.dirname(out), "drop_phrases.txt")
if os.path.exists(listed):
    dropped = {line.strip() for line in open(listed, encoding="utf-8") if line.strip() and not line.startswith("#")}

# 前に付けた ○ と ×
marks = {}
if os.path.exists(review):
    for line in open(review, encoding="utf-8"):
        p = line.rstrip("\n").split("\t")
        if len(p) >= 3 and not line.startswith("#") and p[0] in ("○", "×"):
            marks[(p[1], p[2])] = p[0]


def whole(k):
    return max(after[k].values(), default=0) < CONTINUES * counts[k]


phrases = {k: n for k, n in counts.items() if (public[k] >= MIN_COUNT or marks.get(k) == "○") and whole(k)}
candidates = {k: n for k, n in counts.items() if k not in phrases and len(notes[k]) >= MIN_NOTES and all(p in known for p in parts[k]) and whole(k)}


def prune(found):
    """語の切り方が文書で違うと、続く語が割れて上で外れないもの (同変 クリフォード 加 / 加群)。表記で、それで始まる長い句が半分以上なら外す。"""
    longer = Counter()
    for (_, text), n in found.items():
        for k in range(2, len(text)):
            longer[text[:k]] = max(longer[text[:k]], n)
    return {k: n for k, n in found.items() if longer[k[1]] < n / 2}


phrases = {k: n for k, n in prune(phrases).items() if k[1] not in dropped}
candidates = {k: n for k, n in prune({**phrases, **candidates}).items() if k in candidates}
with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.writelines(f"{r}\t{t}\t{n}\n" for (r, t), n in sorted(phrases.items()))
with open(review, "w", encoding="utf-8", newline="\n") as f:
    f.write("# 採否 (○ で句に入れる・× で入れない・空はまだ見ていない) <TAB> 読み <TAB> 表記 <TAB> ノートでの回数 (自分のノートは 3 倍) <TAB> 出てくるノートの数\n")
    kept = {k: m for k, m in marks.items() if k not in candidates and m == "○"}
    for k in sorted(candidates, key=lambda k: (-len(notes[k]), -counts[k], k)):
        f.write(f"{marks.get(k, '')}\t{k[0]}\t{k[1]}\t{counts[k]}\t{len(notes[k])}\n")
    # ○ を付けたが、もう候補でない (公開の文章にも出るようになった) もの
    for k, m in sorted(kept.items()):
        f.write(f"{m}\t{k[0]}\t{k[1]}\t{counts[k]}\t{len(notes[k])}\n")
print(f"句 {len(phrases)} / ノートの句の候補 {len(candidates)} (○ {sum(m == '○' for m in marks.values())})")


def people(folder):
    """Mozc の元の辞書の表記 (すべて) と、姓、名。"""
    texts, family, given = set(), set(), set()
    ids = [line.split(" ", 1)[1] for line in open(os.path.join(folder, "id.def"), encoding="utf-8") if " " in line]
    for name in os.listdir(os.path.join(folder, "mozc_oss")):
        if name.startswith("dictionary"):
            for line in open(os.path.join(folder, "mozc_oss", name), encoding="utf-8"):
                _, lid, _, _, text = line.rstrip("\n").split("\t")[:5]
                texts.add(text)
                if ids[int(lid)].startswith("名詞,固有名詞,人名,"):
                    (family if ",姓," in ids[int(lid)] else given).add(text)
    return texts, family, given


# Wikipedia の句 (変換の語にもなる)。上の 2 つを書いた後に、同じ回数の表へ足して数えるので、上の 2 つは変わらない
folder = os.path.dirname(out)
wiki = os.path.join(folder, "..", "wiki", "tokens.tsv")
if os.path.exists(wiki):
    notes.clear()
    parts.clear()
    for sentence in read(wiki, True):
        tally(sentence)
    texts, family, given = people(folder)

    def wanted(k):
        """2 本以上の記事に出る、名詞の並びか、Mozc に無い 1 語 (軽減・ロナルド のような、日常の語と人の名前を外す)。"""
        p = parts[k]
        if len(notes[k]) < MIN_ARTICLES or k in phrases or not whole(k) or marks.get(k) == "×" or p[0] in WIKI_HEAD or p[-1] in WIKI_TAIL:
            return False
        if k[1] in dropped or ("+" + k[1] not in dropped and any("*" + x in dropped for x in p)):
            return False
        if len(p) == 1:
            return k[1] not in texts
        if sum(after[k].values()) >= FRAGMENT * counts[k]:
            return False
        return not (len(p) == 2 and p[0] in family and p[1] in given and not KATAKANA.search(k[1]))

    found = {k: counts[k] for k in parts if wanted(k)}
    found = {k: n for k, n in prune({**phrases, **found}).items() if k in found}

    ours, merged = {(r, spelled(t)) for r, t in phrases}, Counter()
    for (r, t), n in found.items():
        if (r, spelled(t)) not in ours:
            merged[(r, spelled(t))] += n
    found = merged
    with open(os.path.join(folder, "wiki_phrases.tsv"), "w", encoding="utf-8", newline="\n") as f:
        f.write("# 日本語版 Wikipedia (https://ja.wikipedia.org/) の数学の記事から数えた句: 読み <TAB> 表記 <TAB> 回数。CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/deed.ja)\n")
        f.writelines(f"{r}\t{t}\t{n}\n" for (r, t), n in sorted(found.items()))
    print(f"Wikipedia の句 {len(found)}")
