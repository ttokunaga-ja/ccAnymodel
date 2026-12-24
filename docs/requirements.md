# ccAnymodel 要件

- 状態: **承認済み（2026-12-24）**。全段階を実装済み。Windows ネイティブは 2026-12-24 に対象へ追加した。macOS、Linux（WSL）、Windows で偽の提供元を相手に、macOS では本物の OpenAI と Gemini でも試験した。受入条件 10（無料クレジットからの消費）と、直結の3社との本物の通信は未検証
- 作成: 2026-12-24
- 確認した版: Claude Code 2.1.357 / codexSwitch 0.2.6

「確認済み」は実際に動かしたか一次資料で確かめたもの、「未検証」は実装時に確かめるものです。

## 1. 目的

1. `claude` を `cc-anymodel` に置き換えるだけで、同じ引数のまま別の提供元のモデルを使える
2. 本体の Claude Code（Claude のサブスク）に影響を与えない
3. codexSwitch と同じ感覚で操作できる
4. 本体の Claude Code から `cc-anymodel -openai -p ...` を呼び、実装などを任せられる

主な用途は、ChatGPT Pro / Business の利用者向け API クレジットを Claude Code で使うことです。このクレジットは [API キー経由の Codex を対象にしていません](https://help.openai.com/en/articles/20001626-api-credits-benefit-for-eligible-chatgpt-subscriptions)。

### 対象外

- Claude Code 本体の改変・同梱
- Claude のサブスクのログイン情報の読み取り・保存・中継、複数アカウントの切替
- ChatGPT のサブスクのログインを API の代わりに使うこと
- GUI、複数の提供元をまたぐ自動切替

## 2. 保証の範囲

「すべて動作」を、検証できる3段階に分けます。

| 段階 | 内容 | 扱い |
|---|---|---|
| **A. 呼び出し** | 引数、標準入出力、終了コード、シグナル、端末操作、作業フォルダ | **保証する。** 例外は 3.3 の予約語だけ |
| **B. 手元の機能** | ファイル編集、Bash、MCP、hooks、skills、サブエージェント、`-p`、`--resume`、`--worktree` | 提供元ごとの受入試験に通ったものを「対応」とする |
| **C. Anthropic のサーバーに依存する機能** | `--cloud`、`--teleport`、`--remote-control`、`ultrareview`、`setup-token` など | **保証できない。** 引数はそのまま渡し、Claude Code のエラーを表示する |

- C はツール側では補えません。たとえば Remote Control は、接続先が Anthropic 以外だと Claude Code が無効にします
- モデルの回答の品質と、Claude 以外のモデルの動作は保証しません。Anthropic も [サポート対象外](https://code.claude.com/docs/en/llm-gateway) としています

## 3. コマンド

### 3.1 起動（`claude` と同じ）

```text
cc-anymodel [-<提供元>] [--model <MODEL>] [claude の引数...]
```

| ID | 要件 |
|---|---|
| C-1 | 解釈しない引数は、順序も値も変えずに `claude` へ渡す。引数の一覧を持たず、将来増えた引数もそのまま通す |
| C-2 | 提供元の指定は**先頭でだけ**解釈する。`-p "-openai"` のような値を誤認しない |
| C-3 | 提供元の指定がなければ、前回と同じ提供元とモデルを使う。前回がなければ `init` を案内して 0 以外で終わる |
| C-4 | 提供元を指定し、モデルを指定しなければ、その提供元の既定モデルを使う |
| C-5 | `--model opus` / `sonnet` / `haiku` は、提供元のモデルに読み替える |
| C-6 | `-p` の実行では「前回の内容」を更新しない（自動実行が手動の既定を変えないため） |
| C-7 | 別々の端末で、違う提供元を同時に使える |
| C-8 | cc-anymodel 自身の表示は標準エラーに出し、`--output-format json` の出力に混ぜない |

### 3.2 管理（codexSwitch と同じ）

| コマンド | 動作 | codexSwitch との違い |
|---|---|---|
| `init` | 設定を作り、API キーを尋ね、必要なら中継を入れる。最初は OpenAI と Gemini。`init -zai` などで用意済みの提供元を足す。何度実行しても安全 | 最初の提供元が違う（codex-anymodel は Claude と Gemini） |
| `status` | 提供元、既定モデル、キーの有無、`claude` の場所と版を表示する | 起動中かどうかは表示しない（複数同時に使えるため） |
| `handoff <会話名/ID> [-提供元]` | 本体の会話をコピーし、別の提供元で続ける。確認を求める | 起動するのはアプリではなく端末上の Claude Code |
| `version` | 今の版と、最新かどうかを表示する | 同じ |
| `update` | cc-anymodel **だけ**を最新のリリースに更新する。Claude Code 本体は更新しない | 同じ |
| `uninstall` | 対象を表示し、確認してから削除する | 本体に加えて、自分で入れた中継も削除する |
| `help` | cc-anymodel の説明を表示する | 同じ |

共通の `--config <PATH>` と `$CC_ANYMODEL_CONFIG` も先頭で受け付けます。

### 3.3 予約語

`claude` と codexSwitch の両方に合わせると、次だけが衝突します。

| 入力 | 動作 | `claude` 側を使う方法 |
|---|---|---|
| `cc-anymodel update` | cc-anymodel を更新。提供元の指定の後ろに書いたときは、本体を誤って更新しないようエラーにする | `claude update` または `cc-anymodel -- update` |
| `init` `status` `handoff` `version` `uninstall` `help` が**最初の語** | 管理コマンド | `cc-anymodel -- status`（1語のプロンプトとして渡す） |
| `--version` `-v` `--help` `-h` | **`claude` に渡す** | — |
| `-V` | cc-anymodel の版 | — |

`claude` の実在のコマンドと衝突するのは `update` だけです（2.1.357 で確認済み）。先頭の `--` は cc-anymodel が取り除きます。

## 4. 本体への影響をなくす

| これまでの課題 | 要件 |
|---|---|
| 設定・履歴の混在 | **I-1** `CLAUDE_CONFIG_DIR=~/.cc-anymodel` で起動する。`~/.claude` と `~/.claude.json` には書き込まない。読むのは `handoff` だけ |
| 接続先の漏れ | **I-2** 環境変数は起動するプロセスにだけ渡す。シェルの設定や `settings.json` には書かない |
| 親の設定の引き継ぎ | **I-3** 親から受け継いだ接続先・認証・モデル指定の環境変数は、消してから設定し直す（親の `CLAUDE_CODE_SUBAGENT_MODEL=sonnet` などが残らないようにする） |
| Claude Code 本体の共有 | **I-4** `DISABLE_AUTOUPDATER=1` で起動し、cc-anymodel の利用中に本体を自動更新しない。`claude_bin` で別の版を指定できる |
| リポジトリの設定による接続先の変更 | **I-5** `.claude/settings*.json` の `env` などが接続先や認証を上書きする場合は、起動前に止めて該当ファイルを示す |
| 作業フォルダの共有 | **I-6** 既定は `claude` と同じ動作（今のフォルダを編集）。分けるときは `claude` の `--worktree` をそのまま使う |
| 別端末での中継の起動 | **I-7** 中継は必要なときに自動で起動・終了する。利用者は意識しない |
| 文脈長の誤認 | **I-8** モデル一覧に文脈長を持ち、`CLAUDE_CODE_MAX_CONTEXT_TOKENS` を自動で設定する |
| 費用表示の誤り | **I-9** 費用は提供元の管理画面で確認するものとする。`--max-budget-usd` を使うときは、正しく効かない可能性を標準エラーに出す |
| サンドボックスによる停止 | **I-10** 書き込みや通信を拒否されたら、原因と必要な許可を表示する。親の設定は自動で変えない |

**残る共有:** 今のフォルダのファイルと、リポジトリ内の `CLAUDE.md`・設定は `claude` と同じように使います。これを切り離すと「置き換えるだけで動く」を満たせません。

**引き継がないもの:** 本体の `~/.claude` にある `CLAUDE.md`、skills、MCP、ログインは使いません。本体の委譲ルールを子が読んで再委譲するのを防ぐためです。必要なものは `cc-anymodel mcp add ...` などで追加します。

## 5. 提供元

提供元とモデルは設定ファイルのデータであり、コードには書かない。LiteLLM が対応する提供元と、Anthropic 互換の接続先なら、設定だけで追加できる。

| 用意済みの指定 | 接続方法 | 接続先 | 根拠 |
|---|---|---|---|
| `-openai`（最初から） | **中継**（Messages → Responses に変換） | OpenAI API | [LiteLLM](https://docs.litellm.ai/docs/anthropic_unified/messages_to_responses_mapping) |
| `-gemini`（最初から） | **中継** | Gemini API | [モデル](https://ai.google.dev/gemini-api/docs/models)、[LiteLLM](https://docs.litellm.ai/docs/providers/gemini) |
| `-zai` | 直結 | `https://api.z.ai/api/anthropic` | [公式](https://docs.z.ai/devpack/tool/claude) |
| `-openrouter` | 直結 | `https://openrouter.ai/api` | [公式](https://openrouter.ai/docs/cookbook/coding-agents/claude-code-integration)。動作保証は Anthropic 提供分のみ |
| `-refuseless` | 直結 | Anthropic 互換の `/v1/messages` | [公式](https://docs.refuseless.com/api/messages) |

- P-1 提供元の違いは「接続先・認証・直結か中継か・モデル一覧」のデータで表し、提供元ごとの分岐を作らない
- P-2 変換は自作せず LiteLLM に任せる。版を固定し、専用の環境に入れる。依存関係はすべてハッシュで固定し、導入には `uv` を使う
- P-3 直結の提供元だけを使う人には、LiteLLM も Python も求めない
- P-4 `init` は、最初に OpenAI と Gemini を設定する。既にある設定は書き換えず、足りない提供元だけを足す

### 中継とキーの安全

- S-1 中継は `127.0.0.1` だけで待ち受け、起動ごとの使い捨てトークンを要求する
- S-2 中継を使う提供元のキーは中継だけに渡し、Claude Code とその Bash からは見えないようにする
- S-3 直結の提供元では、キーが Claude Code の環境に入る。この違いを README に書く
- S-4 キーは `~/.config/cc-anymodel/<提供元>.key`（0600。Windows では利用者のフォルダの権限に従う）に置く。`key_file` で codexSwitch のキーファイルも指定できる
- S-5 キーをログ、`status`、エラーに表示しない
- S-6 OpenAI には応答を保存しない指定（`store: false`）で送り、Claude Code の端末識別子は送らない

## 6. インストールとアンインストール

```sh
curl -fsSL https://raw.githubusercontent.com/ttokunaga-ja/ccAnymodel/main/install.sh | sh   # macOS、Linux、WSL
irm https://raw.githubusercontent.com/ttokunaga-ja/ccAnymodel/main/install.ps1 | iex         # Windows（PowerShell）
cc-anymodel uninstall
```

- D-1 `~/.local/bin/cc-anymodel` に入れる。macOS は Apple シリコンと Intel の共用、Linux は x86_64 の静的リンク、Windows は x86_64 で追加のランタイムが要らない exe。`SHA256SUMS` と照合してから置く
- D-2 `claude` のファイル・リンク・別名は変更しない。`claude` がなければ、入れ方を案内して止まる
- D-3 `uninstall` は実行ファイルと、自分で入れた中継だけを削除する。設定・キー・会話は残し、場所を表示する
- D-4 アンインストール後、`claude` の動作と `~/.claude` は導入前と変わらない
- D-5 スマート アプリ コントロールがオンの Windows には入れず、WSL での使い方を案内する。中継の Python も止められるため、cc-anymodel だけを別の形にしても動かない

## 7. 実装方針

- Rust の単一バイナリ。codexSwitch の構成（設定、更新、アンインストール、配布）に揃える
- macOS と Linux では、`claude` へ `exec` で切り替わる。端末操作、シグナル、終了コードが `claude` そのものになる
- Windows には `exec` がないため、cc-anymodel が `claude` の終了を待つ。同じ端末と入出力を渡し、Ctrl-C は `claude` に任せ、終了コードをそのまま返す。cc-anymodel が強制終了されたら `claude` も終わらせる
- Windows で起動するのは `claude.exe` だけ。npm の `claude.cmd` は間に `cmd.exe` が入り、引数と終了のしかたを保証できない
- 中継は `claude` の終了を見届けて止まる。macOS と Linux ではプロセス ID、Windows では cc-anymodel が開いたままにする入力で判断する
- 中継の場所は `~/.local/share/cc-anymodel/relay`、Windows では `%LOCALAPPDATA%\cc-anymodel\relay`
- OS による違いは `src/os.rs` にまとめる

## 8. 受入条件

| # | 条件 | 対象 |
|---|---|---|
| 1 | 記録用の偽 `claude` で、空文字・空白・改行・日本語・未知の引数が1バイトも変わらず届く | C-1, C-2 |
| 2 | 標準入力、標準出力、終了コード、Ctrl-C、Ctrl-Z（Windows を除く）、画面サイズ変更が `claude` と同じ | 保証 A |
| 3 | `claude --help` にある全コマンドが、`update` を除いてそのまま届く | 3.3 |
| 4 | 起動・更新・削除の前後で、`~/.claude` と `~/.claude.json` を cc-anymodel が変更していない | I-1, D-4 |
| 5 | 本体の Claude Code から呼んでも、親の接続先・認証・モデルが子に残らず、親も変わらない | I-2, I-3 |
| 6 | 2つの端末で違う提供元を同時に使える | C-7 |
| 7 | 提供元ごとに、ファイル編集、複数ターンのツール呼び出し、並列ツール、サブエージェント、`--resume` が完走する | 保証 B |
| 8 | `claude` の正常終了・強制終了のどちらでも、中継が残らない | I-7 |
| 9 | Claude Code の環境変数とログに、中継を使う提供元のキーがない | S-2, S-5 |
| 10 | OpenAI の管理画面で、無料クレジットから消費されている | 目的 |

7 と 10 は実際のキーが必要で、少額の消費を伴います。

## 9. 確認の状況

**確認済み**（ダミーのローカルサーバーを使用）

- `CLAUDE_CONFIG_DIR` と接続先を変えて起動しても、本体の `settings.json` と `CLAUDE.md` は変わらない
- 子の履歴と設定は別のフォルダに入り、本体の共通指示は送信内容に含まれない
- `--model sonnet` が、指定した別のモデル名に読み替えられる
- `--dangerously-skip-permissions`、`-p`、`mcp list` が動く
- `-openai`（本物の LiteLLM 1.116.0rc1 と偽の OpenAI）: ツール呼び出しの往復、思考の引き継ぎ、`--effort`、残高切れの表示。`claude` を強制終了しても中継は残らない。中継の起動は 3〜4 秒（初回は約 10 秒）
- 本物の OpenAI（`gpt-6.2-sol`、macOS、`-p`）: ファイル編集、複数ターンのツール呼び出し、並列ツール、サブエージェント、`--resume`、WebSearch が完走する。会話の記録と中継のログにキーは残らない
- 本物の Gemini（`gemini-4-carbon`、macOS、`-p`）: ファイルの作成と読み取りが完走する
- 公開したリリースの `install.sh`、`update`、`uninstall`（macOS と WSL）。前後で本体の設定と `claude` は変わらない。リリースの公開直後は、`update` が数分ほど前の版を最新とみなすことがある
- Windows 11（ネイティブ、本物の Claude Code と LiteLLM、偽の OpenAI）: ツール呼び出しの往復、残高切れの表示、対話画面の起動。Ctrl-C は起動したプログラムにだけ届き、その終了コードが返る。cc-anymodel を強制終了すると、`claude` も中継も残らない
- `--bg` の会話は `claude` の終了後も続き、中継が先に止まるため、中継を使う提供元では拒否する
- `claude` は作業フォルダ直下の `.claude/settings*.json` だけを読む（`-p` で確認）。`--worktree` はリポジトリ直下の設定を持ち込みうるため、I-5 の確認は最上位まで行う
- `handoff`: 本体の会話の写しを `--resume` で開くと、ツールの呼び出しと結果を含む全体が別の提供元に届く。本体の共通指示と思考の署名は含まれない（偽の OpenAI で確認）
- `-zai` のような指定は `claude` には存在しない

**未検証**

- 直結の3社との本物の通信。`-openai` の無料クレジットからの消費、画像の入力
- `handoff` の、画面での続きと巨大な会話（数百 MB）
- `CLAUDE_CODE_MAX_CONTEXT_TOKENS` が中継のモデルに効くこと

## 10. 決定事項と未決事項

決定（2026-12-24）

1. `cc-anymodel update` は cc-anymodel だけを更新する。Claude Code 本体は `claude update` で更新する
2. 本体の skills・MCP・`CLAUDE.md` は引き継がない
3. 名称は `cc-anymodel`（リポジトリは `ccAnymodel`）とする。README、`help`、GitHub の説明に「Claude Code を別の提供元のモデルで動かす非公式 CLI」と書く
4. codexSwitch も `codex-anymodel`（リポジトリは `codexAnymodel`）に改名し、保存場所も `~/.codex-anymodel` などに変える。以前の設定と会話は自動では引き継がない。この文書の「codexSwitch」は改名前の 0.2.6 を指す
5. 既存の「AnyModel」と名前が近いことは承知のうえで、この名称を使う。README に無関係であることを書く
6. 提供元とモデルは設定ファイルのデータにし、特定のモデルに依存しない。`init` の最初の提供元は、cc-anymodel が GPT と Gemini、codex-anymodel が Claude と Gemini

### codexSwitch と揃えるもの

提供元の指定（`-gemini` など）、管理コマンド、キーファイルの形式、`~/.config/<コマンド名>/config.toml` の書き方、中継（`relay/`）を揃える。コードの共有ライブラリは作らない。接続の形式（Messages と Responses）と起動するもの（端末の CLI とデスクトップアプリ）が違い、共通部分が小さいため。

## 11. 進め方

1. 直結の提供元で、起動・分離・管理コマンド（受入条件 1〜6）
2. `-openai` と中継（7〜10）
3. 配布（`install.sh`、`update`、`uninstall`、リリース）
4. `handoff`
