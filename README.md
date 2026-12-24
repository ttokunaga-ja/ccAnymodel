# ccAnymodel

**Claude Code を別の提供元のモデルで動かす非公式 CLI** です。本体の設定には触れません。提供元は Z.ai / OpenRouter / Refuseless / OpenAI です。

Run Claude Code on other model providers. Unofficial; not affiliated with Anthropic.

[codexSwitch](https://github.com/ttokunaga-ja/codexSwitch) の Claude Code 版です。

> **非公式ツールです。** Anthropic とは無関係で、Anthropic による承認・保証はありません。

**状態: 要件は承認済み。まだ実装はありません。** 要件は [docs/requirements.md](docs/requirements.md) にあります。

## 目指す使い方

`claude` を `cc-anymodel` に置き換えると、同じ引数のまま別の提供元で動きます。

```sh
claude        --dangerously-skip-permissions     # 本体（Claude のサブスク）
cc-anymodel --dangerously-skip-permissions     # 前回と同じ提供元
cc-anymodel -openai --dangerously-skip-permissions
cc-anymodel -openai -p "テストを追加して" --output-format json
```

```text
~/.claude        → 本体の Claude Code   ← 触らない
~/.cc-anymodel → cc-anymodel 用
```
