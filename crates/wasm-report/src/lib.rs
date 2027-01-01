//! ブラウザから呼ぶ計算書PDF。フォントを含んで大きいため、計算部とは別のファイルにする。

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn pdf(files_json: &str) -> Result<Vec<u8>, String> {
    let files = serde_json::from_str(files_json).map_err(|e| e.to_string())?;
    bd_report::pdf(&files).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_a_pdf_or_the_reason() {
        let text = include_str!("../../../examples/sample-2x2/project.toml");
        let input = |text: &str| {
            serde_json::json!({ "entry": "project.toml", "texts": { "project.toml": text } }).to_string()
        };
        assert!(pdf(&input(text)).unwrap().starts_with(b"%PDF-"));
        // 画面がそのまま表示する文
        let reason = pdf(&input(&text.replace("scale = \"auto\"", "scale = \"1/20\""))).unwrap_err();
        assert!(reason.contains("1/20"), "{reason}");
        assert!(pdf("[").is_err());
    }
}
