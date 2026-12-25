//! 品詞。辞書の品詞の番号 (Mozc の id.def) のうち変換が名指しで使うものと、文節の区切り方の種類。

/// 名詞,一般。英単語・数式・自分の語も、前後とはこの品詞としてつなぐ。
pub const NOUN: u16 = 1851;
/// 名詞,数,アラビア数字。数字と、数を表す式 ($n$個) の後ろ。
pub const NUMBER: u16 = 2044;
/// 記号,一般。名前の無い記号。
pub const SYMBOL: u16 = 2644;
/// 接頭詞,名詞接続。名詞に付く接頭詞 (余・零) として足す語。
pub const HEAD: u16 = 2600;

/// 辞書の語に無くても、変換がつながりを見る品詞 (0 は文頭)。
pub(crate) fn named() -> impl Iterator<Item = u16> {
    [0, NOUN, NUMBER, SYMBOL, HEAD].into_iter().chain((b'!'..=b'~').map(|c| crate::symbols::symbol_id(c).0))
}

/// 文節の区切り方の種類。品詞の番号ごとに 1 つ、辞書に入れておく (clause.rs が使う)。
pub mod class {
    /// 内容語。この語の前で文節を切る。
    pub const CONTENT: u8 = 0;
    /// 前の語に付く (助詞・助動詞・接尾・非自立の動詞)。
    pub const ATTACH: u8 = 1;
    /// 後ろの語に付く (接頭詞)。
    pub const PREFIX: u8 = 2;
    /// 記号と文頭・文末。1 つで 1 文節。
    pub const SYMBOL: u8 = 3;
}
