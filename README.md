# cc-anymodel

**Claude Code** を別の提供元のモデルで動かし、本体の会話をそこへ引き継ぐ CLI ツールです。Claude Code 本体は改変せず、設定と会話の場所を分けて起動します。最初から **OpenAI（GPT）と Google Gemini** を使え、設定ファイルに書けば [LiteLLM](https://docs.litellm.ai/docs/providers) が対応する提供元や Anthropic 互換の接続先を足せます。

Run Claude Code on GPT, Gemini or any other provider, apart from your main Claude Code, and hand conversations over to it.

> **非公式ツールです。** Anthropic とは無関係で、Anthropic による承認・保証はありません。
> Unofficial. Not affiliated with or endorsed by Anthropic.
>
> npm の `anymodel` など、同じ「AnyModel」を名乗る他のツールとも無関係です。

Codex アプリ用の [codex-anymodel](https://github.com/ttokunaga-ja/codexAnymodel) もあります。

## できること

```text
cc-anymodel init                     最初の準備（設定を作り、API キーを尋ね、中継を入れる）
cc-anymodel init -zai                用意済みの提供元を足す（zai, openrouter, refuseless）
cc-anymodel                          前回と同じ提供元とモデルで起動
cc-anymodel -openai                  GPT で起動
cc-anymodel -gemini                  Gemini で起動
cc-anymodel handoff <会話名/ID>      本体の会話を写し、別の提供元で続ける
cc-anymodel status                   提供元、キー、中継、claude の状態を表示
cc-anymodel version                  今の版と、最新かどうかを表示
cc-anymodel update                   最新のリリースに更新（Claude Code 本体は更新しない）
cc-anymodel uninstall                cc-anymodel と中継を削除
```

macOS、Linux、Windows で同じコマンドです。Windows では、PowerShell からも WSL の中でも使えます（[下記](#windows-での使い方)）。

`claude` を `cc-anymodel` に置き換えると、残りの引数はそのまま `claude` に渡ります。本体の Claude Code（Claude のサブスク）には一切手を加えず、並べて使えます。

```text
~/.claude       → 本体の Claude Code            ← 触らない
~/.cc-anymodel  → cc-anymodel（GPT、Gemini など）
```

## 仕組み

Claude Code は、設定と会話の場所（`CLAUDE_CONFIG_DIR`）と接続先を環境変数で変えられます。cc-anymodel はこれらを設定してから、インストール済みの `claude` をそのまま起動します。親から受け継いだ接続先・認証・モデルの環境変数は、消してから設定し直します。

Claude Code は Anthropic の形式しか話さないため、OpenAI や Gemini などには [LiteLLM](https://github.com/BerriAI/litellm) が形式を変換する**中継**を通します。Z.ai、OpenRouter、Refuseless は Anthropic 互換の接続先を持つため直結します。

会話の引き継ぎには、Claude Code の `--resume` と `--fork-session` を使います。

## 必要なもの

- macOS、Linux（x86_64、WSL を含む）、または Windows（x86_64）
- インストール済みの [Claude Code](https://code.claude.com/docs/en/setup)。Windows では npm 版ではなく `irm https://claude.ai/install.ps1 | iex` で入るもの
- 使う提供元の API キー。OpenAI は [API キー](https://platform.openai.com/api-keys)（ChatGPT のサブスクのログインでは使えません）、Gemini は [Google AI Studio](https://aistudio.google.com/apikey) のキー
- [uv](https://docs.astral.sh/uv/getting-started/installation/)（中継の導入に使う。直結の提供元だけなら不要）

## はじめかた

4ステップです。

### 1. インストールする

[Releases](https://github.com/ttokunaga-ja/ccAnymodel/releases) のビルド済みのファイルを入れます。Rust は要りません。

macOS、Linux、WSL:

```sh
curl -fsSL https://raw.githubusercontent.com/ttokunaga-ja/ccAnymodel/main/install.sh | sh
```

Windows（PowerShell）:

```powershell
irm https://raw.githubusercontent.com/ttokunaga-ja/ccAnymodel/main/install.ps1 | iex
```

`~/.local/bin` に入ります。PATH に入っていなければ、macOS と Linux では足し方を表示し、Windows では追加します。macOS と Linux では、場所を `BIN_DIR` で変えられます。

ダウンロードしたファイルは Releases の `SHA256SUMS` と照合してから置きます。ソースからビルドする場合は `cargo build --release --locked` です。

### 2. 準備する

```sh
cc-anymodel init
```

提供元の設定を作り、API キーを尋ね（画面には表示されません）、中継を入れます（約 700 MB）。使わないもの、あとでファイルに入れるものは、そのまま Enter で進めます。何度実行しても安全です。あるものはそのまま使い、足りないものだけを足します。

### 3. API キーを入れる

使うものだけ、案内されたファイルにキーを入れます。`init` で貼り付けたものは済んでいます。

| 提供元 | ファイル |
| --- | --- |
| OpenAI | `~/.config/cc-anymodel/openai.key` |
| Gemini | `~/.config/cc-anymodel/gemini.key` |
| そのほか | `~/.config/cc-anymodel/<名前>.key` |

```sh
(umask 077; printf %s '<キー>' > ~/.config/cc-anymodel/openai.key)
```

Windows（PowerShell）:

```powershell
Set-Content ~\.config\cc-anymodel\openai.key '<キー>'
```

### 4. 起動する

```sh
cc-anymodel -openai
cc-anymodel -gemini
```

起動するときは、その提供元のキーだけを確かめます。キーがなければ、置き場所を表示して止まります。

## 提供元とモデルの設定

`~/.config/cc-anymodel/config.toml`（別の場所は、先頭に書く `--config` か `$CC_ANYMODEL_CONFIG`）に書いたものがすべてです。`init` が OpenAI と Gemini を書き込みます。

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

`claude` の場所なども同じファイルの先頭で変えられます。

```toml
claude_bin = "/path/to/claude"   # 既定は PATH の claude。Windows のパスは 'C:\...' のように ' で囲む
config_dir = "~/.cc-anymodel"    # 起動する Claude Code の設定と会話の場所
```

### 中継（LiteLLM）

- 起動するたびに始まり、`claude` が終わると（強制終了でも）止まります。起動は数秒遅くなります
- `~/.local/share/cc-anymodel/relay`（Windows では `%LOCALAPPDATA%\cc-anymodel\relay`）に、版とハッシュを固定して入れます。この版と合わなくなったら、`init` の再実行を案内します
- `127.0.0.1` だけで待ち受け、起動ごとに変わるトークンを要求します
- OpenAI の残高を使い切ったときは、再試行せずにその旨を表示して終わります
- 中継を使う提供元では `--bg` を使えません。中継が先に止まるためです

### 本体から引き継がないもの

本体の `CLAUDE.md`、skills、MCP、ログインは引き継ぎません。今のフォルダのファイルと、リポジトリ内の `CLAUDE.md`・設定は、`claude` と同じように使います。

リポジトリの `.claude/settings*.json` が接続先や認証を上書きするときは、起動を止めて該当ファイルを示します。ホームフォルダでは本体の `~/.claude/settings.json` がこれに当たることがあるため、作業用のフォルダで実行してください。

## 使い方

### 更新する

```sh
cc-anymodel version
cc-anymodel update
```

`version` は、今の版と、GitHub の最新のリリースと比べた結果を表示します。`-V` は版だけを表示し、通信しません。

`update` は、新しい版があれば cc-anymodel だけを入れ替えます。最新なら何もしません。設定、API キー、会話、Claude Code 本体には触れません。Claude Code の更新は `claude update` で行います。

リリースは版のタグ（`v0.2.0` など）を付けたときだけ作られます。main に入っただけの変更は届きません。

### 状態を見る

```text
$ cc-anymodel status
前回        : -openai / gpt-6.2-sol
提供元とモデル（先頭が既定）:
  -gemini      キー ✗  gemini-4-carbon, gemini-4-neon, gemini-4-hydrogen
  -openai      キー ✓  gpt-6.2-sol, gpt-6.3-astra, gpt-6-luna
設定        : ~/.config/cc-anymodel/config.toml
中継        : あり
claude      : ~/.local/bin/claude（2.1.358 (Claude Code)）
設定先      : ~/.cc-anymodel
```

実際の表示では、`~` の部分は絶対パスです。

### 起動する

```sh
cc-anymodel                                # 前回と同じ提供元とモデル
cc-anymodel -openai                        # 提供元の既定のモデル
cc-anymodel -gemini --model gemini-4-neon  # モデルを指定
cc-anymodel -openai -p "テストを追加して"  # 画面を開かずに実行
```

- 提供元の指定は**先頭でだけ**解釈します。`--model` の `opus`・`sonnet`・`haiku` は、提供元のモデルに読み替えます
- `-p` の実行は「前回の内容」を変えません。本体の Claude Code から呼び出して作業を任せるときに使えます
- 別々のターミナルで、違う提供元を同時に使えます
- `--help` と `--version` は `claude` に渡ります。cc-anymodel の説明は `cc-anymodel help` です
- cc-anymodel と同じ名前のコマンドを `claude` に渡すときは、`cc-anymodel -- status` のように `--` を付けます

### 終了する

`claude` と同じです。終了すると、中継も止まります。

### 会話を引き継ぐ

```sh
cc-anymodel handoff <会話名/ID>
cc-anymodel handoff <会話名/ID> -openai
```

例: `cc-anymodel handoff ログイン画面`、`cc-anymodel handoff WebAdmin update -gemini`

引き継ぐ会話は、会話名（一部でよい）か ID で指定します。会話名に空白があっても、引用符で囲まずにそのまま書けます。複数が該当したときは候補を表示して止まります。

引き継ぎ先は、提供元を付けなければ前回起動したものです。モデルは、どちらもその提供元の既定のものです。

実行前に内容を表示し、確認を求めます。

```text
引き継ぎ元  : ログイン画面のバリデーションを修正
              id 0199aaaa-bbbb-4ccc-8ddd-eeeeffff0000
作業フォルダ: /Users/me/dev/example-app
引き継ぎ先  : -openai / gpt-6.2-sol
コピー      : 3.4 MB（本体の会話は読むだけで、変更しません）
送信する量  : 約 151898 トークン（元の会話の直近の入力量）
会話の全体が openai に送られます。
続行しますか？ [y/N]:
```

## 引き継ぎで行うこと

1. 本体（`~/.claude`）から会話を探す（読み取り専用）
2. 確認のうえ、会話ファイルを `~/.cc-anymodel` へコピーする。本体の `CLAUDE.md`・skills・MCP の一覧と、提供元をまたげない思考の記録は除く
3. 元の作業フォルダで、コピーから枝分かれした新しい会話を開く

続きを送ると、読んだファイルやコマンドの出力を含む**会話全体**が、引き継ぎ先の提供元に送られます。長い会話ほど費用がかかります。コピーは残るので、同じ会話を何度でも引き継げます。

## アンインストール

```sh
cc-anymodel uninstall
```

削除するものと残すものの場所を表示し、`[y/N]` で確認します。`y` か `yes` を入力した場合だけ、CLI 本体と中継を削除します。設定、API キー、会話は残し、`claude` と `~/.claude` には触れません。動いている cc-anymodel は、先に終了してください。

## 注意事項

- 直結の提供元（`litellm` のないもの）では、API キーが Claude Code の環境変数（`ANTHROPIC_AUTH_TOKEN`）に入り、Claude Code が実行する Bash、hooks、MCP サーバーから読めます。中継を使う提供元では入りません。どちらの場合も、キーのファイルは同じ利用者のプログラムから読めます
- `--cloud`、`--teleport`、`--remote-control`、`ultrareview` など、Anthropic のサーバーに依存する機能は動作を保証できません
- Claude 以外のモデルでの動作は、Anthropic の[サポート対象外](https://code.claude.com/docs/en/llm-gateway)です
- 会話ファイルは公開された仕様ではないため、`handoff` は Claude Code の更新で動かなくなることがあります
- Z.ai、OpenRouter、Refuseless との本物の通信はまだ試していません

保証の範囲と確認したことの詳細は [docs/requirements.md](docs/requirements.md) にあります。

## 対応環境

| OS | 状態 |
| --- | --- |
| macOS | 動作確認済み |
| Linux（x86_64） | WSL の Ubuntu で動作確認済み |
| Windows（x86_64） | Windows 11 で動作確認済み。スマート アプリ コントロールがオンなら WSL の中で使う（下記） |

動作確認した環境:

- macOS / Claude Code 2.1.358 / 本物の OpenAI（`gpt-6.2-sol`）と Gemini（`gemini-4-carbon`）
- Windows 11 / 本物の Claude Code と、偽の OpenAI
- Windows 11 の WSL（Ubuntu 24.04）/ 本物の Claude Code と、偽の OpenAI

### Windows での使い方

- `~` は `%USERPROFILE%`（`C:\Users\<名前>`）です。設定、API キー、会話の場所は macOS と同じ並びです
- `claude` の実行中は `cc-anymodel.exe` も残り、`claude` と一緒に終わります。終了コードはそのまま返ります
- npm で入れた `claude.cmd` は使えません。間に `cmd.exe` が入り、引数や終了のしかたが変わるためです

**スマート アプリ コントロールがオンの場合**は、Windows では動きません。署名のない `cc-anymodel.exe` と、中継の Python が止められるためです。インストーラーはオンなら何も入れずに止まります。WSL の中のプログラムは止められないので、WSL で使ってください。

- Claude Code、uv、cc-anymodel を WSL の中に入れます（macOS、Linux と同じ手順）
- 設定、API キー、会話も WSL の中に置かれ、Windows 側とは別になります。`handoff` で探すのも、WSL の中の会話だけです
- Windows のフォルダは `/mnt/c/...` で開けます

## 開発とリリースのしかた（開発者向け）

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                # 偽の claude と一時 HOME を使う。通信しない
cargo test -- --ignored                   # 本物の claude と中継、偽の OpenAI。init の後で

# LiteLLM の版を上げるとき: relay/requirements.in を直してから
uv pip compile --universal --python-version 3.13 --generate-hashes --no-annotate --no-header relay/requirements.in -o relay/requirements.txt
```

1. `Cargo.toml` の `version` を上げる
2. main に push し、CI が通ることを確かめる
3. `git tag v<版> && git push origin v<版>`

タグを push すると、GitHub Actions（`release.yml`）が macOS 用、Linux 用、Windows 用をビルドし、`SHA256SUMS` と一緒に Release として公開します。

## ライセンス

[MIT](LICENSE)。中継に使う LiteLLM などは同梱せず、導入時に PyPI から取得します。それぞれのライセンスに従います。
