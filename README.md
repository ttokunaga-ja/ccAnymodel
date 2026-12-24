# ccAnymodel

**Claude Code を別の提供元のモデルで動かす非公式 CLI** です。本体の設定には触れません。提供元は Z.ai / OpenRouter / Refuseless です（OpenAI は未対応）。

Run Claude Code on other model providers. Unofficial; not affiliated with Anthropic.

[codex-anymodel（旧 codexSwitch）](https://github.com/ttokunaga-ja/codexSwitch) の Claude Code 版です。

> **非公式ツールです。** Anthropic とは無関係で、Anthropic による承認・保証はありません。npm の `anymodel` など、同じ「AnyModel」を名乗る他のツールとも無関係です。

**状態: 直結の提供元（Z.ai / OpenRouter / Refuseless）の起動と分離まで実装済み。実際の提供元との通信は未検証です。** `-openai`、`handoff`、`update`、`uninstall`、インストーラーはまだありません。要件は [docs/requirements.md](docs/requirements.md) にあります。

## 使い方

macOS と Rust（cargo）、インストール済みの Claude Code が必要です。

```sh
cargo install --path .                                        # ~/.cargo/bin/cc-anymodel に入る
cc-anymodel init                                              # 設定の場所を作り、API キーの置き場所を案内
cc-anymodel -zai                                              # Z.ai で起動
cc-anymodel                                                   # 前回と同じ提供元とモデルで起動
cc-anymodel -openrouter -p "テストを追加して"                 # -p の実行は「前回」を変えない
cc-anymodel -refuseless --model deepseek-v4.1-flash-fast      # モデルを指定
```

```text
cc-anymodel init       設定の場所を作り、API キーの置き場所を案内する
cc-anymodel status     提供元、既定モデル、キーの有無、claude の場所と版を表示する
cc-anymodel version    cc-anymodel の版を表示する（-V も同じ）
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

## API キー

`~/.config/cc-anymodel/<提供元>.key`（`zai.key`、`openrouter.key`、`refuseless.key`）に置き、`chmod 600` します。

> **注意:** 直結の提供元では、API キーが Claude Code の環境変数（`ANTHROPIC_AUTH_TOKEN`）に入ります。Claude Code が実行する Bash、hooks、MCP サーバーから読めます。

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
```
