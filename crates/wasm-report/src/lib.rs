//! ブラウザから呼ぶ計算書PDF。フォントを含んで大きいため、計算部とは別のファイルにする。

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn pdf(files_json: &str) -> Result<Vec<u8>, String> {
    let files = serde_json::from_str(files_json).map_err(|e| e.to_string())?;
    bd_report::pdf(&files).map_err(|e| e.to_string())
}
