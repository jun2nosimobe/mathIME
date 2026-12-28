//! mathIME の変換の中心。OS・時刻・ファイルの場所には触らない (辞書の中身はバイト列で受け取る)。
//!
//! 打鍵の列の上に、日本語の語・英単語・TeX・記号をすべて並べ、合計コストが最小の道を 1 回の探索で選ぶ
//! (docs/DESIGN.md の 2 章)。
//!
//! # 変換の流れ
//!
//! 1 打鍵ごとに session.rs が呼び、上から順に進む。
//!
//! | 段階 | ファイル | 主な関数 | すること |
//! | --- | --- | --- | --- |
//! | 読む | romaji.rs | `steps` | 打鍵をかなに読む。読み方が 2 通りある所は両方返す |
//! | 語を並べる | words.rs | `Engine::arcs` | 各位置から始まる語を、日本語 (dict.rs・user.rs)・英語・TeX・数字・記号の区別なく並べる |
//! | つなぐ | link.rs | `Engine::step`・`Step::join` | 語を前の道につなぐコスト (語・品詞のつながり・規則・語の組) |
//! | 探す | decode.rs | `Engine::search` | いちばん安い道を選ぶ。頼み (`Request`、engine.rs) に打鍵と周りで決まっていることをまとめて渡す |
//! | 文節に分ける | clause.rs | `Engine::clauses` | 語の並びを文節にまとめる |
//! | 候補を出す | clause.rs | `Engine::candidates` | 文節の範囲を読み直して、候補を安い順に並べる |
//! | 見せる | kana_first.rs | `Engine::kana_first` | 打っている間だけ、漢字でもひらがなでも書く語をひらがなで見せる |
//! | 予測する | predict.rs (Tab)・foresee.rs (打っている間)・typed.rs (共通) | `Engine::predict`・`Engine::foresee` | 途中まで打った語で始まる、長い語を出す |
//! | 入力の状態 | session.rs・session/predicting.rs (予測) | `Session::press` | キーを受け取り、上を呼び、アプリに見せるものを返す |
//!
//! 係数はすべて weights.rs、隣の打鍵を見る規則は near.rs、品詞の番号は pos.rs に置く。
//! 数学のモードだけの規則 (TeX・式の文字・修飾付きの語) は math.rs にまとめ、日常のモードでは使わない (`Engine::math` が None)。
//! コストの内訳の表示 (explain.rs) も、つなぐコストは link.rs で決めるので、変換と食い違わない。

pub mod accents;
pub mod clause;
mod decode;
pub mod dict;
pub mod engine;
pub mod explain;
pub mod foresee;
pub mod kana;
mod kana_first;
mod left;
pub mod letters;
pub mod link;
mod lone;
pub mod math;
pub mod names;
mod near;
pub mod pos;
mod predict;
pub mod romaji;
pub mod session;
pub mod spell;
pub mod symbols;
mod tex;
mod typed;
pub mod user;
pub mod weights;
pub mod words;

pub use accents::Accents;
pub use clause::{Candidate, Clause};
pub use engine::{Context, Engine, Fixed, Kind, Mode, Request, Word};
pub use dict::{Dict, DictSource};
pub use explain::Part;
pub use foresee::Foresight;
pub use kana_first::KanaFirst;
pub use link::Cost;
pub use math::Math;
pub use names::Names;
pub use romaji::Habits;
pub use session::{Key, Output, Piece, Preview, Session};
pub use user::UserDict;
pub use weights::{MathWeights, Weights};
pub use words::Note;
