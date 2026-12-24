#!/bin/sh
# Installs the latest cc-anymodel release into ~/.local/bin (override with BIN_DIR).
#
#   curl -fsSL https://raw.githubusercontent.com/ttokunaga-ja/ccAnymodel/main/install.sh | sh
#
# After this, `cc-anymodel update` keeps it up to date.
set -eu

BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
BASE=https://github.com/ttokunaga-ja/ccAnymodel/releases/latest/download

fail() {
  echo "install.sh: $1" >&2
  exit 1
}

case "$(uname -s) $(uname -m)" in
  Darwin*) ASSET=cc-anymodel-macos ;;
  "Linux x86_64") ASSET=cc-anymodel-linux-x64 ;;
  *) fail "macOS と Linux（x86_64、WSL を含む）用です" ;;
esac
command -v claude >/dev/null ||
  fail "先に Claude Code を入れてください: https://code.claude.com/docs/en/setup"

tmp=$(mktemp -d "${TMPDIR:-/tmp}/cc-anymodel.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
curl -fsSL -o "$tmp/$ASSET" "$BASE/$ASSET"
curl -fsSL -o "$tmp/SHA256SUMS" "$BASE/SHA256SUMS"
if command -v sha256sum >/dev/null; then sum=sha256sum; else sum="shasum -a 256"; fi
(cd "$tmp" && grep " \*\{0,1\}$ASSET\$" SHA256SUMS | $sum -c - >/dev/null) ||
  fail "ダウンロードしたファイルのハッシュが一致しません"

mkdir -p "$BIN_DIR"
chmod 755 "$tmp/$ASSET"
mv -f "$tmp/$ASSET" "$BIN_DIR/cc-anymodel"

echo "インストールしました: $BIN_DIR/cc-anymodel（$("$BIN_DIR/cc-anymodel" -V)）"
found=$(command -v cc-anymodel || true)
if [ -z "$found" ]; then
  echo "注意: $BIN_DIR が PATH に入っていません。シェルの設定に次の行を足してください: export PATH=\"$BIN_DIR:\$PATH\"" >&2
elif [ "$found" != "$BIN_DIR/cc-anymodel" ]; then
  echo "注意: 別の cc-anymodel が先に使われます: $found" >&2
fi
echo "次は cc-anymodel init を実行してください（OpenAI を使うなら cc-anymodel init -openai）"
