#!/bin/bash
# web/dist を Firebase Hosting に載せ、URL を GITHUB_OUTPUT とジョブの要約に書く。CI の deploy ジョブが使う。
# PROJECT: Firebase のプロジェクト ID。PR: PR の番号。空なら公開用、あればその PR の確認用に載せる。
set -euo pipefail
cd "$(dirname "$0")/.."

out=$(mktemp)
if [ -n "${PR:-}" ]; then
  # 確認用の URL は、最後に載せてから7日で消える
  args=(hosting:channel:deploy "pr-$PR" --expires 7d --no-authorized-domains)
  url='.result | to_entries[0].value.url'
else
  args=(deploy --only hosting)
  # サイトの名前はプロジェクト ID と違うことがあるので、載せた版の名前(…sites/<サイト>/versions/…)から取る
  url='.result.hosting | capture("sites/(?<site>[^/]+)/") | "https://\(.site).web.app"'
fi
if ! firebase "${args[@]}" --project "$PROJECT" --non-interactive --json | tee "$out"; then
  exit 1
fi
url=$(jq -er "$url" "$out") || { echo "::error::載せた結果から URL を取り出せません"; exit 1; }
echo "url=$url" >> "$GITHUB_OUTPUT"
echo "ブラウザ版: $url" | tee -a "$GITHUB_STEP_SUMMARY"
