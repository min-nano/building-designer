# 検証の方法と結果

## 計算

[scripts/hand_calc.py](../scripts/hand_calc.py) は、Rust とは別に書いた検算です。その値を [crates/api/tests/calc.rs](../crates/api/tests/calc.rs) 、[crates/api/tests/floors.rs](../crates/api/tests/floors.rs)、[crates/api/tests/layers.rs](../crates/api/tests/layers.rs)、[crates/api/tests/roof.rs](../crates/api/tests/roof.rs) の期待値にしています。

| 建物 | 1階 地震力 cm | 2階 地震力 cm |
|---|---|---|
| 見本(1階・2階とも 3.64 m × 3.64 m) | 740.092 | 377.759 |
| 1階 10 m × 8 m、2階 6 m × 8 m(残りは下屋) | 2465.871 | 1117.530 |
| 見本の2階の東半分だけ、床の自重を 1.10、積載を 2.10 kN/m² にする | 874.616 | 392.725 |
| 見本の小屋の層の東半分に、自重 1.10、積載 2.10 kN/m² の床を加える | 956.412 | 614.972 |
| 見本の2階の東半分を、自重 1.10、積載 2.10 kN/m² の屋上にする | 796.825 | 263.327 |
| 見本の2階から東へ 0.91 m 張り出す、自重 1.10、積載 2.10 kN/m² のバルコニー | 848.252 | 389.971 |
| 見本の2階に 1.82 m × 1.82 m の吹抜け | 692.676 | 368.622 |
| 同じ吹抜けで、長方形と仮定する集計 | 476.986 | 268.304 |
| 見本の真ん中に、1階から空まで抜ける 1.82 m × 1.82 m の中庭 | 850.062 | 416.702 |
| 見本の2階の床の半分を 300 mm 下げ、平均を代表の高さとする(階高は1階 2.65 m、2階 2.85 m) | 748.011 | 386.686 |
| 見本の半分を 1400 mm 上げたスキップフロア(階高は、低い側を代表の高さとして1階 2.8 m、2階 4.078 m。建物の高さ 8.6 m) | 885.595 | 480.557 |

存在壁量と、通りごとの集計は手計算です。見本の1階X方向は 91 × 2.5 × 3 + 91 × (2.5 + 2.0) = 1092.0 cm です。

検算は同じ資料から式を起こしているため、**式そのものの誤りは見つけられません**。公的な計算例や、ほかの計算プログラムの結果との照合は、まだ行っていません。

長方形と仮定する集計は、実物の表計算ツール(在来軸組工法用 ver1.2、2階建て)と照合しました。屋根・外壁・太陽光・断熱材の重さ、床面積、階高、Co を変えた 60 通りをツールに入れ、LibreOffice で計算し直した結果を [crates/wood/tests/spreadsheet.csv](../crates/wood/tests/spreadsheet.csv) に置いています。床面積あたりの必要壁量はすべて同じで、各階が負担する重さの差は、1階の床面積あたり 10⁻⁹ kN/m² 未満です。60 通りには、2階の床面積が1階より大きい場合も含みます。吹抜けのある建物の集計はツールにないので、照合していません。

## IFC

[scripts/check_ifc.py](../scripts/check_ifc.py) が、IFC2x3 のスキーマと規則(IfcOpenShell)、部材の位置を確かめます。作図ソフトの実機での読み込みは、まだ確かめていません。

## 画面

[web/test/e2e.mjs](../web/test/e2e.mjs) が、Chromium で、計算結果の表示、3Dでの部材の選択と寸法の変更、誤りの表示、IFC と PDF の書き出し、スマートフォンの幅での表示を確かめます。3Dの操作(マウス、ホイール、キー、タッチ)と、書き出しの失敗、3Dや保存を使えない環境での動きも、ブラウザで作ったイベントで確かめます。Safari と、実機のタッチ操作は確かめていません。

## テストカバレッジ

CI が Rust のテスト(`cargo test` と同じ範囲)と、画面(TypeScript)のブラウザのテストのカバレッジを測り、1つにまとめて [Coveralls](https://coveralls.io/github/min-nano/building-designer) へ送ります。数値は参考で、下がっても PR は止めません。表は、CI の実行結果でも見られます(Rust は実行結果のページ、画面は `web` の記録)。

次のものは測っていません。

- `web/src/report-worker.ts`。画面とは別の処理(Web Worker)で動くためです。テストでは動かしていますが、数値には入りません
- ブラウザで動かしたときの wasm

手元では、次で測れます。Rust には [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) が要ります。画面は、先に `npm run wasm` と Playwright の用意が要ります。

```sh
rustup component add llvm-tools-preview
cargo llvm-cov --workspace
cd web && COVERAGE=1 npm run build && COVERAGE=1 node test/e2e.mjs
```
