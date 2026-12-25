//! DLL と mathime.exe のやり取り。名前付きパイプの上を、長さ (4 バイト) + JSON で 1 往復ずつ。
//! 古い DLL と新しい exe でも動くように、知らない項目は無視し、足りない項目は既定の値にする。

use serde::{Deserialize, Serialize};
use std::io::{Error, ErrorKind, Read, Result, Write};

pub const VERSION: u32 = 1;
/// 1 通の長さの上限。壊れた相手に、大きなメモリを取らされないように。
const MAX: usize = 1 << 20;

/// パイプの名前。同じ PC に別の人がログインしていても混ざらないように、セッションの番号を付ける。
pub fn pipe_name(session: u32) -> String {
    format!(r"\\.\pipe\mathime-{session}")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// つないだ直後の挨拶。返事で、受け取るキーを知る。
    Hello,
    /// キー。文字のキーは "a"、ほかは "Space" "Shift+無変換" のような名前。働きは exe が決める。
    Key(String),
    /// 見えているとおりに確定する。この後、DLL はキーをアプリに渡す。
    Finish,
    /// 打ちかけと、左側の文を忘れる。
    Reset,
    /// 打ち始める前の、カーソルの前の文 (数十文字まで)。左側の文のつながりを見積もるのに使う。覚えておかない。
    Before(String),
    /// 下線付きの文字の画面上の位置。候補の窓を出すのに使う。
    Caret(Rect),
    /// 数学と日常のモードを替える。打っている途中なら、DLL が先に Finish を送る。
    Mode,
    /// 知らない知らせ (exe より新しい DLL から)。つないだまま、無視する。
    Unknown,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub version: u32,
    #[serde(deserialize_with = "known")]
    pub event: Event,
}

fn known<'a, D: serde::Deserializer<'a>>(from: D) -> std::result::Result<Event, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or(Event::Unknown))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Piece {
    pub text: String,
    pub focus: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reply {
    pub handled: bool,
    pub commit: String,
    pub preedit: Vec<Piece>,
    /// 候補の窓を出しているか。出していれば、DLL は位置を知らせる。
    pub candidates: bool,
    /// 受け取るキーが前と変わったとき。
    pub keys: Option<Keys>,
    /// 今のモードが日常か。古い exe からは None。
    pub daily: Option<bool>,
}

/// DLL が受け取るキーの名前。文字のキーは、書いていなくても受け取る。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub toggle: Vec<String>,
    pub on: Vec<String>,
    pub off: Vec<String>,
    /// 数学と日常のモードを替える。
    pub mode: Vec<String>,
    /// 打っている間に受け取るもの。
    pub composing: Vec<String>,
    /// 打っていないときにも受け取るもの。
    pub idle: Vec<String>,
}

impl Default for Keys {
    /// exe とつながるまでに使う。
    fn default() -> Keys {
        let one = |name: &str| vec![name.to_string()];
        Keys { toggle: one("半角/全角"), on: one("ImeOn"), off: one("ImeOff"), mode: Vec::new(), composing: Vec::new(), idle: Vec::new() }
    }
}

pub fn pack<T: Serialize>(message: &T) -> Vec<u8> {
    let body = serde_json::to_vec(message).unwrap_or_default();
    [&(body.len() as u32).to_le_bytes()[..], &body].concat()
}

pub fn write<T: Serialize>(to: &mut impl Write, message: &T) -> Result<()> {
    to.write_all(&pack(message))?;
    to.flush()
}

pub fn read<T: for<'a> Deserialize<'a>>(from: &mut impl Read) -> Result<T> {
    let mut len = [0; 4];
    from.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX {
        return Err(Error::new(ErrorKind::InvalidData, "長すぎる"));
    }
    let mut body = vec![0; len];
    from.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_trip() {
        let request = Request { version: VERSION, event: Event::Key("a".into()) };
        assert_eq!(read::<Request>(&mut pack(&request).as_slice()).unwrap(), request);
        // 新しい DLL からの、知らない知らせ
        for body in [r#"{"event":"Later"}"#, r#"{"event":{"Later":{"x":1}}}"#] {
            let bytes = [&(body.len() as u32).to_le_bytes()[..], body.as_bytes()].concat();
            assert_eq!(read::<Request>(&mut bytes.as_slice()).unwrap().event, Event::Unknown);
        }
        // 足りない項目と、知らない項目
        let body = br#"{"commit":"x","later":1}"#;
        let bytes = [&(body.len() as u32).to_le_bytes()[..], body].concat();
        assert_eq!(read::<Reply>(&mut bytes.as_slice()).unwrap(), Reply { commit: "x".into(), ..Reply::default() });
        assert!(read::<Reply>(&mut [255u8; 8].as_slice()).is_err());
    }
}
