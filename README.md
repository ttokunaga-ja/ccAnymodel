# ccAnymodel

**Claude Code を別の提供元のモデルで動かす非公式 CLI** です。本体の設定には触れません。最初から OpenAI（GPT）と Google Gemini を使え、設定ファイルに書けば [LiteLLM](https://docs.litellm.ai/docs/providers) が対応する提供元や Anthropic 互換の接続先を足せます。

Run Claude Code on other model providers. Unofficial; not affiliated with Anthropic.

[codex-anymodel（旧 codexSwitch）](https://github.com/ttokunaga-ja/codexAnymodel) の Claude Code 版です。

> **非公式ツールです。** Anthropic とは無関係で、Anthropic による承認・保証はありません。npm の `anymodel` など、同じ「AnyModel」を名乗る他のツールとも無関係です。

**状態: 開発中（リリース前の品質）。macOS と Linux（WSL）で試験しています。本物の提供元との通信は OpenAI だけ macOS で確認済みで、Gemini / Z.ai / OpenRouter / Refuseless は未検証です（Gemini は偽の接続先で確認）。** 要件は [docs/requirements.md](docs/requirements.md) にあります。

## インストール

macOS または Linux（x86_64、WSL を含む）、インストール済みの Claude Code、[uv](https://docs.astral.sh/uv/getting-started/installation/) が必要です。uv は中継の導入に使い、直結の提供元だけなら要りません。

```sh
curl -fsSL https://raw.githubusercontent.com/ttokunaga-ja/ccAnymodel/main/install.sh | sh
cc-anymodel update       # 更新。Claude Code 本体は更新しない
cc-anymodel uninstall    # 削除。確認あり。設定、API キー、会話は残し、場所を表示する
```

`~/.local/bin/cc-anymodel` に入ります（`BIN_DIR` で変更できます）。ダウンロードしたファイルは `SHA256SUMS` と照合します。

## 使い方

```sh
cc-anymodel init                               # 設定を作り、API キーを尋ね、中継を入れる（約 700 MB）
cc-anymodel -openai                            # GPT で起動
cc-anymodel -gemini                            # Gemini で起動
cc-anymodel                                    # 前回と同じ提供元とモデルで起動
cc-anymodel -openai -p "テストを追加して"      # -p の実行は「前回」を変えない
cc-anymodel -gemini --model gemini-4-neon      # モデルを指定
cc-anymodel handoff "ログイン画面" -openai     # 本体の会話を引き継ぐ
cc-anymodel init -zai                          # 用意済みの提供元を足す（zai, openrouter, refuseless）
```

```text
cc-anymodel init       設定を作る。-zai などを付けるとその提供元を設定に足す
cc-anymodel handoff <会話名/ID> [-提供元]  本体の会話を写し、別の提供元で続ける
cc-anymodel status     提供元、モデル、キーの有無、claude の場所と版を表示する
cc-anymodel version    cc-anymodel の版と、最新かどうかを表示する（-V は版だけ。通信しない）
cc-anymodel update     cc-anymodel だけを最新の版に更新する
cc-anymodel uninstall  cc-anymodel と中継を削除する
cc-anymodel help       cc-anymodel の説明を表示する
cc-anymodel -- status  claude に status を渡す
```

- `claude` を `cc-anymodel` に置き換えると、引数はそのまま `claude` に渡ります。提供元の指定（`-zai` など）は先頭でだけ解釈します
- `--help` と `--version` は `claude` に渡ります。提供元やキーは要りません
- `claude` の `update` は `claude update` か `cc-anymodel -- update` で実行します

## 分離

```text
~/.claude       本体の Claude Code   ← 触らない
~/.cc-anymodel  cc-anymodel 用
```

- 本体の `CLAUDE.md`、skills、MCP、ログインは引き継ぎません。今のフォルダのファイルと、リポジトリ内の `CLAUDE.md`・設定は `claude` と同じように使います
- 親から受け継いだ接続先・認証・モデルの環境変数は消してから設定し直します
- リポジトリの `.claude/settings*.json` が接続先や認証を上書きする場合は、起動を止めて該当ファイルを示します。ホームフォルダでは本体の `~/.claude/settings.json` がこれに当たることがあるため、作業用のフォルダで実行してください

## 提供元とモデルの設定

`~/.config/cc-anymodel/config.toml` に書いたものがすべてです。`init` が OpenAI と Gemini を書き込みます。別の場所は `--config <PATH>`（先頭に書く）か `$CC_ANYMODEL_CONFIG` で指定します。

```toml
[providers.gemini]                      # cc-anymodel -gemini で起動
litellm = "gemini"                      # LiteLLM の提供元名。中継が変換する
models = [                              # 先頭が既定のモデル
  { name = "gemini-4-carbon", context = 1048576 },
  { name = "gemini-4-neon", context = 1048576 },
]
small_model = "gemini-4-hydrogen"       # haiku の代わり。省略すると既定のモデル

[providers.my-server]                   # LiteLLM を通さず、Anthropic 互換の接続先に直結
base_url = "https://example.com/api"    # https か、ループバックの http
models = [{ name = "my-model" }]
key_file = "~/keys/my-server.key"       # 省略すると ~/.config/cc-anymodel/my-server.key
```

- **モデルを変える:** `models` の並びを変えるか、`--model` で指定します。`models` にないモデルも `--model` で使えます
- **提供元を足す:** `[providers.<名前>]` を書いてキーを置けば `-<名前>` で起動できます。名前は 3 文字以上です
- `context` は会話を圧縮する目安のトークン数です。OpenAI は入力が 272,000 トークンを超えると単価が 2 倍になるため、そこまでに抑えています
- `litellm_params` で LiteLLM に追加の指定を渡せます。OpenAI には、応答を保存しない指定（`store = false`）と、Claude Code の端末識別子を送らない指定を入れてあります
- 用意した内容は [presets](presets) にあります

## API キー

`~/.config/cc-anymodel/<提供元>.key`（`openai.key`、`gemini.key` など）に置き、`chmod 600` します。`init` の画面で貼り付けることもできます。

> **注意:** 直結の提供元（`litellm` のないもの）では、API キーが Claude Code の環境変数（`ANTHROPIC_AUTH_TOKEN`）に入り、Claude Code が実行する Bash、hooks、MCP サーバーから読めます。中継を使う提供元では入りません。どちらの場合も、キーのファイルは同じ利用者のプログラムから読めます。

## 中継（LiteLLM）

Claude Code は Anthropic の形式しか話さないため、`litellm` を書いた提供元には [LiteLLM](https://github.com/BerriAI/litellm) が形式を変換してつなぎます。

- 起動するたびに自動で始まり、`claude` が終わると（強制終了でも）止まります。起動は数秒遅くなります
- `~/.local/share/cc-anymodel/relay` に、版とハッシュを固定して入れます。この版と合わなくなったら、`cc-anymodel init` の再実行を案内します
- `127.0.0.1` だけで待ち受け、起動ごとに変わるトークンを要求します
- OpenAI の残高を使い切ったときは、再試行せずにその旨を表示して終わります
- `--bg` は使えません

## 会話の引き継ぎ

`cc-anymodel handoff <会話名の一部/ID> [-提供元]` は、本体の Claude Code の会話を `~/.cc-anymodel` に写し、元の作業フォルダで続きを開きます。

- 内容と送る量を表示し、確認してから始めます。**会話の全体（読んだファイルやコマンドの出力を含む）が、引き継ぎ先の提供元に送られます**
- 本体の会話は読むだけで、変更しません。写しも残るので、同じ会話を何度でも引き継げます
- 本体の `CLAUDE.md`・skills・MCP の一覧と、提供元をまたげない思考の記録は写しません
- 会話ファイルは公開仕様ではないため、Claude Code の更新で動かなくなることがあります

## 開発

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                # 偽の claude と一時 HOME を使う。通信しない
cargo test -- --ignored                   # 本物の claude と中継、偽の OpenAI。init の後で

# LiteLLM の版を上げるとき: relay/requirements.in を直してから
uv pip compile --universal --python-version 3.13 --generate-hashes --no-annotate --no-header relay/requirements.in -o relay/requirements.txt
```

`Cargo.toml` の版を上げて `vX.Y.Z` のタグを Push すると、GitHub Actions がリリースを作ります。

## ライセンス

[MIT](LICENSE)。中継に使う LiteLLM などは同梱せず、導入時に PyPI から取得します。それぞれのライセンスに従います。
