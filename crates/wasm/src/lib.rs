//! ブラウザから呼ぶ計算部。受け渡しは JSON の文字列で行う。

use bd_api::{Files, Timestamp};
use wasm_bindgen::prelude::*;

fn files(json: &str) -> Result<Files, String> {
    serde_json::from_str(json).map_err(|e| e.to_string())
}

/// 物件のファイル(最初に読むファイル)か
#[wasm_bindgen]
pub fn is_entry(text: &str) -> bool {
    bd_api::is_entry(text)
}

/// 入力(最初に読むファイルの名前と、ファイル名 → 本文)を調べて計算する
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

/// 既にある表 `path` の終わりに、まだない項目を書き足した本文を返す
#[wasm_bindgen]
pub fn add_value(text: &str, path_json: &str, key: &str, value: &str) -> Result<String, String> {
    let path: Vec<String> = serde_json::from_str(path_json).map_err(|e| e.to_string())?;
    bd_api::add_value(text, &path.iter().map(String::as_str).collect::<Vec<_>>(), key, value)
}

/// 項目を1つ消した本文を返す
#[wasm_bindgen]
pub fn remove_value(text: &str, path_json: &str) -> Result<String, String> {
    let path: Vec<String> = serde_json::from_str(path_json).map_err(|e| e.to_string())?;
    bd_api::remove_value(text, &path.iter().map(String::as_str).collect::<Vec<_>>())
}

#[wasm_bindgen]
pub fn ifc(files_json: &str, unix_seconds: f64) -> Result<String, String> {
    let now = Timestamp { unix_seconds: unix_seconds as i64 };
    bd_api::ifc(&files(files_json)?, now)
        .map_err(|e| serde_json::to_string(&e).unwrap_or_else(|e| e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../../examples/sample-2x2/project.toml");

    fn input(text: &str) -> String {
        serde_json::json!({ "entry": "見本.toml", "texts": { "見本.toml": text } }).to_string()
    }

    fn json(s: &str) -> serde_json::Value {
        serde_json::from_str(s).unwrap()
    }

    #[test]
    fn passes_values_as_json() {
        assert!(is_entry(SAMPLE) && !is_entry("[walls]"));
        let a = json(&analyze(&input(SAMPLE)).unwrap());
        assert_eq!(a["wall_quantity"]["ok"], true);
        let edited = set_value(SAMPLE, r#"["members", "C9", "section"]"#, "\"120x180\"").unwrap();
        assert!(
            edited.contains(r#"to = ["X1", "Y3", "2F梁"], section = "120x180", material = "すぎ無等級" }"#)
        );
        assert!(ifc(&input(SAMPLE), 0.0).unwrap().starts_with("ISO-10303-21;"));
    }

    #[test]
    fn failures_come_back_as_errors() {
        // 入力の誤りは、結果の中で知らせる
        assert!(json(&analyze(&input("format = 1")).unwrap())["wall_quantity"].is_null());
        assert!(analyze("[").is_err() && ifc("[", 0.0).is_err());
        assert!(set_value(SAMPLE, "[", "1").is_err());
        assert!(add_value(SAMPLE, "[", "frost_depth", "1").is_err());
        let added = add_value(SAMPLE, r#"["foundation"]"#, "frost_depth", "450").unwrap();
        assert!(added.contains("\nfrost_depth = 450\n"));
        assert_eq!(remove_value(&added, r#"["foundation", "frost_depth"]"#).unwrap(), SAMPLE);
        assert!(remove_value(SAMPLE, "[").is_err());
        assert!(set_value(SAMPLE, r#"["members", "ない"]"#, "1").is_err());
        assert!(ifc(&input("format = 1"), 0.0).is_err());
    }
}
