use bd_api::Files;

pub fn sample() -> Files {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sample-2x2");
    bd_api::FILE_NAMES
        .iter()
        .map(|n| (n.to_string(), std::fs::read_to_string(format!("{dir}/{n}")).unwrap()))
        .collect()
}

/// 見本の1か所を書き換える。元の文字が1か所だけにあることを確かめる。
pub fn edited(file: &str, from: &str, to: &str) -> Files {
    let mut f = sample();
    let text = f.get_mut(file).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{from}");
    *text = text.replace(from, to);
    f
}
