#!/bin/bash
# web/dist を Firebase Hosting に載せ、URL を GITHUB_OUTPUT とジョブの要約に書く。CI の deploy ジョブが使う。
# PROJECT: Firebase のプロジェクト ID。PR: PR の番号。空なら公開用、あればその PR の確認用に載せる。
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -n "${PR:-}" ]; then
  # 確認用の URL は、最後に載せてから7日で消える
  args=(hosting:channel:deploy "pr-$PR" --expires 7d --no-authorized-domains)
else
  args=(deploy --only hosting)
fi
# --json は、失敗の理由を出さずに止まることがあるので使わない
log=$(mktemp)
if ! NO_COLOR=1 firebase "${args[@]}" --project "$PROJECT" --non-interactive 2>&1 | tee "$log"; then
  # 公開のログなので、詳しい記録は、応答の番号と誤りの行だけを出す
  if [ -f firebase-debug.log ]; then
    grep -E '\[status\]|Error|^ +at ' firebase-debug.log | grep -viE 'token|\[body\]' | tail -40 || true
  fi
  exit 1
fi
url=$(sed -nE 's/.*(Channel|Hosting) URL.*(https:\/\/[a-z0-9.-]+).*/\2/p' "$log" | tail -1)
if [ -z "$url" ]; then
  echo "::error::載せた結果から URL を取り出せません"
  exit 1
fi
echo "url=$url" >> "$GITHUB_OUTPUT"
echo "ブラウザ版: $url" | tee -a "$GITHUB_STEP_SUMMARY"
