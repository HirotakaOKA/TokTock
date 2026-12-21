# アカウント使用量の公式仕様と実測

## Codex App Server

- `account/usage/read` は Codex サービスにログインした状態で、累計トークン数、最多日のトークン数、最長ターンの秒数、継続日数、日別の `dailyUsageBuckets` を返す。サマリーの各値と日別配列は nullable。集計側のキャッシュやトークンの数え方はサービスが決める。`account/rateLimits/read` は利用枠の消費率、期間とリセット時刻を返す。 [App Server の公開仕様](https://learn.chatgpt.com/docs/app-server#7-token-usage-chatgpt) [集計の実装](https://github.com/openai/codex/pull/25344)
- Windows で生成した 0.145.0 の App Server スキーマでは `account/usage/read` の引数はない。0.179.0 では省略可能な `threadId` と `threadUsage` がある。`threadId` を渡すとアカウント集計の代わりにスレッドの推定クレジット、任意の金額、利用内訳を照会する。`account/rateLimits/read` の `threadId` はそのスレッドのプロバイダー選択に使う。 [0.179.0 の App Server プロトコル](https://github.com/openai/codex/tree/rust-v0.179.0/codex-rs/app-server-protocol/schema/typescript/v2)
- 現在の TokTock の利用枠読み取りは `accountSession/list` と `account/read` の応答からアカウントを照合する。手元の 0.145.0 は `accountSession/list` を受け付けず、0.179.0 はセッション一覧とワークスペース情報を返した。 [利用枠クライアント](../../../src/quota/client.rs)

## Codex Cloud

- Codex Cloud は Codex の利用枠の対象。アカウントトークン集計への包含、個人が履歴タスク別やモデル別のトークン数を取得できる API は公開資料から確定できなかった。Cloud 上の新規タスクは公式 CLI の `codex exec --cloud --json` で作成できる。 [Codex の利用枠](https://help.openai.com/en/articles/11369540-using-codex-with-your-chatgpt-plan) [Cloud 対応の CLI リリース](https://github.com/openai/codex/releases/tag/rust-v0.175.0)
- CLI 0.175.0 の実装では Cloud JSONL の `turn.completed.usage` は受信したスレッド累計。使用量通知が届かないと全項目がゼロになるため、全ゼロのイベントは測定値の欠損と区別できない。 [CLI の実装](https://raw.githubusercontent.com/openai/codex/rust-v0.175.0/codex-rs/exec/src/event_processor_with_jsonl_output.rs#L110)

## ChatGPT の通常チャット

- 対象プランでは高推論チャットと Codex が利用枠を共有する。Instant のテキストチャットは共有枠を消費しない。通常チャットが `account/usage/read` に含まれるかは公開資料に記載がない。個人向けデータエクスポートは会話履歴を提供するが、各チャットの正確なトークン数は公開仕様で保証されない。 [共有利用枠](https://help.openai.com/en/articles/20001625-understanding-chatgpt-and-codex-shared-usage-limits) [データエクスポート](https://help.openai.com/en/articles/7260999-exporting-your-chatgpt-history-and-data)
- Enterprise/Edu の管理用 Analytics API や Compliance Platform は権限と対象範囲が異なる。Enterprise/Edu の Personal Analytics で表示する一部のチャット別使用量は推定値。API Platform の使用量は API 組織・プロジェクト単位。 [Analytics API](https://learn.chatgpt.com/docs/enterprise/analytics-api) [Compliance Platform](https://help.openai.com/en/articles/9261474-openai-compliance-platform-for-enterprise-and-edu-customers) [Personal Analytics](https://help.openai.com/en/articles/20001478-reviewing-work-and-codex-usage-and-using-personal-analytics-in-chatgpt-desktop) [API Platform の使用量](https://help.openai.com/en/articles/10478918-reviewing-api-usage-and-costs)

## 2026-12-20 の実測

Windows の公式 CLI 0.179.0 を別ディレクトリに用意し、保存済みの公式ログインを利用した。集計と週次利用枠は両方読めた。実アカウントの絶対トークン数、識別子、会話やタスクの ID は記録から省く。

| ケース | 観測 | アカウントトークンの差 | 週次利用枠の差 |
| --- | --- | --- | --- |
| A. Codex CLI | ローカルの一時セッション完了。入力 27,495、出力 5。`threadId` の応答では `threadUsage` が null。直後および約 65 秒後まで再読。 | 累計と当日値で変化なし。反映有無は未確定。 | 消費率とリセット時刻に変化なし。整数表示の分解能では判定不能。 |
| B. Codex Cloud | 公式 CLI の Cloud セッション完了。JSONL の使用量は全項目がゼロで、実数は不明。`threadId` の応答では `threadUsage` が null。直後および約 65 秒後まで再読。 | 累計と当日値で変化なし。反映有無は未確定。 | 消費率とリセット時刻に変化なし。整数表示の分解能では判定不能。 |

測定は短い合成プロンプトを使い、アカウントに意図的な負荷を追加しなかった。A と B の観測範囲では集計遅延や集計対象を確定できない。Cloud の全ゼロのイベントや `threadUsage` の null を、タスクでトークンが消費されなかった証拠には使えない。

## 2026-12-21 の通常チャット実測

ログイン後、ChatGPT Web のアカウント設定と公式 Codex App Server 0.179.0 の `account/read` を照合し、同じメールアドレスであることを確認した。別々の新規チャットで GPT-6.2 Sol の「即時」（Instant）と「高い」（高推論）を選び、同じ短い合成メッセージを各1回送信して応答完了を確認した。各ケースでは同じ App Server プロセスで `account/usage/read` と `account/rateLimits/read` を送信前に取得し、完了確認の約4秒後、20秒後、60秒後に再取得した。

| モード | 送信前／送信／完了確認（UTC） | 累計トークン差 | 当日バケット（2026-12-21）のトークン差 | Codex 週次利用枠の差 |
| --- | --- | ---: | ---: | --- |
| Instant（6.2 Sol 即時） | 12:22:29／12:22:44／12:22:54 | +244,120 | +244,120 | 0 ポイント。リセット時刻は同じ。 |
| 高推論（6.2 Sol 高い） | 12:24:12／12:24:32／12:24:38 | 0 | 0 | 0 ポイント。リセット時刻は同じ。 |

表は送信前との差。両モードとも3回の再取得で差は同じで、当日より前の日別値と日別バケットの構成に変化はなかった。利用枠は応答に存在した 10,080 分の Codex 枠を比較した。

Instant の増分には、並行した Codex 利用やサービス側で遅れて反映された使用量が含まれ得る。今回の比較で、増分を特定チャットに帰属させることはできない。高推論のトークン差 0 は60秒間の観測結果。利用枠の差 0 ポイントも、整数パーセント表示で変化を観測しなかったことを示す。通常チャットのトークン集計への包含と、各送信の共有利用枠への反映は未確定とする。
