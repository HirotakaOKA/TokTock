# ログのどの値を加算するか

2026-12-19 に、TokTock で同じ応答を二度数えずに済む条件を調べた。Codex は応答ごとの記録があればそれを優先する。Claude Code は同じメッセージ ID の使用量を一度だけ採用する。入力のキャッシュは両者で計算方法が異なる。

## Codex CLI

[現行ソースの JSONL 例](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/history/src/tests.rs#L1084-L1118) では、外側の type が token_usage_record で、payload に応答 ID、スレッド、ターンと使用量が入る。[RolloutLine](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/history/src/lib.rs#L698-L708) の timestamp を使用する。

|確認した版|利用できる記録|数え方|
|---|---|---|
|[rust-v0.77.0](https://github.com/openai/codex/blob/112f40e91c12af0f7146d7e03f20283516a8af0b/codex-rs/protocol/src/protocol.rs#L848-L898)|event_msg 内の token_count。info.total_token_usage は累積、last_token_usage は最新の増分|累積が変わらなければ加算しない。最新分がなければ連続する累積値の差を使う|
|[rust-v0.172.0](https://github.com/openai/codex/blob/3d86e43b075adeba2193ec5c22ac92f55afd82e6/codex-rs/protocol/src/protocol.rs#L2599-L2644)|token_usage_record の usage は応答単位。この版の構造体には model がない|応答 ID を優先し、同じスレッドとターンの指定からモデル名を取れたときは出典を区別する|
|[main 8aedba0](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/src/state/session.rs#L264-L306)|model が追加された。turn_token_usage はターン、thread_token_usage はスレッドの累積|両方とも照合用。usage だけを加算する|

[保存条件](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/rollout/src/policy.rs) では新旧の記録が同じファイルに残り得る。[公式の再開テスト](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/tests/suite/token_usage_rollout.rs) の応答は120、80、30。スレッド累積は120、200、230で、合計は230になる。[Symphony の解説](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/docs/token_accounting.md) も累積と増分を区別している。

[公式の変換テスト](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/codex-api/src/sse/responses.rs#L1040-L1068) は、入力100、読み取り40、書き込み60、出力10、推論5で合計110。読み取りと書き込みは入力の内数、推論は出力の内数として扱う。入力を上回る内訳は異常として記録する。[コンテキストの再推定](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/src/session/mod.rs#L6667-L6707) では入力と出力がゼロでも total_tokens に値が入るため、総数だけの記録を利用量に加算しない。

[親履歴を含むケース](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/src/agent/control_tests.rs#L2981-L3117) では親と子の帰属を分ける。転記された同一応答は重複分を除く。[圧縮済み履歴](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/rollout/src/compression.rs#L63-L110) は .jsonl.zst もある。

## Claude Code

[セッションの保存方法](https://code.claude.com/docs/en/how-claude-code-works) と [SubagentStop の説明](https://code.claude.com/docs/en/hooks#subagentstop) によれば、標準の保存先は ~/.claude/projects/ で、子のログは subagents/ 以下にある。親が記録するタスク全体の統計は加算しない。

[公式 Python SDK のセッション処理](https://github.com/anthropics/claude-agent-sdk-python/blob/a1ee24436e8d3e16ef8ae070d48df18142621372/src/claude_agent_sdk/_internal/sessions.py#L1118-L1150) では、一度の応答から複数の assistant 行ができる。それぞれの行の uuid が異なっても message.id は共通する。message.id がないときの requestId による照合は、TokTock の暫定処理として扱う。

[SDK の usage 例](https://github.com/anthropics/claude-agent-sdk-python/blob/a1ee24436e8d3e16ef8ae070d48df18142621372/tests/test_message_parser.py#L414-L455) と [API の入力計算](https://platform.claude.com/docs/en/build-with-claude/prompt-caching) を照合した。通常入力100、キャッシュ読み取り2,000、作成500、出力50の合計は2,650。作成量の内訳は再加算しない。

## 実際の CLI が書き出す形式

[Codex の応答テスト](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/core/tests/common/responses.rs#L885-L942) と [Claude のストリーミング仕様](https://platform.claude.com/docs/en/build-with-claude/streaming) を基に固定の応答を用意した。`scripts/native_logs.py` のログ生成試験では、外部通信を遮断し、Linux 版と Wine 10 上の Windows x64 版の CLI にローカルサーバーから1応答ずつ返した。外部のモデルを呼び出さず、利用者の設定や認証情報も渡していない。

- Codex CLI 0.172.0-alpha.2 では、`token_usage_record` と `token_count` がそれぞれ1行あった。前者にモデル名はなかった。`session_meta.id` と `thread_id`、`turn_context.turn_id` と応答の `turn_id` が一致したため、ターンの指定を使った。合計は110。
- Claude Code 2.1.353 は2つのテキストブロックを、同じメッセージ ID の `assistant` 2行として保存した。合計は2,650。`api-request` とその `-route`、`-blob`、`-shape`、`atis-latch`、`cost-state` は応答を表さないため除いた。
- Linux と Wine で作成した2組のログを、Linux 版と Windows 版の TokTock でそれぞれ集計した。4通りとも再起動後と全件検査後に2応答、2,760トークンだった。TokTock の保存先で検査用の入力文、応答文、仮の認証値、一時ディレクトリのパスを探したが、UTF-8 と UTF-16LE のどちらでも見つからなかった。

Windows 版 Codex は、Wine 上でインストール ID を新規作成する際にロックエラー（OS エラー33）で止まった。[Codex の再利用テスト](https://github.com/openai/codex/blob/8aedba0c4f5e0f52abb8e49388d9cc8b1f84ec1e/codex-rs/runtime-agent-instance/src/installation_id.rs#L116-L143) に従い、一時フォルダーに試験ごとに異なる UUID を用意すると実行できた。この手順は検査用の環境に限ったもの。利用者のインストール ID は参照も変更もしていない。

## 実装上の判断と限界

- 新旧の記録が重なるときは応答 ID と累積区間、利用量、時刻を照合する。累積位置が欠ける場合は、同一セッション、同じリセット区間で合計と出力が等しい候補を探す。時刻が双方にあれば前後5秒以内に限定し、最も近い記録を1対1で対応させる。確定できない重複分は保留し、診断に件数と量を示す。この5秒は TokTock 独自の仮定で、提供元の保証はない。
- セッション ID が分からない場合、ファイルをまたいだ累積の照合はしない。セッション一覧には出さず、診断に件数を示す。先頭の累積が最新の増分を上回るときは最新分だけを加える。先頭に累積しかない場合は、開始条件が分からなければ partial として扱う。
- Claude の更新で出力が9から4に訂正されたら4を使う。stop_reason のある記録と、欠損が少ない記録を優先する。同じファイルで同条件なら後の行を採り、コピー間では記録時刻も照合する。requestId に複数の message.id が対応するときは、ID のある個々の応答を残し、requestId だけの行は保留する。訂正順を示す正式な契約は確認できなかった。最大値を取る方法はこの例で5過大になる。
- 時刻のない応答はカレンダーに含めない。ファイルの更新時刻から利用日を作らない。
- Codex は応答のモデル名を優先する。`token_usage_record` に名前がない場合に限り、スレッドとターンの両方が一致する `turn_context` の指定を使う。旧形式の `token_count` はターン ID がない場合も進行中のターンを参照する。ターンの開始・終了・中断時には指定を消す。根拠がなければ `unknown` のままにする。
- ターンの指定は、サービス側で実際に使ったモデルの保証にはならない。該当する応答は `turn_model_events` に数え、品質は `derived` または `partial` とする。
- Cloud の標準保存先に利用者の実ログはなかった。利用者の版、出力設定、実際の更新順は未確認。異なる形を見つけたら、本文を除いた項目名と合成例で再現してから対応する。
