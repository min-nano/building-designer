#!/usr/bin/env bash
# 自動レビュー（docs/review.md）に使用する code-review プラグインを、固定した commit から取り出す。
#
# 取得元には tag も release も無いため、commit の番号（COMMIT）で固定する。本リポジトリは SHA-256 形式
# であり、SHA-1 形式の取得元を submodule として記録できないため、番号はこのスクリプトに直接書く。
# Dependabot は追跡しないので、更新する場合は COMMIT を手で書き換える（docs/review.md「版の更新」）。
#
# 取り出した後、プラグインのファイルが存在するかを確認する（置き場所が変更された commit に更新した
# 場合に、ここで停止する）。review.yml の setup ジョブも毎回これを実行して確認する。
#
# 使用方法:
#
#   scripts/review/plugin.sh "$RUNNER_TEMP/plugins"
#
# 標準出力には、取り出したプラグインのディレクトリのみを出力する。
set -euo pipefail

REPOSITORY=https://github.com/anthropics/claude-plugins-official
COMMIT=f8c5e7a1dcb71b10cb74586224b5401f3de5db28
PLUGIN_PATH=plugins/code-review
REQUIRED=(.claude-plugin/plugin.json commands/code-review.md)

dest="${1:?usage: scripts/review/plugin.sh <destination>}"

git init -q --object-format=sha1 "$dest"
git -C "$dest" sparse-checkout set "$PLUGIN_PATH"
git -C "$dest" fetch -q --depth 1 --filter=blob:none "$REPOSITORY" "$COMMIT"
git -C "$dest" checkout -q FETCH_HEAD
echo "plugin: ${REPOSITORY}/tree/${COMMIT}/${PLUGIN_PATH}" >&2

plugin="$dest/$PLUGIN_PATH"
for file in "${REQUIRED[@]}"; do
	if [ ! -f "$plugin/$file" ]; then
		# 標準出力は呼び出し元が取り出し先として受け取るため、標準エラーに出力する。
		echo "::error::${PLUGIN_PATH}/${file} of the code-review plugin is missing at ${COMMIT} of ${REPOSITORY}." \
			"The plugin may have moved; fix COMMIT or PLUGIN_PATH of this script." >&2
		exit 1
	fi
done

echo "$plugin"
