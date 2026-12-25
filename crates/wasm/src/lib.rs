//! ブラウザから呼ぶ計算部。受け渡しは JSON の文字列で行う。

use bd_api::{Files, Timestamp};
use wasm_bindgen::prelude::*;

fn files(json: &str) -> Result<Files, String> {
    serde_json::from_str(json).map_err(|e| e.to_string())
}

/// 入力(ファイル名 → 本文)を調べて計算する
#[wasm_bindgen]
pub fn analyze(files_json: &str) -> Result<String, String> {
    serde_json::to_string(&bd_api::analyze(&files(files_json)?)).map_err(|e| e.to_string())
}

/// 値を1つ書き換えた本文を返す。`path` は JSON の文字列の配列、`value` は TOML の書き方
#[wasm_bindgen]
pub fn set_value(text: &str, path_json: &str, value: &str) -> Result<String, String> {
    let path: Vec<String> = serde_json::from_str(path_json).map_err(|e| e.to_string())?;
    bd_api::set_value(text, &path.iter().map(String::as_str).collect::<Vec<_>>(), value)
}

#[wasm_bindgen]
pub fn ifc(files_json: &str, unix_seconds: f64) -> Result<String, String> {
    let now = Timestamp { unix_seconds: unix_seconds as i64 };
    bd_api::ifc(&files(files_json)?, now)
        .map_err(|e| serde_json::to_string(&e).unwrap_or_else(|e| e.to_string()))
}
