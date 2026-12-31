//! 画面からの編集。変える値だけを書き換え、コメントと並びを残す。

use toml_edit::{DocumentMut, Item, Value};

/// `path`(例 `["members", "G1", "section"]`)の値を `value`(TOML の書き方)に置き換える。
/// 今ある項目だけを変えられる。配列の中の1つは、`["surfaces", "R1", "dead_load", "0"]` のように順番で指す。
pub fn set_value(text: &str, path: &[&str], value: &str) -> Result<String, String> {
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("TOML として読めません: {e}"))?;
    let new: Value = value.parse().map_err(|_| format!("値 {value} を読めません"))?;
    let missing = || format!("{} がありません", path.join("."));
    let mut item: &mut Item = doc.as_item_mut();
    let mut index = None;
    for key in path {
        if item.is_array() && index.is_none() {
            index = Some(key.parse::<usize>().map_err(|_| missing())?);
        } else {
            item = item.as_table_like_mut().and_then(|t| t.get_mut(key)).ok_or_else(missing)?;
        }
    }
    let old = match index {
        Some(i) => item.as_array_mut().and_then(|a| a.get_mut(i)).ok_or_else(missing)?,
        None => item.as_value_mut().ok_or_else(|| format!("{} は値ではありません", path.join(".")))?,
    };
    let decor = old.decor().clone();
    *old = new;
    *old.decor_mut() = decor;
    Ok(doc.to_string())
}

/// 既にある表 `path` の終わりに、まだない項目 `key` を書き足す。
pub fn add_value(text: &str, path: &[&str], key: &str, value: &str) -> Result<String, String> {
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("TOML として読めません: {e}"))?;
    let new: Value = value.parse().map_err(|_| format!("値 {value} を読めません"))?;
    let mut item: &mut Item = doc.as_item_mut();
    for name in path {
        item = item
            .as_table_like_mut()
            .and_then(|t| t.get_mut(name))
            .ok_or_else(|| format!("{} がありません", path.join(".")))?;
    }
    let table = item.as_table_like_mut().ok_or_else(|| format!("{} は表ではありません", path.join(".")))?;
    if table.contains_key(key) {
        return Err(format!("{key} は、もう書かれています"));
    }
    table.insert(key, Item::Value(new));
    Ok(doc.to_string())
}

/// 項目 `path` を、その行のコメントごと消す。省ける項目を、書かれていない状態に戻すときに使う。
pub fn remove_value(text: &str, path: &[&str]) -> Result<String, String> {
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("TOML として読めません: {e}"))?;
    let missing = || format!("{} がありません", path.join("."));
    let (key, parents) = path.split_last().ok_or_else(missing)?;
    let mut item: &mut Item = doc.as_item_mut();
    for name in parents {
        item = item.as_table_like_mut().and_then(|t| t.get_mut(name)).ok_or_else(missing)?;
    }
    item.as_table_like_mut().and_then(|t| t.remove(key)).ok_or_else(missing)?;
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_comments_and_layout() {
        let text = "# 梁\n[members]\nG1 = { role = \"胴差\",  section = \"120x240\" } # 要確認\n";
        let out = set_value(text, &["members", "G1", "section"], "\"120x270\"").unwrap();
        assert_eq!(out, text.replace("240", "270"));
    }

    #[test]
    fn changes_one_of_a_list() {
        let text = "R1 = { dead_load = [\"屋根\",  \"太陽光\"] }\n";
        let path = ["R1", "dead_load", "1"];
        assert_eq!(set_value(text, &path, "\"断熱\"").unwrap(), text.replace("太陽光", "断熱"));
        for wrong in ["2", "x"] {
            assert!(set_value(text, &["R1", "dead_load", wrong], "\"断熱\"").is_err());
        }
        assert!(set_value(text, &["R1", "dead_load", "1", "0"], "\"断熱\"").is_err());
    }

    #[test]
    fn adds_a_key_to_the_end_of_a_table() {
        let text = "[a]\nb = 1 # 注\n\n# 次の表\n[c]\nd = 2\n";
        assert_eq!(add_value(text, &["a"], "e", "3").unwrap(), text.replace("注\n", "注\ne = 3\n"));
        assert!(add_value("a = { b = 1 }\n", &["a"], "e", "3").unwrap().contains("e = 3"));
        for (path, key, value) in [("a", "b", "3"), ("x", "e", "3"), ("a", "e", "3\nf = 4")] {
            assert!(add_value(text, &[path], key, value).is_err(), "{path} {key} {value}");
        }
        assert!(add_value("a = 1\n", &["a"], "e", "3").is_err() && add_value("a =", &[], "e", "3").is_err());
    }

    #[test]
    fn removes_a_key_and_leaves_the_rest() {
        let text = "[a]\nb = 1 # 注\ne = 3 # 消す\n\n# 次の表\n[c]\nd = 2\n";
        assert_eq!(remove_value(text, &["a", "e"]).unwrap(), text.replace("e = 3 # 消す\n", ""));
        for path in [&["a", "x"][..], &["x", "e"], &["a", "b", "e"], &[]] {
            assert!(remove_value(text, path).is_err(), "{path:?}");
        }
        assert!(remove_value("a =", &["a"]).is_err());
    }

    #[test]
    fn refuses_missing_key_and_bad_value() {
        assert!(set_value("a = 1\n", &["b"], "1").is_err());
        assert!(set_value("a = 1\n", &["a"], "1\nb = 2").is_err());
        assert!(set_value("[a]\nb = 1\n", &["a"], "1").is_err());
    }
}
