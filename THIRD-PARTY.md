# 使っているデータとライブラリ

mathIME 自身のコードは 0BSD (`LICENSE`)。ほかから来たものと、その条件は次のとおり。ライセンスの原文は `notices/` にある。

## 辞書 (`data/base.dict`)

| もの | 出どころ | 条件 | 原文 |
| --- | --- | --- | --- |
| 日本語の語・品詞のつながりの表・id.def | Mozc の `dictionary_oss` (元は IPAdic と沖縄辞書)。数学のモードの辞書は、数学の文章に合わせてコストを変え、数学の語を足した。日常のモードの辞書は元のコストのまま | Mozc は BSD-3-Clause。IPAdic と沖縄辞書は、表示を付ければ使い・変え・配れる | `notices/mozc-LICENSE.txt`、`notices/mozc-dictionary_oss-README.txt` (IPAdic・沖縄辞書の条件を含む) |
| 足した数学の語の読み | MeCab と IPAdic (mecab-ipadic 2.7.0) で付けた | IPAdic の条件 | `notices/ipadic-COPYING.txt` |
| 英単語と頻度 | arXiv の数学の論文 5,000 件の題名と要旨で数えた頻度 (`tools/english_words.py`) | arXiv のメタデータは CC0 | (要らない) |
| 要旨に出ない一般の英単語 | SCOWL 2020.12.07 の english-words・american-words の 10・20 の段 | 著作権表示と許諾の文を付ければ使える。元の表はパブリックドメイン | `notices/scowl-Copyright.txt` |
| TeX の命令の名前 | 自分のノートで使った命令と、KaTeX の命令の一覧 | KaTeX は MIT | `notices/katex-LICENSE.txt` |
| 語の回数・語の組 | 数学の PDF と自分の TeX ノートを語に切って数えた数 | 元の文は入らず、数だけ | (要らない見込み) |

## プログラムに入る部品

exe と DLL に入る Rust の部品 (windows・serde・serde_json・memmap2・bytemuck など)。どれも MIT を選べるので、MIT の条件で使う。
一覧とライセンス文は `notices/rust-crates.txt` (`python -I tools/rust_notices.py` で作り直す)。

開発の道具 `mk` だけが使う rusqlite・SQLite (MIT / パブリックドメイン) は、配る物には入らない。
