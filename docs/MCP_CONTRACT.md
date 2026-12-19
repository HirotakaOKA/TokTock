# MCP から使用量を読む

TokTock の MCP サーバーは、最後に収集した値をローカルの SQLite から読みます。画面を閉じても使えます。値を更新するには、画面を起動しておくか、別途 `.\toktock.exe scan` を実行してください。

## Windows での登録

展開先で PowerShell を開き、まず DB を作ります。`$exe` には実行ファイルの絶対パスが入ります。

```powershell
$exe = (Resolve-Path .\toktock.exe).Path
& $exe scan
& $exe doctor
```

使っているクライアントにだけ登録してください。すでに同名の登録がある場合は、その内容を先に確認します。

**Codex CLI**

```powershell
codex mcp add toktock -- $exe mcp
codex mcp list
```

**Claude Code**

利用するプロジェクトのフォルダーに移動し、同じ PowerShell で実行します。`--scope local` でこのプロジェクトの自分用の設定に登録します。

```powershell
claude mcp add --transport stdio --scope local toktock -- $exe mcp
claude mcp get toktock
```

`--home` で保存先を変えた場合は、初回は `& $exe --home "C:\TokTockData" scan` で収集し、登録コマンドの `--` 以降は `$exe --home "C:\TokTockData" mcp` にします。登録後にフォルダーを移した場合は、クライアントの実行パスも更新してください。削除は `codex mcp remove toktock` または `claude mcp remove --scope local toktock` です。

[Codex の設定手順](https://learn.chatgpt.com/docs/extend/mcp?surface=cli) と [Claude Code の設定手順](https://code.claude.com/docs/en/mcp) を参照しました。Codex CLI 0.172.0-alpha.2 と Claude Code 2.1.353 で上記の登録と削除を試しました。Linux 版どうし、Wine 10 上の Windows 版どうしで5つのツールを実行し、集計結果を照合しました。

Claude Code には外部通信を遮断した環境で、[ストリーミング仕様](https://platform.claude.com/docs/en/build-with-claude/streaming) に沿った合成応答を返しました。クライアントが実際に送った照会と、その結果を検査しています。Windows 実機と外部の AI モデルを使った試験は行っていません。

## クライアントに渡す情報

サーバーの標準出力は [stdio の JSON-RPC](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) 専用です。クライアントから使えるのは次の5つの照会だけです。サーバーは任意のファイルの読み取り、収集開始、設定変更、更新、コマンド実行を受け付けません。SQLite は読み取り専用で開き、1回の照会の結果を同じトランザクションで取得します。

モデル名には社内の識別子が入ることがあります。隠す場合は画面の `4` で「MCP モデル名非表示」をオンにするか、設定の `[mcp]` で `hide_models = true` とします。保存後は次の照会から `by_model` が空になり、モデル名による絞り込みもできません。提供元別の集計は残ります。プロジェクト名、ログのパス、会話本文は返しません。

MCP クライアントは結果を外部のモデルに送ることがあります。トークン数、時刻、セッションの識別子も共有してよいクライアントに限って登録してください。セッションキーは生の ID を変換した値で、同じ ID なら繰り返し同じ値になります。

## 5つの照会

|ツール|引数|主な結果|
|---|---|---|
|`get_usage_summary`|`period` と共通の絞り込み条件|`totals`、`by_provider`、`by_model`。モデルの表示件数は設定の `ui.max_models` に従う|
|`get_usage_by_model`|`period` と共通の絞り込み条件。`limit` は1～100、既定10|`totals`、`by_model`、`unknown_ratio`|
|`get_usage_timeseries`|`from`、`to`、`granularity` が必須。共通の絞り込み条件も使える|`buckets` の各要素に `start`、`end`、`total`、`events`。`data_gaps` に空の区間数と収集時の欠損件数|
|`get_session_usage`|`session_key` が必須。`provider` は任意|`session` に合計、品質、親子の区分、最初と最後の既知の時刻、時刻不明の件数と量|
|`get_collection_status`|`{}`|`collection` に最終収集、前回の差分、読み取り失敗、破損、未対応、重複、時刻不明などの件数|

上の3つでは `timezone` に IANA の名前、`provider` に `codex` か `claude_code`、`model` に完全一致する名前を指定できます。省略すると設定のタイムゾーンで、全提供元と全モデルを対象にします。画面で一時的に選んだ絞り込みは引き継ぎません。

`period` は `today`（既定）、`week`（月曜始まり）、`month`（1日始まり）、`custom` のいずれかです。`custom` の場合に限り、`from` と `to` の両方を付けます。時刻には UTC の `Z` または時差を含む RFC 3339 を使います。開始を含み、終了を含みません。最大3,660日です。

推移は `granularity` に `hour`、`day`、`week`、`month` のいずれかを指定します。指定タイムゾーンの区切りで分け、最初と最後は指定の範囲に収めます。上限は1,500区間です。応答がない区間の値は0ですが、ログが欠けている可能性もあります。

セッションキーは `.\toktock.exe sessions --limit 20` で調べられます。半角の数字と小文字の a～f からなる32文字です。ID が不明な応答はセッション一覧にまとめず、期間集計には時刻があるものだけを含めます。

## 呼び出し例

`tools/call` の `params` として、次の JSON を指定します。日本時間の5月1日から7日までを日ごとに集計する例です。

```json
{
  "name": "get_usage_timeseries",
  "arguments": {
    "from": "2026-05-01T00:00:00+09:00",
    "to": "2026-05-08T00:00:00+09:00",
    "timezone": "Asia/Tokyo",
    "granularity": "day",
    "provider": "codex"
  }
}
```

## 結果の読み方

`structuredContent` と `content[0].text` に同じ JSON を返します。後者は文字列です。各ツールには以下の共通項目があります。

- `as_of_utc` は照会時刻、`timezone` は集計に使ったタイムゾーンです。
- `period_start_utc` と `period_end_utc` は集計した範囲です。収集状態ではどちらも `null` です。セッションでは最初の時刻から最後の時刻の1ミリ秒後までを表し、時刻が全件不明なら `null` です。セッションの合計には時刻不明の応答も含めます。
- `last_scan_utc` は前回の収集時刻です。最後に成功してから更新間隔の2倍と5秒を超えた場合や、まだ成功していない場合、`stale` は `true` になります。既定の判定は35秒です。
- `data_quality` は DB 全体の状態です。`undated_tokens` は時刻不明の量、`excluded_tokens` は累積の差から特定の応答に割り当てられなかった量、`unallocated_tokens` は重複の可能性があるため保留した量です。これらを期間の合計に足さないでください。`retained_files` は今回見つからず、前回の記録を残したファイル数です。`collection_warnings` には同じ応答に関する複数の注意が含まれ得ます。
- `turn_model_events` は、Codex の応答にモデル名がなく、ターンの指定を参照した件数です。`data_quality` は全件、`totals` は照会した範囲での件数を示します。`unknown_model_events` は名前を確認できなかった件数です。
- `totals` は該当範囲の入力、キャッシュの読み書き、出力、推論の内数、合計、応答数と品質別の件数です。`share` と `unknown_ratio` は0～1の比率です。残りをまとめた行は `is_other = true` で判別します。

[公式 Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) の rmcp 3.16.0 を使用します。1行の入力は64 KiBまで、ツール結果は512 KiBまでです。大きな入力は SDK が破棄することがあり、応答が返るとは限りません。未定義のツールやメソッドは JSON-RPC エラーになります。引数違い、件数超過、DB 未作成などは `isError = true` と `message` を返します。DB 未作成の場合は `scan` 後に再試行してください。
