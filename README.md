# みんなの建築設計

木造建築物の構造計算を、テキストの入力から計算書PDFとIFCまで行うプログラムです。開発の初期段階にあります。

> [!WARNING]
> 今あるのは、木造軸組構法2階建てと3階建ての**壁量計算、壁の配置の検討(四分割法)、基礎の仕様の確認(3階建てはべた基礎だけ)と、2階建ての柱の小径の検討、N値計算法による柱頭・柱脚の接合部の検討だけ**です。筋かい端部の接合部、基礎の強さ、横架材は計算しません。認定や評定を受けたプログラムではありません。根拠の告示は、最新の改正までは照合できていません([docs/sources.md](docs/sources.md))。実際の設計や申請には、まだ使わないでください。

## できること

- TOML のテキストで建物を入力する。1つのファイルにも、モジュールに分けても書ける。誤りはファイル名と行番号で知らせる
- 必要壁量と存在壁量を計算し、式・代入・結果・根拠を残す。重さの集計は、実荷重か、公開されている表計算ツールと同じ長方形の仮定かを選べる
- 壁の配置を四分割法で確かめる。階と方向ごとに、側端部分の壁量充足率と壁率比を求める
- 柱の小径を、告示の算定式か、公開されている表計算ツールと同じ座屈の理論式で、柱ごとに確かめる。柱が負担する床面積も、柱ごとに求める
- 基礎の種類(べた基礎、布基礎)を選び、告示の仕様に合う寸法と鉄筋を、表と断面図で示す
- 計算書を PDF で書き出す。床面積の算定範囲、耐力壁の配置、四分割法の側端部分を図で示す
- 作図用に IFC2x3 (Coordination View 2.0) を書き出す
- ブラウザで、入力の編集と保存(分けた入力は ZIP)、3D表示、判定の確認、書き出しをする

計算はすべて Rust で書き、コマンドラインとブラウザ(wasm)で同じものを使います。

## 使う

Rust が必要です。版は `rust-toolchain.toml` で決めていて、rustup が自動で入れます。

```sh
cargo run --release -p bd-cli -- calc examples/sample-2x2
cargo run --release -p bd-cli -- export pdf examples/sample-2x2 -o keisansho.pdf
cargo run --release -p bd-cli -- export ifc examples/sample-2x2 -o model.ifc
```

物件は、入力のファイル(名前は自由)か、それを置いたフォルダで指定します。`check` と `calc` は `--json` を付けると結果を JSON で出します。終了コードは、0 が成功、1 が計算はできたが NG、2 が入力の誤りか対応範囲外です。

ブラウザの画面は次で開けます。Node.js(22 以降)と、[wasm-bindgen](https://github.com/wasm-bindgen/wasm-bindgen/releases) のコマンド(版は `Cargo.toml` と同じもの)が必要です。

```sh
cd web && npm install && npm run wasm && npm start
```

入力した内容は、開いているブラウザの中だけに保存されます。どこにも送りません。

## 文書

- [入力の書き方](docs/input-format.md)
- [計算の根拠と、確認の状態](docs/sources.md)
- [検証の方法と結果](docs/verification.md)
- [コードの構成](docs/architecture.md)
- [PR の自動レビュー](docs/review.md)
- [ブラウザ版の配信](docs/deploy.md)
- [開発の決まり](AGENTS.md)

## ライセンス

[Apache License 2.0](LICENSE)。同梱のフォントは SIL Open Font License 1.1 です([NOTICE](NOTICE))。
