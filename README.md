# mathIME

数学入力を作るために自分用にAIに作らせたものを公開したもの.
数学のノートを書くための Windows の日本語入力。日本語・英語・TeX を切り替えずに混ぜて打てる。

| 打つもの | 出るもの |
| --- | --- |
| `dgkennnoteigi` | dg圏の定義 |
| `fnokernel` | fのkernel |
| `$f(x)$notoki` | $f(x)$のとき |

## 入れる

Releases の zip を開き、中の `install.ps1` を `powershell -ExecutionPolicy Bypass -File install.ps1` で実行する。
Windows 10 / 11 の 64 ビットのアプリで使える。使い方は [docs/使い方.md](docs/使い方.md)。

コードは 0BSD (`LICENSE`)。辞書は Mozc・IPAdic などから作っている。条件は [THIRD-PARTY.md](THIRD-PARTY.md)。

## 開発

設計は [docs/DESIGN.md](docs/DESIGN.md)。今は段階 2 の試作 (TSF で打てる形) まで。

基本の辞書 (数学 `data/base.dict`、日常 `data/daily.dict`) を作る元のデータ (`data/src`) は、このリポジトリに入っていない。
ビルドして試すときは、Releases の zip の中の `data/base.dict` と `data/daily.dict` をこのフォルダの `data/` に置く。

| 場所 | 中身 |
| --- | --- |
| `crates/core` | 変換の中心。OS に依存しない |
| `crates/data` | 辞書と設定を読む。単語を足す |
| `crates/icon` | タスクバーとトレイのアイコンを描く |
| `crates/proto` | DLL と exe のやり取りの形 |
| `crates/server` | `mathime.exe`。変換、候補の窓、トレイ |
| `crates/tip` | `mathime_tip.dll`。アプリの中で動く TSF の部分 |
| `crates/cli` | 開発用の道具 `mk` |
| `tests/cases.tsv` | 評価の文 707。公開版には無い (`tests/README.md`) |
| `tests/cases_unseen.tsv` | 係数を選ぶのに使っていない文 約 5,900。読みは自動で付けたまま |
| `tests/cases_short.tsv` | 同じ文を普段の打ち方 (si、ti、tu、hu、sha、tya、ji) の打鍵にしたもの。`tools/short_spelling.py` で作る |
| `tests/cases_daily.tsv` | ふだんの文と語 897。Mozc の回帰テストと評価の文、手で集めた人名・地名・難しい語・慣用句から `mk make-cases` で作った。日常のモードで測る (`MK_MODE=daily`) |
| `settings/notation.tsv` | 表記の好み (全て・取る・よい)。自分のノートから作った。変えたら辞書を作り直す |
| `settings/kana.tsv` | 打っている間はひらがなで見せる語 (言う → いう)。Space を押すと漢字から選べる。保存すると効く |
| `settings/demote.tsv` | 出したくない語。変えたら辞書を作り直す |
| `settings/nouns.tsv` | どちらのモードでも足す名詞 (1 字だけの え)。変えたら辞書を作り直す |
| `settings/math/terms.tsv` | 数学のモードだけで足す語。割れていた数学の語、頭に付く字 (余・零・正)、接尾としてしか無い語 (値・体)。`mk add-list` で決めたコスト付き。変えたら辞書を作り直す |
| `settings/math/english.tsv` | 数学のモードだけで足す、英語の辞書に無い数学の英単語。変えたら辞書を作り直す |
| `settings/pairs.tsv` | 手で書いた語の組 (雨 → 降る、傘 → 差す)。数学の文章からは数えられない、ふだんの文の組。変えたら辞書を作り直す |
| `settings/symbols.tsv` | 記号の候補 (あるふぁ → α、やじるし → →、どうち → ⇔)。同じ読みの名詞のすぐ後ろに並ぶ。3 列目の下げ幅で後ろに回せる。変えたら辞書を作り直す |
| `settings/accents.tsv` | 修飾の付いた文字を含む語 (étale、Čech)。付けずに打つと候補に出る (数学のモードだけ)。保存すると効く |
| `settings/keys.tsv` | キーの割り当て。保存すると効く |
| `settings/habits.tsv` | つづりの癖。使わないつづりに足すコスト |
| `tools/runs.py` | 数学の文章の複合語を数えて `data/src/runs.tsv` を作る (`mk missing` に渡す) |
| `tools/english_cases.py` | 辞書に無い英単語の見分けを測る用意 |
| `tests/regress.tsv` | これまでに直した例。全部通ること |
| `data/` | 辞書と自分の語 (Git に入れない) |
| `experiments/` | 設計のための試作 (公開版には無い) |

### 道具

```
cargo build --release
cargo test --release

# 英語の辞書を作る (arXiv の要旨と SCOWL から。TeX の命令の表は ime_eng の eng_dict.db から写す)
python -I tools/english_words.py data/src/arxiv_abstracts.jsonl data/src/scowl data/src/eng_dict.db data/src/eng_words.db
# 基本の辞書を作る (日本語は learn_math_japanese の v2/build.py --all の出力から。約 3 秒)
# 日常の辞書の元: google/mozc の src/data/dictionary_oss/dictionary0*.txt を data/src/mozc_oss/ に置く (無ければ数学の元で代える)
target/release/mk build-dict data/src/mydict.db data/src/matrix.dat data/src/id.def data/src/eng_words.db

target/release/mk eval            # 精度と、直した例 (-v で外れた文)
target/release/mk live            # 打っている途中の見え方の揺れ
target/release/mk bench           # 速さ
cargo run --release -p mk-data --example profile          # 1 打鍵の時間の内訳 (変換と、窓の候補)
cargo run --release -p mk-data --example snapshot -- 出力.txt   # 変換・候補・途中の見え方をすべて書き出す (約 3 分)。整理の前後で比べる
cargo run --release -p mk-data --example stress           # 本物の辞書で、でたらめなキーを 60 秒流す
cargo run --release -p mk-data --example stress -- long   # 長くつながった打鍵の時間
target/release/mk try dgkennnoteigi
target/release/mk predict kohomo daisuu   # Tab の予測の候補
target/release/mk foresee -v   # 打っている間に見せる予測の当たる割合 (MK_CASES で文を替える)
target/release/mk spell grothendik        # つづりを直した形。見本で測るときは mk spell tests/spell.tsv
python -X utf8 tools/predict_eval.py tests/cases.tsv target/release/mk.exe   # 予測の評価 (答えの順位と、数学の文章に出ない語の割合)
target/release/mk why x=aniyori x=aにより   # なぜその変換になるか。出てほしい文との差を、語ごとのコストで出す
target/release/mk rules                    # 規則を 1 つずつ切って、評価の文がどれだけ変わるかを測る (名前を付けると、変わる文も出す)
target/release/mk type "kansuunoatai "   # 1 キーごとの見え方 (空白は変換)
target/release/mk add ほりもろじー ホリモロジー
target/release/mk add monopoly            # 英単語

# 割れる語を探して、まとめて足す。使っている辞書を変えずに試すときは、写しを作って MK_ROOT で指す
target/release/mk missing data/src/runs.tsv
target/release/mk add-list 読みと表記.tsv

# 数学の文章で数え直す (文章を変えたとき。1 行目は WSL の learn_math_japanese の中で)
.venv/bin/python …/tools/corpus_tokens.py …/data/src/tokens.tsv
python -X utf8 tools/scrub_private.py   # 氏名などを置き換える (規則は data/src/private.tsv。git に入れない)
# ノートの語: WSL で tools/note_sentences.py (自分のノートは data/src/own_notes.txt) → tools/note_tokens.py → data/src/notes/tokens.tsv
python -I tools/word_counts.py data/src/tokens.tsv data/src data/src/notes/*.tsv
python -I tools/phrases.py data/src/tokens.tsv data/src/phrases.tsv data/src/notes/*.tsv   # Tab の予測の句 (共変関手)
# Wikipedia の語・組・句 (data/wiki.dict、CC BY-SA 4.0): tools/wiki_sentences.py の list → fetch → text、WSL の tools/note_tokens.py → data/wiki/tokens.tsv、
#   tools/wiki_cases.py (評価用の記事を外す。評価は MK_CASES=data/src/cases_wiki.tsv mk eval)、もう一度 word_counts.py と phrases.py、mk build-dict
# 予測に出さない語は data/src/drop_phrases.txt に足して、phrases.py と mk build-dict
# ノートにだけ出る句の候補は data/src/note_phrases.tsv に出る。1 列目に ○ (入れる) か × を付けて、もう一度 phrases.py
python -X utf8 tools/runs.py
```

`mk eval` の「好み除く」は、どちらの書き方でもよいもの (満たす / みたす、線形 / 線型) を同じとみなした正解率。
組は `settings/notation.tsv` と `tests/variants.tsv`。割れている表記の一覧は [docs/表記の割れ.md](docs/表記の割れ.md)。

別の文で測るときは `MK_CASES=tests/cases_unseen.tsv` を付ける。

### ソースから入れる・外す

```
powershell -ExecutionPolicy Bypass -File tools\install.ps1            # 登録・入れ替え (管理者の確認が 1 回)
powershell -ExecutionPolicy Bypass -File tools\install.ps1 -Remove    # 取り消し
```

- Win+Space で選ぶ。
- 入れ替えた DLL は、アプリを開き直すと効く。64 ビットのアプリだけで使える。
- 辞書と設定は、このフォルダの `data/` と `settings/` を使う。変わると自動で読み直す。
- 単語は、タスクトレイの「数」から足せる。

設定の窓は、トレイの「数」→「設定」か `mathime.exe --settings` (スタートメニューの「mathIME の設定」) で開く。利用者向けの説明は [docs/使い方.md](docs/使い方.md)。

配る形 (zip) は `powershell -ExecutionPolicy Bypass -File tools\package.ps1` で `target\package\` に作る。
zip を開いた中の `install.ps1` で入る (ビルドは要らない)。

DLL や exe を変えたときは、登録の前に次を通す。

```
cargo build --release
cargo test --release -p mk-tip -- --ignored --skip works_when      # 登録せずに動かす
cargo test --release -p mk-tip -- --ignored works_when             # 登録したものを動かす (窓が 2 秒ほど前に出る)
```

### 変換を変えたとき

誤変換は、まず `mk why 打鍵 出てほしい文` で見る。「作れません」なら語か読みの問題で、単語を足す。差が出るなら、* の付いた語のどのコストで負けたかが分かる。

変換の流れ (どの段階がどのファイルか) は `crates/core/src/lib.rs` の頭に書いてある。

| 変えたいもの | 場所 (`crates/core/src`) |
| --- | --- |
| 係数の値 | `weights.rs` |
| 各位置から始まる語の並べ方 | `words.rs` |
| 隣の打鍵を見る規則 (`(ii)`、`a=b`、`n-次元`) | `near.rs`。足したら `mk rules` の一覧 (`crates/cli/src/rules.rs`) にも例を足す |
| 語と語のつなぎのコスト | `link.rs`。変換と候補の両方に効く |
| 半角にする記号・記号の品詞 | `symbols.rs` |
| 数式の範囲 | `tex.rs` |
| 品詞の番号 (名詞・数・記号) と文節の区切り方の種類 | `pos.rs` |
| 変換の入口 (`decode`・`live`) と、段階のあいだで渡す語 | `engine.rs` |
| 探索・候補・キー操作 | `decode.rs`・`clause.rs`・`session.rs` |

確かめる手順:

1. `cargo test --release` と `mk eval`。直した例は全部通り、評価の文は設計書の 5.1 の値を下回らないこと。
2. `MK_CASES=tests/cases_unseen.tsv mk eval` でも確かめる。707 文だけに合わせた調整をしないため。
3. 報告された例は `tests/regress.tsv` に足す。

GPL のコードは使わない (設計書の 7 章)。
