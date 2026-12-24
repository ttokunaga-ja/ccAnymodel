# claudeSwitch

Claude Code を、本体の設定に触れずに別の提供元（Z.ai / OpenRouter / Refuseless / OpenAI）のモデルで動かす CLI ツールです。[codexSwitch](https://github.com/ttokunaga-ja/codexSwitch) の Claude Code 版です。

> **非公式ツールです。** Anthropic とは無関係で、Anthropic による承認・保証はありません。

**状態: 要件の確認中。まだ実装はありません。** 要件は [docs/requirements.md](docs/requirements.md) にあります。

## 目指す使い方

`claude` を `claude-switch` に置き換えると、同じ引数のまま別の提供元で動きます。

```sh
claude        --dangerously-skip-permissions     # 本体（Claude のサブスク）
claude-switch --dangerously-skip-permissions     # 前回と同じ提供元
claude-switch -openai --dangerously-skip-permissions
claude-switch -openai -p "テストを追加して" --output-format json
```

```text
~/.claude        → 本体の Claude Code   ← 触らない
~/.claude-switch → claude-switch 用
```
