//! 変換の係数。調整する値は、すべてここに置く。
//!
//! `Weights` は日常と数学のどちらのモードでも使う係数、`MathWeights` は数学のモードだけの規則 (math.rs) の係数。

/// 道を選ぶときの係数。英語の値は、日本語の辞書と同じ尺度 (−500·ln p) にそろえてある。
#[derive(Clone, Debug)]
pub struct Weights {
    /// 日本語の文の中で英語に移るコスト。
    pub english: i32,
    /// 辞書に無い英字の列の、基本のコスト。これに、英語らしい文字の並び (letters) のコストを足す。
    pub unknown: i32,
    /// 辞書の英単語の前か後ろに助詞 (と・は・が…) の打鍵が付いたのを、まとめて辞書に無い英字と読むのに足すコスト (LoRAtoha の LoRAto、gasection)。
    pub particle_tail: i32,
    /// 辞書に無い英字の列が、打った英字の並びの頭から始まる辞書の英単語の、後ろ半分になっているコスト (notes を の|tes と読む)。
    pub fragment: i32,
    /// 英単語と空白の後の、4 文字以上の英単語を安くする分 (etale site の site を して と読まない)。
    pub spaced_english: i32,
    /// 大文字で始まる英字を安くする分。
    pub capital: i32,
    /// 空白や括弧で区切られた英字を安くする分。
    pub delimited: i32,
    /// 区切りなしで英語が続くコスト。
    pub glued: i32,
    /// 4 文字以上の英単語を 2 つ以上つなげて 1 語と見るコスト (welldefined)。ハイフンでつないだもの (well-defined) には要らない。
    pub compound: i32,
    /// n を 1 回だけ打って ん と読み、次も n で始まるコスト (konna)。
    pub single_n: i32,
    /// 母音の前の n 1 つを ん と読み、すぐ後に英単語を続けるコスト (heimenor → 平面or)。
    pub open_n: i32,
    /// 辞書に無いかな 1 文字。
    pub unknown_kana: i32,
    /// 打ちかけのローマ字。
    pub pending: i32,
    /// 打っている途中で、今の見え方と同じ語を安くする分 (live)。
    pub keep: i32,
    /// 優遇しない、後ろの文節の数。
    pub loose: usize,
    pub beam: usize,
    /// 一番安い道より、これだけ高い道は捨てる。
    pub slack: i32,
    /// 日本語として読み直すとき、英字 1 文字ごとに足すコスト。
    pub avoid: i32,
    /// かなの後の `-` を、前の語の伸ばし棒と読むコスト (どーびるーと)。
    pub long: i32,
    /// 日本語の語の後の `-` を、ハイフンと読むのに足すコスト。
    pub dash: i32,
    /// 語の組を使うか。切るのは、効き目を測るとき (mk rules) だけ。
    pub pairs: bool,
}

impl Default for Weights {
    fn default() -> Self {
        Weights {
            english: 2500,
            particle_tail: 1500,
            fragment: 1500,
            spaced_english: 4000,
            unknown: 3000,
            capital: -1500,
            delimited: -4000,
            glued: 12000,
            compound: 4000,
            single_n: 1500,
            open_n: 2000,
            unknown_kana: 8000,
            pending: 2000,
            keep: 300,
            loose: 1,
            beam: 40,
            slack: 7000,
            avoid: 5000,
            long: 1500,
            dash: 5000,
            pairs: true,
        }
    }
}

/// 数学のモードだけの規則 (math.rs) の係数。
#[derive(Clone, Debug)]
pub struct MathWeights {
    /// 数だけの式 ($2$) を、数としてつなぐコスト。
    pub digits: i32,
    /// 小文字の式 ($n+1$) を、数としてつなぐコスト。
    pub letters: i32,
    /// 1 字だけの英字 (psinn の p) を、数としてつなぐのに足すコスト (p進、n個)。
    pub letter: i32,
    /// 記号の隣の 1 字だけの母音を、式の文字と読むコスト (a=b)。
    pub variable: i32,
    /// 修飾付きの語を、付けずに打ったもの (kunneth) のコスト。
    pub accented: i32,
    /// 式のすぐ後ろの 化 に足すコスト。
    pub math_ka: i32,
    /// 閉じていない `$` を、ただの記号と読むコスト。
    pub open_math: i32,
    /// 次の 2 つは、規則を使うか。切るのは、効き目を測るとき (mk rules) だけ。
    pub lone_n: bool,
    pub particles: bool,
}

impl Default for MathWeights {
    fn default() -> Self {
        MathWeights { digits: -1000, letters: 0, letter: -1000, variable: 0, accented: 5000, math_ka: 500, open_math: 3000, lone_n: true, particles: true }
    }
}
