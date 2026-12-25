//! 画面からの編集。変える値だけを書き換え、コメントと並びを残す。

use toml_edit::{DocumentMut, Item, Value};

/// `path`(例 `["members", "G1", "size"]`)の値を `value`(TOML の書き方)に置き換える。
/// 今ある項目だけを変えられる。
pub fn set_value(text: &str, path: &[&str], value: &str) -> Result<String, String> {
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("TOML として読めません: {e}"))?;
    let new: Value = value.parse().map_err(|_| format!("値 {value} を読めません"))?;
    let mut item: &mut Item = doc.as_item_mut();
    for key in path {
        item = item
            .as_table_like_mut()
            .and_then(|t| t.get_mut(key))
            .ok_or_else(|| format!("{} がありません", path.join(".")))?;
    }
    let Some(old) = item.as_value_mut() else {
        return Err(format!("{} は値ではありません", path.join(".")));
    };
    let decor = old.decor().clone();
    *old = new;
    *old.decor_mut() = decor;
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_comments_and_layout() {
        let text = "# 梁\n[members]\nG1 = { role = \"胴差\",  size = [120, 240] } # 要確認\n";
        let out = set_value(text, &["members", "G1", "size"], "[120, 270]").unwrap();
        assert_eq!(out, text.replace("240", "270"));
    }

    #[test]
    fn refuses_missing_key_and_bad_value() {
        assert!(set_value("a = 1\n", &["b"], "1").is_err());
        assert!(set_value("a = 1\n", &["a"], "1\nb = 2").is_err());
        assert!(set_value("[a]\nb = 1\n", &["a"], "1").is_err());
    }
}
