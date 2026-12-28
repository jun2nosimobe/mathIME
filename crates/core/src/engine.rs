//! 変換の入口と、段階のあいだで受け渡すもの (語・左側の文)。
//!
//! 外から呼ぶのは decode (打ち終えた変換)・live (打っている途中)・clauses と candidates (文節と候補、clause.rs)。

use crate::dict::{bonus, Dict, Lang, Pair};
use crate::kana_first::KanaFirst;
use crate::letters::Letters;
use crate::lone::Edge;
use crate::math::Math;
use crate::romaji::Habits;
use crate::user::UserDict;
use crate::weights::Weights;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Japanese,
    English,
    /// TeX の数式と命令。
    Tex,
    Number,
    Symbol,
    Space,
    /// 打ちかけのローマ字。
    Pending,
}

/// 変換の左側にあるもの。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Context {
    /// 直前の語の品詞 (0 = 文頭)。
    pub rid: u16,
    /// 直前が英字で終わっているか。
    pub english: bool,
    /// 直前の、漢字やカタカナを含む語の番号 (0 = 無い)。
    pub last: u32,
    /// 直前の語が、母音の前の n 1 つを ん と読んだ語 (heimenor の 平面)。次は英単語でなければならない。
    pub open_n: bool,
    /// 直前が、3 文字以上の英単語 (空白が続けば spaced にする)。no や a を英単語と読んで、次の語を安くしないため。
    pub word: bool,
    /// 直前が、3 文字以上の英単語と空白 (etale site の site の前)。次の 4 文字以上の英単語を安くする。
    pub spaced: bool,
    /// すぐ左の字。かな 1 文字だけを打つときに見る (lone.rs)。探索の途中では使わない。
    pub edge: Edge,
}

/// 変換の結果の 1 語。
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// 打鍵の列の中の範囲。
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub kind: Kind,
    pub lid: u16,
    pub rid: u16,
    /// 語の番号 (辞書に無ければ 0)。
    pub id: u32,
}

/// 手で選んだ範囲。この範囲はこの表記に決めて、残りだけを計算する。
pub type Fixed = Word;

/// 変換の頼み。打鍵と、その周りで決まっていること。
#[derive(Clone, Copy)]
pub struct Request<'a> {
    pub keys: &'a [u8],
    /// 左側の文 (前に確定したもの)。
    pub context: Context,
    /// 手で選んだ範囲。始まりの順に並べる。
    pub fixed: &'a [Fixed],
    /// 打ち終えているか。最後の n を ん と読み、打ちかけのローマ字を残さない。
    pub fin: bool,
    /// 見えている語のうち、なるべく変えないもの。はっきり良い道が出たときだけ変える。
    pub keep: &'a [Word],
    /// 英字に読む道をできるだけ避ける (Shift+Space で、全体を日本語として読み直すとき)。
    pub japanese_only: bool,
}

impl<'a> Request<'a> {
    /// 打ち終えた打鍵だけの頼み。ほかは、左側の文なし・選んだ範囲なし。
    pub fn new(keys: &'a [u8]) -> Request<'a> {
        Request { keys, context: Context::default(), fixed: &[], fin: true, keep: &[], japanese_only: false }
    }
}

/// 変換のモード。辞書 (data/base.dict と data/daily.dict) と、数学だけの規則 (math.rs) を使うかが違う。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Math,
    Daily,
}

impl Mode {
    pub fn other(self) -> Mode {
        match self {
            Mode::Math => Mode::Daily,
            Mode::Daily => Mode::Math,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Math => "数学",
            Mode::Daily => "日常",
        }
    }
}

/// 次の語を決めたときの、語の組。同じ組が両方の辞書にあることは無い (足す辞書には、本体に無い組だけを入れる)。
#[derive(Clone, Copy, Default)]
pub(crate) struct Pairs<'a>([&'a [Pair]; 2]);

impl Pairs<'_> {
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|p| p.is_empty())
    }

    /// 前の語が prev のときに安くする分。
    #[inline]
    pub fn bonus(&self, prev: u32) -> i32 {
        self.0.iter().filter(|p| !p.is_empty()).map(|p| bonus(p, prev)).sum()
    }
}

pub struct Engine {
    pub dict: Dict,
    /// 足す辞書 (Wikipedia から数えた語・組・句 data/wiki.dict)。dict といっしょに作ったもの (Dict::stamp が同じ)。無くてもよい。
    pub extra: Option<Dict>,
    pub user: UserDict,
    pub weights: Weights,
    /// 半角のまま入れる記号。ほかの記号は全角にする。
    pub half_width: String,
    pub habits: Habits,
    /// 打っている間は、ひらがなで見せる語 (言う → いう)。
    pub kana_first: KanaFirst,
    /// 数学のモードだけの規則 (TeX・式の文字・修飾付きの語)。日常のモードでは None。
    pub math: Option<Math>,
    pub(crate) letters: Letters,
}

impl Engine {
    pub fn new(dict: Dict) -> Engine {
        let english = dict.trie(Lang::English);
        let letters = Letters::new(english.entries.iter().map(|e| dict.text(e)));
        Engine { letters, dict, extra: None, user: UserDict::default(), weights: Weights::default(), half_width: String::new(), habits: Habits::default(), kana_first: KanaFirst::default(), math: Some(Math::default()) }
    }

    /// この語が次に来ると安くなる組。本体の辞書のものと、足す辞書のもの。
    pub(crate) fn pairs(&self, next: u32) -> Pairs<'_> {
        if next == 0 || !self.weights.pairs {
            return Pairs::default();
        }
        Pairs([self.dict.pairs(next), self.extra.as_ref().map_or(&[], |d| d.pairs(next))])
    }

    pub fn mode(&self) -> Mode {
        if self.math.is_some() { Mode::Math } else { Mode::Daily }
    }

    /// 変換する。fin は打ち終えているか (最後の n を ん と読むか、打ちかけを残すか)。fixed は始まりの順に並べておく。
    pub fn decode(&self, keys: &[u8], context: Context, fixed: &[Fixed], fin: bool) -> Vec<Word> {
        self.search(&Request { context, fixed, fin, ..Request::new(keys) })
    }

    /// 打っている途中の変換。shown は 1 打鍵前の見え方で、最後の文節より前は、はっきり良い道が出たときだけ変える。
    pub fn live(&self, keys: &[u8], context: Context, fixed: &[Fixed], shown: &[Word], fin: bool) -> Vec<Word> {
        self.search(&Request { context, fixed, fin, keep: self.settled(shown), ..Request::new(keys) })
    }

    /// 見えているもののうち、なるべく変えない部分 (最後の文節より前)。Request::keep に渡す。
    pub fn settled<'a>(&self, shown: &'a [Word]) -> &'a [Word] {
        let clauses = self.clauses(shown);
        &shown[..clauses.len().checked_sub(self.weights.loose + 1).map_or(0, |i| clauses[i].words.end)]
    }
}
