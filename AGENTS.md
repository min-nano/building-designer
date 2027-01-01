# 開発の決まり

人と AI エージェントの両方に向けた決まりです。文書とコメントは日本語で書きます。

## 公開リポジトリに載せないもの

- 実在の物件の情報(名前、所在地、図面、計算書)。見本は架空の建物で作る
- 規準書・市販の資料の本文、図、表の転載。法令名・書名・条項・頁を示すだけにする
- 他社の製品のファイルや画面。他社の製品を比較や照合の相手として名指ししない
- 鍵や個人の情報

ファイルだけでなく、コミット、ブランチ名、PR、Issue にも当てはまる。

## 計算

- 式と値には、根拠(`Source`)を必ず付ける。確かめられていない点は `unverified` に書く。推測で空にしない
- 途中の値を丸めない。表示は、必要な量を切り上げ、ある量を切り捨てる
- 安全側のつもりでも、倍率などの値を黙って小さくしない。壁の釣り合い(偏心)の検討では、小さい値が安全側とは限らない
- 対応範囲の外の入力は、理由を示して止める。近い条件で代わりに計算しない
- 入力に既定値を置かない(建築物の高さと屋根の形だけは、書かれていなければ面の形から求める)。知らない項目は誤りにする
- 計算を足したら、Rust とは別に行った検算の値でテストを書き、[docs/verification.md](docs/verification.md) に残す
- 計算は `crates/wood` で行い、壁の種類ごとの倍率と低減だけを `crates/walls` に置く。画面・計算書・IFC では計算しない

## コード

- `unsafe` を使わない(wasm の受け渡し部分を除く)
- 部品どうしの依存は [docs/architecture.md](docs/architecture.md) の向きを守る
- 計算の部品では、ファイル・時計・ネットワークに触れない
- 部材の番号(IFC の GUID)の作り方を変えない。変えると作図側の対応が切れる

## プッシュの前に

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

IFC を変えたときは `python scripts/check_ifc.py`、画面や wasm を変えたときは `cd web && npm run wasm && npm run build && node test/e2e.mjs` も通す。

## PR

PR は下書きで作り、内容が固まってから「Ready for review」にする。Claude の自動レビューが動き、判定を付ける([docs/review.md](docs/review.md))。push のたびに利用料がかかるので、指摘への対応はまとめて push する。

次のときは、その前にレビュースキル(Claude Code では `code-review`)で `main` からの差分をセルフレビューし、見つかった問題を直しておく。

- 下書きの PR を「Ready for review」にするとき
- 「Ready for review」になっている PR に push するとき(指摘への対応や `main` の取り込みも含む)
