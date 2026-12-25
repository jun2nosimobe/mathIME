"""日本語版 Wikipedia の数学の記事から文を取り出す。予測の句 (tools/phrases.py の wiki_phrases.tsv) を数えるのに使う。

    python -I tools/wiki_sentences.py list  data/wiki/list.tsv                      記事の一覧 (約 10 分)
    python -I tools/wiki_sentences.py fetch data/wiki/list.tsv data/wiki/raw.jsonl  本文 (約 30 分。止まったら、同じ命令で続きから)
    python -I tools/wiki_sentences.py text  data/wiki/raw.jsonl data/wiki/sentences.tsv   文 (wiki <TAB> 文 <TAB> 記事の番号)
この後、WSL で tools/note_tokens.py に渡して data/wiki/tokens.tsv を作る。

要求が多いと断られる (429) ので、1 つずつ順に送り、Retry-After だけ待つ。
本文は CC BY-SA 4.0。data/wiki は git に入れず、控えも取らない。
"""
import html
import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

API = "https://ja.wikipedia.org/w/api.php"
AGENT = "math-ime-research/0.1 (generic client)"
# 下のカテゴリまで含めて探す (deepcat) 分野。広いカテゴリは途中で切られるので、重なってもよいように並べる
FIELDS = """数学に関する記事 代数学 抽象代数学 線型代数学 群論 環論 可換環論 表現論 圏論 ホモロジー代数 幾何学 微分幾何学 代数幾何学 位相幾何学
位相空間論 解析学 微分積分学 複素解析 関数解析学 調和解析 微分方程式 測度論 確率論 数論 集合論 数理論理学 グラフ理論 特殊関数 数学の定理""".split()
# 記事のカテゴリの名前で、数学の記事かどうかを決める (deepcat は 物理・計算機・人物 の記事も拾う)
MATH = re.compile(r"数学|代数|幾何|解析学|数論|整数|群論|環論|体論|圏論|集合論|位相|多様体|トポロジー|函数|関数|微分|積分|測度|確率論|確率分布|組合せ|組み合わせ|"
                  r"グラフ理論|数理論理|証明論|モデル理論|作用素|ベクトル|行列|多項式|級数|不等式|定理|予想|数の|順序|表現論|ホモロジー|コホモロジー|"
                  r"曲線|曲面|多面体|多角形|三角形|円$|特殊")
OTHER = re.compile(r"物理|力学|電磁|電気|工学|化学|プログラミング|ソフトウェア|計算機|コンピュータ|天文|経済|金融|音|生物|医|統計学|機械学習|暗号|信号|光学|歴史|書籍|賞|"
                   r"人工知能|単位|エポニム$")
PERSON = re.compile(r"数学者|物理学者|人物|年生|年没")
FORMULA = re.compile(r"<math|\{\{\s*(?:math|mvar)\s*\|", re.I)
MIN_FORMULAS = 5
END = re.compile(r"\n=+\s*(参考文献|脚注|出典|外部リンク|関連項目|関連文献|文献|注釈|注|参照|読書案内|関連書籍)[^\n]*=+.*", re.S)
JAPANESE = re.compile(r"[ぁ-んァ-ヶ一-龥]")
MARKUP = re.compile(r"[\[\]{}<>|=]")


def call(**params):
    data = urllib.parse.urlencode({**params, "action": "query", "format": "json", "formatversion": "2"}).encode()
    for attempt in range(12):
        try:
            with urllib.request.urlopen(urllib.request.Request(API, data=data, headers={"User-Agent": AGENT}), timeout=90) as r:
                found = json.load(r)
            time.sleep(1.5)
            return found
        except urllib.error.HTTPError as e:
            if e.code not in (429, 503):
                raise
            time.sleep(int(e.headers.get("retry-after") or 5) + 1 + attempt)
    raise SystemExit("断られ続けたので止めた")


def make_list(out):
    found = {}
    for field in FIELDS:
        more = {"sroffset": 0}
        while more:
            d = call(list="search", srsearch=f'deepcat:"{field}" insource:"math"', srlimit=500, srnamespace=0, srprop="size", srinfo="totalhits", **more)
            for x in d["query"]["search"]:
                found.setdefault(x["title"], (field, x["size"]))
            more = {"sroffset": d["continue"]["sroffset"]} if "continue" in d else None
        print(field, len(found), flush=True)
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.writelines(f"{t}\t{field}\t{size}\n" for t, (field, size) in found.items())


def fetch(source, out):
    done = {json.loads(line)[0] for line in open(out, encoding="utf-8")} if os.path.exists(out) else set()
    titles = [t for t in (line.split("\t")[0] for line in open(source, encoding="utf-8")) if t not in done]
    with open(out, "a", encoding="utf-8", newline="\n") as f:
        for i in range(0, len(titles), 50):
            more = {}
            while more is not None:
                d = call(prop="revisions", rvprop="content", rvslots="main", titles="|".join(titles[i:i + 50]), **more)
                for p in d["query"]["pages"]:
                    if p.get("revisions"):
                        f.write(json.dumps([p["title"], p["revisions"][0]["slots"]["main"]["content"]], ensure_ascii=False) + "\n")
                f.flush()
                more = d.get("continue")


def is_math(title, text):
    names = [re.sub(r"\|.*", "", c) for c in re.findall(r"\[\[Category:([^\]]*)\]\]", text, re.I)]
    math = sum(bool(MATH.search(n)) and not OTHER.search(n) for n in names)
    other = sum(bool(OTHER.search(n)) for n in names)
    return math > other and "一覧" not in title and not any(map(PERSON.search, names)) and len(FORMULA.findall(text)) >= MIN_FORMULAS


def clean(t):
    t = re.sub(r"<!--.*?-->", "", t, flags=re.S)
    t = re.sub(r"<ref[^>]*/>|<ref.*?</ref>", "", t, flags=re.S | re.I)
    # 別行立ての式は文の切れ目、文の中の式は $x$
    t = re.sub(r"\n[:*#;]*\s*<math[^>]*>.*?</math>\s*[.,。、]?(?=\n)", "\n\n", t, flags=re.S)
    t = re.sub(r"<math[^>]*>.*?</math>", "$x$", t, flags=re.S)
    t = re.sub(r"\{\{\s*(?:math|mvar)\s*\|(?:[^{}]|\{\{[^{}]*\}\})*\}\}", "$x$", t, flags=re.I)
    before = None
    while before != t:
        before = t
        t = re.sub(r"\{\{\s*仮リンク\s*\|([^|{}]*)[^{}]*\}\}", lambda m: (re.search(r"label=([^|}]*)", m.group()) or m).group(1), t)
        t = re.sub(r"\{\{[^{}]*\}\}", "", t)
    t = END.sub("", t)
    t = re.sub(r"\{\|.*?\|\}", "\n", t, flags=re.S)
    t = re.sub(r"\[\[(?:File|ファイル|画像|Image|Category|カテゴリ)[^\[\]]*(?:\[\[[^\]]*\]\][^\[\]]*)*\]\]", "", t, flags=re.I)
    t = re.sub(r"\[\[(?:[^\]|]*\|)?([^\]|]*)\]\]", r"\1", t)
    t = re.sub(r"'{2,}", "", t)
    t = re.sub(r"\n=+[^\n]*=+", "\n", t)
    t = html.unescape(re.sub(r"</?(?:sub|sup|i|b|span|div|br|p|nowiki|small|em)[^>]*>", "", t))
    # 読みや英語だけのかっこ (英: Kähler manifold)
    return re.sub(r"[（(][^（）()ぁ-んァ-ヶ一-龥]*[）)]", "", t)


def write_text(source, out):
    pages = count = 0
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for number, line in enumerate(open(source, encoding="utf-8")):
            title, text = json.loads(line)
            if not is_math(title, text):
                continue
            pages += 1
            seen = set()
            for para in clean(text).split("\n"):
                for s in re.split(r"(?<=[。．])", para.lstrip(":*#; ")):
                    s = re.sub(r"\s+", " ", s).strip()
                    if len(JAPANESE.findall(s)) >= 5 and len(s) <= 300 and s not in seen and not MARKUP.search(s.replace("$x$", "")):
                        seen.add(s)
                        f.write(f"wiki\t{s}\t{number}\n")
                        count += 1
    print(f"数学の記事 {pages} / 文 {count}")


{"list": make_list, "fetch": fetch, "text": write_text}[sys.argv[1]](*sys.argv[2:])
