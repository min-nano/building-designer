use serde::Serialize;

/// 計算の根拠。確かめられていない点を必ず付ける
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Source {
    /// 法令・告示・資料の名前と条項
    pub title: &'static str,
    /// 確かめた日
    pub checked_on: &'static str,
    /// 確かめられていない点。空でも、確かめた資料の範囲は docs/sources.md による
    pub unverified: &'static str,
}
