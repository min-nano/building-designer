# 自動レビュー

下書きでない PR を Claude がレビューし、判定(Approve / Request changes)を付けます。[初回の設定](#初回の設定)が済むまでは動かず、CI だけが動きます。

## 流れ

1. PR を**下書き**で作る。下書きの間はレビューしない。
2. 内容が固まったら「Ready for review」にする。CI の `result` が成功すると、PR 全体をレビューする。
3. 指摘に対応して push すると、前の判定から後の変更だけを見直し、判定を出し直す。前の指摘が直っているかも確かめる。

| できごと | 動き |
|---|---|
| 指摘がある | 該当する行にコメントし、Request changes |
| 指摘がない | 「No issues found」とコメントし、Approve |
| レビューが途中で終わった | Request changes。Actions から再実行する |
| CI が失敗した | レビューしない。前の判定が Approve なら取り下げる |
| 下書きに戻した、下書きに push した | レビューしない。前の判定が Approve なら取り下げる |
| 判定のあと変更がない | 何もしない |

- **指摘を退けるとき**は、そのスレッドを解決済み(Resolve)にする。次から前回の指摘として扱わない。`main` へのマージには、すべてのスレッドの解決が要る。
- **もう一度全体を見てほしいとき**は、最新の判定を却下(Dismiss)してから、Actions で再実行する。
- Dependabot などの bot と、fork からの PR は対象にしない。
- macOS のテストも必須とする。実行機が割り当てられずに中止されたときは、失敗したジョブを再実行する。成功すれば、続けてレビューする。
- レビューのたびに API の利用料がかかる。細かい修正はまとめて push する。金額は `review` ジョブのログの末尾(`total_cost_usd`)に出る。

## 何を見るか

Anthropic の [code-review プラグイン](https://github.com/anthropics/claude-plugins-official/tree/main/plugins/code-review)の手順に任せます。[AGENTS.md](../AGENTS.md) の決まりに反していないかと、変更箇所のバグを、別々のエージェントが調べ、さらに別のエージェントが確かめて、確信の持てない指摘を除きます。このリポジトリ特有の観点は AGENTS.md に書きます。

**Approve は、計算が正しいことの保証ではありません。** 検算は [verification.md](verification.md) の方法で行います。

## 構成

| ファイル | 内容 |
|---|---|
| `.github/workflows/ci.yml` | 検査とテストの結果を `result` にまとめ、`review.yml` を呼ぶ |
| `.github/workflows/review.yml` | `setup`(部品がそろうかの確認)、`review`(レビュー)、`verdict`(投稿と判定) |
| `.github/workflows/review-draft.yml` | 下書きの PR に残った Approve の取り下げ |
| `scripts/review/review.py` | Claude Agent SDK でプラグインを動かし、コメントをファイルに集める |
| `scripts/review/verdict.sh` | コメントを投稿し、判定を決める |
| `scripts/review/status.sh`、`submit.sh` | 前の判定の取得と、判定の送信 |
| `scripts/review/plugin.sh` | 固定した版のプラグインの取り出し |
| `scripts/review/requirements.txt` | Agent SDK と依存の版の固定 |

細かい決まりは、それぞれのファイルの注釈にあります。

### 版の更新

- Agent SDK は、Dependabot が週1回、更新の PR を作る。
- プラグインは `scripts/review/plugin.sh` の `COMMIT` を手で書き換える。このリポジトリは SHA-256 形式で、SHA-1 形式の取得元を submodule にできないため、Dependabot では追えない。

どちらも `setup` ジョブが、インストールと取り出しができることを確かめます。

## 安全性

- **Claude は PR に書き込めない。** `review` ジョブは読み取りの権限だけを持ち、投稿と判定は `verdict` ジョブが行う。
- **Claude に GitHub を読ませない。** 公開リポジトリのコメントや issue は誰でも書けるため。渡すのは、PR の題名と説明、前回までの自分の指摘だけ。シェルも使わせず、差分は引数を検査する git のツールで見せる。
- **Approve を必須の承認に数えない。** PR の側のワークフローが動くので、push できる人は PR の中で書き換えて Approve を出させることができる。
- **push できる人は、リポジトリの Secret を読み出せる。** 協力者に push の権限を渡す前に、Secret の置き場所と WIF のルールを見直す。
- API の鍵は置かない。GitHub の OIDC トークンを、短い時間だけ使えるトークンに交換する(Workload Identity Federation、WIF)。

## 初回の設定

### 1. Claude Console で WIF のルールを足す

Anthropic の組織の管理者の権限が要ります。[Workload identity](https://platform.claude.com/settings/workload-identity-federation) で、このリポジトリ用の Federation rule(`fdrl_...`)を作ります。issuer と service account は、組織に既にあればそれを使います。なければ「Connect workload」→「GitHub Actions」で一緒に作れます(issuer の URL は `https://token.actions.githubusercontent.com`)。

| 項目 | 値 |
|---|---|
| `subject_prefix` | `repo:min-nano@299874061/building-designer@1506652014:pull_request` |
| `audience` | `https://api.anthropic.com` |
| `claims` | `repository_owner_id: 299874061`、`repository_id: 1506652014` |
| `oauth_scope` | `workspace:developer` |
| `token_lifetime_seconds` | `600` 以上 |

交換に失敗したときは、同じ画面の [History](https://platform.claude.com/settings/workload-identity-federation?tab=history) に実際の `sub` が出ます。

### 2. リポジトリ変数を設定する

[Settings → Secrets and variables → Actions → Variables](https://github.com/min-nano/building-designer/settings/variables/actions) に置きます。どれも ID で、秘密ではありません。`ANTHROPIC_FEDERATION_RULE_ID` を置くと自動レビューが動き始めるので、最後に置きます。

| 変数 | 値 |
|---|---|
| `ANTHROPIC_ORGANIZATION_ID` | 組織の UUID([Organization](https://platform.claude.com/settings/organization)) |
| `ANTHROPIC_SERVICE_ACCOUNT_ID` | `svac_...` |
| `ANTHROPIC_WORKSPACE_ID` | `wrkspc_...`。ルールの対象が複数のワークスペースのときだけ |
| `ANTHROPIC_FEDERATION_RULE_ID` | `fdrl_...` |

`ANTHROPIC_API_KEY` は置きません。

### 3. Actions に Approve を許す

[Settings → Actions → General](https://github.com/min-nano/building-designer/settings/actions) の「Allow GitHub Actions to create and approve pull requests」を有効にします。無効だと、Approve を出すところで失敗します。

### 4. `result` を必須のチェックにする

[ルールセット](https://github.com/min-nano/building-designer/settings/rules)の `default` で「Require status checks to pass」を有効にし、`result` を足します。足さないと、検査やテスト(macOS を含む)が失敗・中止した PR もマージできます。

### 5. 任意の設定

- **利用の上限**: service account のワークスペースに、Console で利用の上限を設ける。
- **API のクレジットが足りないときの予備**: 手元で `claude setup-token` を実行し、出たトークンを Secret の `CLAUDE_CODE_OAUTH_TOKEN` に置くと、足りないときだけそれでやり直す。作った人のサブスクリプションの枠を使う。
