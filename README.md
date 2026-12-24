# ccAnymodel

**Claude Code を別の提供元のモデルで動かす非公式 CLI** です。本体の設定には触れません。提供元は Z.ai / OpenRouter / Refuseless / OpenAI です。

Run Claude Code on other model providers. Unofficial; not affiliated with Anthropic.

[codex-anymodel（旧 codexSwitch）](https://github.com/ttokunaga-ja/codexAnymodel) の Claude Code 版です。

> **非公式ツールです。** Anthropic とは無関係で、Anthropic による承認・保証はありません。npm の `anymodel` など、同じ「AnyModel」を名乗る他のツールとも無関係です。

**状態: 開発中（リリース前の品質）。macOS と Linux（WSL）で試験しています。実際の提供元との通信は、OpenAI は macOS で確認済み、Z.ai / OpenRouter / Refuseless は未検証です。** 本体の会話を引き継ぐ `handoff` はまだありません。要件は [docs/requirements.md](docs/requirements.md) にあります。

## インストール

macOS または Linux（x86_64、WSL を含む）と、インストール済みの Claude Code が必要です。Rust は要りません。

```sh
curl -fsSL https://raw.githubusercontent.com/ttokunaga-ja/ccAnymodel/main/install.sh | sh
cc-anymodel update       # 更新。Claude Code 本体は更新しない
cc-anymodel uninstall    # 削除。確認あり。設定、API キー、会話は残し、場所を表示する
```

`~/.local/bin/cc-anymodel` に入ります（`BIN_DIR` で変更できます）。ダウンロードしたファイルは `SHA256SUMS` と照合します。

## 使い方

```sh
cc-anymodel init                                              # 設定の場所を作り、API キーの置き場所を案内
cc-anymodel -zai                                              # Z.ai で起動
cc-anymodel init -openai                                      # OpenAI を使うなら中継も入れる（uv が必要、約 700 MB）
cc-anymodel -openai -p "テストを追加して"                     # OpenAI で実行
cc-anymodel                                                   # 前回と同じ提供元とモデルで起動
cc-anymodel -openrouter -p "テストを追加して"                 # -p の実行は「前回」を変えない
cc-anymodel -refuseless --model deepseek-v4.1-flash-fast      # モデルを指定
```

```text
cc-anymodel init       設定の場所を作り、API キーの置き場所を案内する
cc-anymodel init -openai  加えて、-openai に必要な中継を入れる
cc-anymodel status     提供元、既定モデル、キーの有無、claude の場所と版を表示する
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

## OpenAI（中継）

OpenAI には Claude Code と同じ形式の接続先がないため、[LiteLLM](https://github.com/BerriAI/litellm) が Messages 形式を Responses 形式に変換します。

- `-openai` で起動するたびに自動で始まり、`claude` が終わると（強制終了でも）止まります。起動は数秒遅くなります
- `~/.local/share/cc-anymodel/relay` に、版とハッシュを固定して入れます。この版と合わなくなったら、`cc-anymodel init -openai` の再実行を案内します
- `127.0.0.1` だけで待ち受け、起動ごとに変わるトークンを要求します。OpenAI のキーは中継だけが受け取り、Claude Code の環境変数には入りません。ただし、キーのファイルは同じ利用者のプログラムから読めます
- OpenAI 側に応答を保存しない指定（`store: false`）で送り、Claude Code の端末識別子は送りません
- 既定のモデルは `gpt-6.2-sol`（haiku は `gpt-6-luna`）です。入力が 272,000 トークンを超えると単価が 2 倍になるため、文脈長をそこまでに抑えています
- 残高を使い切ったときは、再試行せずにその旨を表示して終わります
- `--bg` は使えません

## API キー

`~/.config/cc-anymodel/<提供元>.key`（`zai.key`、`openrouter.key`、`refuseless.key`、`openai.key`）に置き、`chmod 600` します。

> **注意:** OpenAI 以外（直結の提供元）では、API キーが Claude Code の環境変数（`ANTHROPIC_AUTH_TOKEN`）に入ります。Claude Code が実行する Bash、hooks、MCP サーバーから読めます。

## 設定（任意）

`~/.config/cc-anymodel/config.toml`。別の場所は `--config <PATH>`（先頭に書く）か `$CC_ANYMODEL_CONFIG` で指定します。

```toml
claude_bin = "/path/to/claude"               # 既定: PATH の claude
config_dir = "~/.cc-anymodel"                # ~/.claude と重なる場所は指定できない

[providers.zai]
model = "glm-5.4[1m]"                        # 指定すると haiku を含む全階層で使う
key_file = "~/.codex/zai.key"                # codex-anymodel のキーを使う場合
base_url = "https://api.z.ai/api/anthropic"  # https か、ループバックの http
```

## 開発

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                # 偽の claude と一時 HOME を使う。通信しない
cargo test -- --ignored                   # 本物の claude と中継、偽の OpenAI。init -openai の後で

# LiteLLM の版を上げるとき: relay/requirements.in を直してから
uv pip compile --universal --python-version 3.13 --generate-hashes --no-annotate --no-header relay/requirements.in -o relay/requirements.txt
```

`Cargo.toml` の版を上げて `vX.Y.Z` のタグを Push すると、GitHub Actions がリリースを作ります。

## ライセンス

[MIT](LICENSE)。中継に使う LiteLLM などは同梱せず、導入時に PyPI から取得します。それぞれのライセンスに従います。
