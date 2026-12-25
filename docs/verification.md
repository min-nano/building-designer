# 検証の方法と結果

## 計算

[scripts/hand_calc.py](../scripts/hand_calc.py) は、Rust とは別に書いた検算です。その値を [crates/api/tests/calc.rs](../crates/api/tests/calc.rs) の期待値にしています。

| 建物 | 1階 地震力 cm | 2階 地震力 cm |
|---|---|---|
| 見本(1階・2階とも 3.64 m × 3.64 m) | 605.696 | 312.965 |
| 1階 10 m × 8 m、2階 6 m × 8 m | 2768.980 | 1196.687 |

存在壁量と、通りごとの集計は手計算です。見本の1階X方向は 91 × 2.5 × 3 + 91 × (2.5 + 2.0) = 1092.0 cm です。

検算は同じ資料から式を起こしているため、**式そのものの誤りは見つけられません**。公的な計算例や、ほかの計算プログラムの結果との照合は、まだ行っていません。

## IFC

[scripts/check_ifc.py](../scripts/check_ifc.py) が、IFC2x3 のスキーマと規則(IfcOpenShell)、部材の位置を確かめます。作図ソフトの実機での読み込みは、まだ確かめていません。

## 画面

[web/test/e2e.mjs](../web/test/e2e.mjs) が、Chromium で、計算結果の表示、3Dでの部材の選択と寸法の変更、誤りの表示、IFC と PDF の書き出し、スマートフォンの幅での表示を確かめます。Safari と、実機のタッチ操作は確かめていません。

## テストカバレッジ

CI が Rust のテスト(`cargo test` と同じ範囲)のカバレッジを測り、[Codecov](https://codecov.io/gh/min-nano/building-designer) へ送ります。数値は参考で、下がっても PR は止めません。画面のコード(TypeScript)と、ブラウザで動かしたときの wasm は測っていません。

手元では、[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) を入れて次で測れます。

```sh
rustup component add llvm-tools-preview
cargo llvm-cov --workspace
```
