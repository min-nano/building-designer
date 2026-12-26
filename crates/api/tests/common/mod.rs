use bd_api::Files;

pub fn read(example: &str) -> Files {
    let dir = format!("{}/../../examples/{example}", env!("CARGO_MANIFEST_DIR"));
    bd_api::load(|n| std::fs::read_to_string(format!("{dir}/{n}")).map(Some)).unwrap()
}

/// モジュールに分けた見本。書き換える場所をファイルで選べるので、ほとんどのテストがこちらを使う。
pub fn sample() -> Files {
    read("sample-2x2-modules")
}

/// 見本の1か所を書き換える。元の文字が1か所だけにあることを確かめる。
#[allow(dead_code)] // 使わないテストもある
pub fn edited(file: &str, from: &str, to: &str) -> Files {
    let mut f = sample();
    let text = f.get_mut(file).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{from}");
    *text = text.replace(from, to);
    f
}
