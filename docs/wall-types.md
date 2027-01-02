# 壁の種類の足し方

壁の種類は、`crates/walls` に1つずつファイルで書くプラグインです。面材や筋かいも同じ仕組みで作ってあり、本体に特別な扱いはありません。

本体は入力の `type` の名前で種類を探し、次の答えだけを使います。取り決めは [crates/model/src/wall.rs](../crates/model/src/wall.rs) の `WallElement` です。

| 関数 | 答えること | 使う所 |
|---|---|---|
| `name` | 計算書に書く名前 | 計算書、画面、IFC |
| `title` | 仕様の表を柱の条件ごとの行に分けるときの、短い名前。書かなければ `name` | 計算書、画面 |
| `multiplier` | 倍率。柱の間隔などで変わるなら `None` | 壁量 |
| `placed` | 配置した壁の倍率と、求めた式。柱の間隔や太さが条件に合わなければ、その理由 | 入力の検査、壁量、計算書 |
| `source` | 倍率の根拠 | 計算書 |
| `reduction` | 配置による低減と、その理由・根拠 | 壁量、計算書 |
| `layer` | 占める場所(面、筋かい、軸組の中) | 重なりの検査 |
| `needs_foot` | 配置に `foot` がいるか | 入力の検査 |
| `clause` | 告示の併用の表での区分。告示の壁や筋かいでなければ `None` | 重なりの検査 |
| `restrains_columns` | 取り付く柱の、壁の向きの小径の検討を省いてよいか | 柱の小径 |
| `brace` | 木材の筋かいなら、断面の区分とたすき掛けかどうか。柱に付く端で引抜き力が変わる | 柱頭・柱脚の接合部 |
| `symbol` | 平面図に描く形。`Paper` で実際の寸法を紙の上の長さに直す | 計算書 |
| `solids` | 立体 | 3D、IFC |

## 手順

1. [crates/walls/src/example_damper.rs](../crates/walls/src/example_damper.rs)(入力がいらない製品の例)か [board.rs](../crates/walls/src/board.rs)(寸法とくぎを入力から受け取り、告示の表で倍率を決める例)を写して、ファイルを作る。
2. [crates/walls/src/lib.rs](../crates/walls/src/lib.rs) の `TYPES` に足す。
3. `cargo test -p bd-walls` を通す。どの種類にも共通の決まりは、`every_type_keeps_the_agreement` が確かめる。入力がいる種類は、そのテストに見本の仕様を足す。
4. 倍率の根拠と、確かめた日を `source` で返す。表で決めるときは、表のとおりになることをテストに書く。

## 決まり

- **倍率と名前を入力に書かせない。** 種類が決める。表にない組み合わせは、近い値で代わりにせず `SpecInput::error` で知らせる。
- **形は出力の形式によらない。** 種類が返すのは点と寸法だけで、画面・計算書・IFC への変換は本体が行う。新しい出力先を足すときも、種類は直さない。
- **倍率を黙って小さくしない。** 低減するときは `reduction` で理由と根拠を返す。計算書に載る。
- **重ねてよい組み合わせは種類に書かない。** 告示の壁は `clause` で条項だけを答え、組み合わせは [crates/wood/src/combination.rs](../crates/wood/src/combination.rs) の表で決める。製品は、入力の `wall_combinations` に書く。
- **確かめられない条件は名前に書く。** 受材の寸法など、倍率の条件のうち入力にないものは、`name` に入れて計算書に載せる。
- **面材は実際の厚さで塗る。** `Shape::Fill` と `Paper::thickness` を使う。細線より細くならない。柱の面の位置は `Paper::column` で求め、柱を大きめに描く小さい縮尺でもずれないようにする。
- **線の太さは名前で選ぶ。** 図の形には `LineWidth` の極細線〜極太線を使い、mm の値を直接書かない。
- 種類は本体と一緒にコンパイルする。実行中に読み込む仕組みはない。
- 公開できない製品の情報はこのリポジトリに置かない。`api` と `report` が `bd_model::parse` に渡す一覧を差し替えれば、別のクレートの種類も使える(差し替えの設定はまだない)。

## 面材の規格

昭56建告1100号 別表第二、別表第三が定める材料の規格です。くぎかねじの寸法は、告示の備考と JIS A 5508:2005 によります。

| `type` | 規格 | 区分などの条件 |
|---|---|---|
| `plywood` | 合板の日本農林規格 | 構造用合板か化粧ばり構造用合板。屋外や湿潤の壁では特類 |
| `structural-panel` | 構造用パネルの日本農林規格 | |
| `structural-particleboard` | JIS A 5908:2015 | 構造用パーティクルボード |
| `structural-mdf` | JIS A 5905:2014 | 構造用MDF |
| `particleboard` | JIS A 5908:1994 | 曲げ強さの区分が8タイプのものを除く |
| `hardboard` | JIS A 5907:1977 | 450 か 350 |
| `wood-cement-board` | JIS A 5417:1985 | 0.9C |
| `magnesium-carbonate-board` | JIS A 6701:1983 | |
| `pulp-cement-board` | JIS A 5414:1988 | |
| `structural-gypsum-board-a`、`-b`、`gypsum-board`、`reinforced-gypsum-board` | JIS A 6901:2005 | 屋外や湿潤の壁には使えない |
| `gypsum-lath-board` | JIS A 6906:1983 | |
| `sheathing-board` | JIS A 5905:1979 | シージングインシュレーションボード |
| `lath-sheet` | JIS A 5524:1977 | 角波亜鉛鉄板の厚さ 0.4 mm 以上、メタルラスの厚さ 0.6 mm 以上 |
