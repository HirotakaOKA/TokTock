# ログのどの値を加算するか

2026-12-19 に、TokTock で同じ応答を二度数えずに済む条件を調べた。Codex は応答ごとの記録があればそれを優先する。Claude Code は同じメッセージ ID の使用量を一度だけ採用する。入力のキャッシュは両者で計算方法が異なる。

## Codex CLI

[現行ソースの JSONL 例](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/history/src/tests.rs#L1084-L1118) では、外側の type が token_usage_record で、payload に応答 ID、スレッド、ターンと使用量が入る。[RolloutLine](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/history/src/lib.rs#L698-L708) の timestamp を使用する。

|確認した版|利用できる記録|数え方|
|---|---|---|
|[rust-v0.77.0](https://github.com/openai/codex/blob/112f40e91c12af0f7146d7e03f20283516a8af0b/codex-rs/protocol/src/protocol.rs#L848-L898)|event_msg 内の token_count。info.total_token_usage は累積、last_token_usage は最新の増分|累積が変わらなければ加算しない。最新分がなければ連続する累積値の差を使う|
|[rust-v0.172.0](https://github.com/openai/codex/blob/3d86e43b075adeba2193ec5c22ac92f55afd82e6/codex-rs/protocol/src/protocol.rs#L2599-L2644)|token_usage_record の usage は応答単位。この版の構造体には model がない|応答 ID を優先し、モデルが不明なら unknown とする|
|[main 8aedba0](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/src/state/session.rs#L264-L306)|model が追加された。turn_token_usage はターン、thread_token_usage はスレッドの累積|両方とも照合用。usage だけを加算する|

[保存条件](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/rollout/src/policy.rs) では新旧の記録が同じファイルに残り得る。[公式の再開テスト](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/tests/suite/token_usage_rollout.rs) の応答は120、80、30。スレッド累積は120、200、230で、合計は230になる。[Symphony の解説](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/docs/token_accounting.md) も累積と増分を区別している。

[公式の変換テスト](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/codex-api/src/sse/responses.rs#L1040-L1068) は、入力100、読み取り40、書き込み60、出力10、推論5で合計110。読み取りと書き込みは入力の内数、推論は出力の内数として扱う。入力を上回る内訳は異常として記録する。[コンテキストの再推定](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/src/session/mod.rs#L6667-L6707) では入力と出力がゼロでも total_tokens に値が入るため、総数だけの記録を利用量に加算しない。

[親履歴を含むケース](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/src/agent/control_tests.rs#L2981-L3117) では親と子の帰属を分ける。転記された同一応答は重複分を除く。[圧縮済み履歴](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/rollout/src/compression.rs#L63-L110) は .jsonl.zst もある。

## Claude Code

[セッションの保存方法](https://code.claude.com/docs/en/how-claude-code-works) と [SubagentStop の説明](https://code.claude.com/docs/en/hooks#subagentstop) によれば、標準の保存先は ~/.claude/projects/ で、子のログは subagents/ 以下にある。親が記録するタスク全体の統計は加算しない。

[公式 Python SDK のセッション処理](https://github.com/anthropics/claude-agent-sdk-python/blob/a1ee24436e8d3e16ef8ae070d48df18142621372/src/claude_agent_sdk/_internal/sessions.py#L1118-L1150) では、一度の応答から複数の assistant 行ができる。それぞれの行の uuid が異なっても message.id は共通する。message.id がないときの requestId による照合は、TokTock の暫定処理として扱う。

[SDK の usage 例](https://github.com/anthropics/claude-agent-sdk-python/blob/a1ee24436e8d3e16ef8ae070d48df18142621372/tests/test_message_parser.py#L414-L455) と [API の入力計算](https://platform.claude.com/docs/en/build-with-claude/prompt-caching) を照合した。通常入力100、キャッシュ読み取り2,000、作成500、出力50の合計は2,650。作成量の内訳は再加算しない。

## 実装上の判断と限界

- 新旧の記録が重なるときは応答 ID と累積区間、利用量、時刻を照合する。先頭の持ち越しや途中のリセットは、同じ期間に帰属すると判断できる分だけを使う。
- Claude の更新で出力が9から4に訂正されたら4を使う。確定の印と行順を優先し、コピー間では記録時刻も照合する。訂正順を示す正式な契約は確認できなかった。最大値を取る方法はこの例で5過大になる。
- 時刻のない応答はカレンダーに含めない。ファイルの更新時刻から利用日を作らない。モデル名を前の応答から引き継がない。
- Cloud の標準保存先に利用者の実ログはなかった。ここで検証したのは上記の公開コード、公開テストとその形に合わせた合成例。利用者の版、出力設定、実際の更新順は未確認。異なる形を見つけたら、本文を除いた項目名と合成例で再現してから対応する。
