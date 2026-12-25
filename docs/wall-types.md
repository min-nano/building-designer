# 壁の種類の足し方

壁の種類は、`crates/walls` に1つずつファイルで書くプラグインです。面材や筋かいも同じ仕組みで作ってあり、本体に特別な扱いはありません。

本体は入力の `type` の名前で種類を探し、次の答えだけを使います。取り決めは [crates/model/src/wall.rs](../crates/model/src/wall.rs) の `WallElement` です。

| 関数 | 答えること | 使う所 |
|---|---|---|
| `name` | 計算書に書く名前 | 計算書、画面、IFC |
| `multiplier` | 倍率 | 壁量 |
| `source` | 倍率の根拠 | 計算書 |
| `reduction` | 配置による低減と、その理由・根拠 | 壁量、計算書 |
| `layer` | 占める場所(面、筋かい、軸組の中) | 重なりの検査 |
| `needs_foot` | 配置に `foot` がいるか | 入力の検査 |
| `combines_by_notification` | 告示の併用の決まりで重ねてよいか | 重なりの検査 |
| `symbol` | 平面図に描く形。`Paper` で実際の寸法を紙の上の長さに直す | 計算書 |
| `solids` | 立体 | 3D、IFC |

## 手順

1. [crates/walls/src/example_damper.rs](../crates/walls/src/example_damper.rs)(入力がいらない製品の例)か [plywood.rs](../crates/walls/src/plywood.rs)(寸法とくぎを入力から受け取り、告示の表で倍率を決める例)を写して、ファイルを作る。
2. [crates/walls/src/lib.rs](../crates/walls/src/lib.rs) の `TYPES` に足す。
3. `cargo test -p bd-walls` を通す。どの種類にも共通の決まりは、`every_type_keeps_the_agreement` が確かめる。入力がいる種類は、そのテストに見本の仕様を足す。
4. 倍率の根拠と、確かめた日を `source` で返す。表で決めるときは、表のとおりになることをテストに書く。

## 決まり

- **倍率と名前を入力に書かせない。** 種類が決める。表にない組み合わせは、近い値で代わりにせず `SpecInput::error` で知らせる。
- **形は出力の形式によらない。** 種類が返すのは点と寸法だけで、画面・計算書・IFC への変換は本体が行う。新しい出力先を足すときも、種類は直さない。
- **倍率を黙って小さくしない。** 低減するときは `reduction` で理由と根拠を返す。計算書に載る。
- **重ねてよい組み合わせは種類に書かない。** ほかの種類との関係なので、入力の `wall_combinations` に書く。
- **面材は実際の厚さで塗る。** `Shape::Fill` と `Paper::thickness` を使う。細線より細くならない。柱の面の位置は `Paper::column` で求め、柱を大きめに描く小さい縮尺でもずれないようにする。
- **線の太さは名前で選ぶ。** 図の形には `LineWidth` の極細線〜極太線を使い、mm の値を直接書かない。
- 種類は本体と一緒にコンパイルする。実行中に読み込む仕組みはない。
- 公開できない製品の情報はこのリポジトリに置かない。`api` と `report` が `bd_model::parse` に渡す一覧を差し替えれば、別のクレートの種類も使える(差し替えの設定はまだない)。
