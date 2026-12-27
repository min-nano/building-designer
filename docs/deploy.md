# ブラウザ版の配信

ブラウザ版を Firebase Hosting に載せ、パソコンやスマートフォンで動作を確認できるようにします。[初回の設定](#初回の設定)が済むまでは動かず、ほかの CI だけが動きます。

| できごと | 載せる先 |
|---|---|
| `main` に入った | 公開用の URL(`https://<サイト>.web.app`) |
| PR を作った、PR に push した(下書きも) | PR ごとの確認用の URL。最後に載せてから7日で消える |

CI の `web` ジョブがテストしたソースから作った画面を、`deploy` ジョブが載せます。URL は、PR の「View deployment」と、`deploy` ジョブの要約に出ます。

- **URL を知っていれば誰でも開けます。** 検索には載らないようにしています。入力した内容はブラウザの中だけに保存され、サーバーには送りません。
- ファイル名に版が入らないので、`firebase.json` で毎回更新を確かめさせています(`no-cache`)。変わっていないファイルは取り直しません。
- 計算書を作る wasm は、フォントを含むため圧縮しても約17 MB あります。初めて計算書を作るときと、更新後に取得します。無料の枠の転送量は1日360 MB なので、初めての取得は1日20回ほどが目安です(2026年12月時点)。超えると、開けなくなることがあります。使用量は Firebase コンソールの Hosting の画面で見られます。

## 初回の設定

鍵は作りません。GitHub の OIDC トークンを、短い時間だけ使える Google Cloud のトークンに交換します(Workload Identity Federation)。Firebase の管理 API は、このトークンを直接には受け付けないので、配信専用のサービスアカウントを通します。

### 1. Firebase のプロジェクトを用意する

[Firebase コンソール](https://console.firebase.google.com/)でプロジェクトを作り(既存のものでもよい)、「Hosting」の画面で「始める」を押します。

### 2. GitHub からの配信を許可する

プロジェクトのオーナーの権限で [Cloud Shell](https://shell.cloud.google.com/) を開き、1行目をプロジェクト ID に書き換えて実行します。`1506652014` は、このリポジトリの番号です。

```sh
PROJECT=プロジェクトID

(
set -eu
NUMBER=$(gcloud projects describe "$PROJECT" --format='value(projectNumber)')
gcloud services enable iam.googleapis.com iamcredentials.googleapis.com sts.googleapis.com \
  cloudresourcemanager.googleapis.com firebasehosting.googleapis.com --project="$PROJECT"
gcloud iam workload-identity-pools create github --location=global --project="$PROJECT"
gcloud iam workload-identity-pools providers create-oidc building-designer \
  --workload-identity-pool=github --location=global --project="$PROJECT" \
  --issuer-uri=https://token.actions.githubusercontent.com \
  --attribute-mapping='google.subject=assertion.sub,attribute.repository_id=assertion.repository_id' \
  --attribute-condition="assertion.repository_id == '1506652014'"
SA="github-deploy-hosting@$PROJECT.iam.gserviceaccount.com"
gcloud iam service-accounts create github-deploy-hosting --project="$PROJECT"
sleep 10 # 作ったアカウントが使えるようになるまで待つ
gcloud projects add-iam-policy-binding "$PROJECT" \
  --member="serviceAccount:$SA" --role=roles/firebasehosting.admin --condition=None --format=none
gcloud iam service-accounts add-iam-policy-binding "$SA" --project="$PROJECT" \
  --role=roles/iam.workloadIdentityUser --format=none \
  --member="principalSet://iam.googleapis.com/projects/$NUMBER/locations/global/workloadIdentityPools/github/attribute.repository_id/1506652014"
echo "FIREBASE_PROJECT_ID = $PROJECT"
echo "FIREBASE_WORKLOAD_IDENTITY_PROVIDER = projects/$NUMBER/locations/global/workloadIdentityPools/github/providers/building-designer"
echo "FIREBASE_SERVICE_ACCOUNT = $SA"
)
```

### 3. リポジトリ変数を足す

最後に表示された3つの値を、[リポジトリ変数](https://github.com/min-nano/building-designer/settings/variables/actions)に足します。どれも秘密の値ではないので、Secrets ではなく Variables に置きます。

| 名前 | 値 |
|---|---|
| `FIREBASE_PROJECT_ID` | プロジェクト ID |
| `FIREBASE_WORKLOAD_IDENTITY_PROVIDER` | プロバイダの完全な名前(`projects/<プロジェクト番号>/locations/global/workloadIdentityPools/<プール>/providers/<プロバイダ>`) |
| `FIREBASE_SERVICE_ACCOUNT` | サービスアカウントのメールアドレス |

プール、プロバイダ、サービスアカウントは、上の手順と違う名前にしても構いません。

次の CI から載ります。すぐに載せるときは、`main` の CI を Actions から再実行します。権限が行き渡るまで5分ほどかかることがあります。配信のログに `serviceusage.serviceUsageConsumer` がないという警告が出ますが、事前の確認を飛ばすだけで、配信には要りません。配信をやめるときは、`FIREBASE_PROJECT_ID` を消します。

## 安全性

- このリポジトリの Actions だけが、Hosting への配信に使えます。ほかの Firebase の機能を変える権限は持ちません。
- **push できる人は、公開用の URL の中身も変えられます。** PR の側のワークフローが動くためです。
- fork と Dependabot の PR は載せません。
