# 作業計画と判定

## 0.2.1 / Logo motion

Baseline 0.2.0 at 75ba332f6b6bd612010f1c1c88dcb782d711c85d. The compact mask holds two 4 × 5 letters in three terminal rows. Overview has seven 7 × 8 letters in five rows. Both already use half blocks, a one-dot shadow, a shared palette and a continuously scheduled color cycle.

1. Keep both original masks, the existing cell encoder and all layout decisions. Transform individual glyphs around their centers in fixed slots, with one depth curve for the face and shadow. Implement directly in the product.
2. Use absolute monotonic time in the event loop. Run on entry, then return to the original static drawing and stop requesting frames. Respect focus, available space, legacy settings and reduced motion.
3. Check all nine outlines and shadows on live terminals, compare resting cells with 0.2.0, test resize and idle output, measure cost, and verify quota, storage, MCP and portable migration. Deliver one independent still with the Windows candidate, checksum, source and bundle.

The [test record](docs/ACCEPTANCE.md#version-021) covers each acceptance condition. Linux and Wine passed 141 Rust tests each. The old and new resting cells matched in eight cases on each platform. We checked the 0.2.0 opt-out, both portable migration paths, the saved quota cache, 97 live appends and the six read-only MCP tools. The [performance notes](docs/PERFORMANCE.md#version-021) include one first-key miss under Wine. The equivalent switch also missed with animation disabled.

Keep the 0.2.0 history and delivery unchanged. Distribute a self-contained source ZIP and an incremental bundle from `75ba332f6b6bd612010f1c1c88dcb782d711c85d` so the older terminal recordings stay out of all new artifacts. To restore history beside the two bundle files, run the following commands in a fresh directory.

```sh
git clone --branch main TokTock-0.2.0-main.bundle TokTock
git -C TokTock bundle verify ../TokTock-0.2.1-main.bundle
git -C TokTock fetch ../TokTock-0.2.1-main.bundle refs/heads/main
git -C TokTock merge --ff-only FETCH_HEAD
git -C TokTock fsck --full
```

Both the GitHub connector and CLI returned 404 for the repository. Private visibility and write access are unconfirmed. No push, hosted Windows job or release was attempted. Account and physical terminal checks remain open.

## 0.2.0 / Codex quota monitor

Start from 0.1.2 at c4ea6ffc97b58ea00aca5b010773b7a3f3f03fb8. Keep the 0.1.2 release and all its data. Use only the official CLI for account and usage reads. No changes to billing, models, jobs, Claude, the calendar week or token parsing.

1. Match generated stable and experimental bindings to the installed CLI, exercise a real signed-out stdio pipe in a network namespace and check the official provider and identity rules.
2. Isolate the child, RPC framing, scope validation and refresh schedule from the UI. Invalidate a session on owner changes. Refetch on sparse notifications.
3. Add transactionally deduplicated history in a separate SQLite file. Permit reads only for a freshly verified owner and workspace. Test unknowns, age, expiry, retention, rollback and isolation.
4. Fit a used-percentage bar into the compact frame. Add local times and countdowns to Overview, diagnostics, keyboard and mouse refresh, and opt-in settings. Preserve TT and the existing counts.
5. Add a bounded read-only MCP query without a rate-limit read, plus a CLI check/refresh. Include disabled and unverified scopes in negative tests.
6. Run offline protocol doubles, real CLI signed-out checks, actual terminal renders, load/reconnect tests, packaged Linux/Wine regressions, upgrade and rollback. Record measurements, release hashes, unresolved live checks and separate Library artifacts. Only publish to a verified writable private destination.

### 2026-12-20 UTC status

- The isolated Codex CLI 0.172.0-alpha.2 stdio probe matched the generated bindings on Linux and Windows under Wine 10. The environment had no personal login. No one provided credentials or raw conversation data. See [the version and protocol notes](docs/LOG_FORMAT_RESEARCH.md).
- Reused the pinned UI/UX Pro Max installation for the meter, status and contrast checks. Did not restart the earlier automation mode. User-facing documentation and messages remain in English.
- The [15 quota cases and compatibility checks](docs/ACCEPTANCE.md) used the Rust suites, a native offline fixture, pseudoterminals, Windows console events, CLI clients and real signed-out App Servers. Test-only executables stay outside the Windows ZIP. [Resource figures](docs/PERFORMANCE.md) separate app cost, synthetic server cost and Wine overhead.
- The token schema, parser and aggregate logic are unchanged. Shared settings can be restored to 0.1.2 by removing the optional quota section from a copy. The Windows x64 GNU candidate uses `SOURCE_DATE_EPOCH=1797724800` and `python packaging/windows/build.py --cross`. Its executable SHA-256 is `113334a8b67b147c35865b203fbcf03a8a8ad11425a1eefbe7a2e1caae25dbfb`. The ZIP digest ships separately to avoid embedding its own hash.
- The existing repository lookup returned HTTP 404. Private visibility and write permission remain unverified. Do not publish without both. Keep the Windows candidate, its SHA-256 file, an eight-second terminal GIF, source archive and Git bundle separate from earlier deliveries. A clean native Windows build, live limits comparison, real logs and a private release remain open.

## Earlier release records

2026-12-19 時点。Codex Cloud の作業ツリーで Windows x64 向けの検証版を作った。初版の配布判定は保留している。Windows のクリーンな環境での試験、利用者の実機と実ログの確認、非公開リリースの登録が残る。

## 0.1.2 release candidate

Base `4f9fab0fbdffe241ab90d6a0bb7ac4a02c145e68`. The scope is the existing letters, their color over time, the opt-out, and English text. The previous release and its downloads stay separate.

1. Use one elapsed duration for the two fixed masks. Only visible marks on capable terminals schedule frames. The event loop pauses on focus loss and keeps the existing data refresh and idle collapse independent.
2. Add the default-on `ui.animate_logo` switch. Omit the key on normal saves when enabled. Explicit false requires 0.1.2. Document the old reader's strict configuration format in [the rollback steps](docs/UPDATES.md#restore-the-previous-version).
3. Verify English across the TUI, CLI, MCP, update notices and portable guides. Preserve user paths and model names. Check both releases against the same settings and SQLite data.
4. [Terminal, update and data checks](docs/ACCEPTANCE.md) passed in Linux and Wine within the recorded scope. [Idle measurements](docs/PERFORMANCE.md) include an initial Wine key delay above target. The portable x64 GNU build used `SOURCE_DATE_EPOCH=1797721200`. The eight-second GIF contains 64 pairs of frames captured from synthetic data.
5. Both the GitHub integration and CLI returned HTTP 404 for the existing `HirotakaOKA/TokTock` lookup. Private visibility and write access could not be verified. This run neither created a repository nor wrote to one. Keep the deliverables private in Library. Native Windows Actions, release registration, Windows Terminal and user logs remain unverified.

## 0.1.1 で行った変更

対象は `e6cb57b` からの画面変更。起動直後の見やすさを優先した。ソースの変更は `ba27875`。ログの解析、集計、保存、設定、キー入力、MCP、更新の仕様を変えていない。GitHub 側の状態を再確認したところ、既存の指定リポジトリは HTTP 404 で確認できなかった。今回の依頼では新規作成しない。旧版を残し、版番号を付けた ZIP、照合値、比較画像、GIF、ソース、Git bundle を分けて保管する。

1. Experience First と Exhaust the Design Space に従い、旧版の実画面と2つの試作を同じ幅とデータで比較した。別々の作業用コピーを使った。コンパクト表示、数値の保持、グラフ、色を使わない場合の識別、操作と実装の整合性の5項目を各2点で見た。どちらも8点。独立した外部評価ではなく、どこを組み合わせるかを決めるために採点した。期間の背景、小さな「TT」、長いモデル名の末尾を残す方式を採用した。詳細は [画面設計](docs/DESIGN_SYSTEM.md) を参照。
2. Model the Domain に従い、既存の Dashboard を使って、色、ピクセル文字、棒の描画だけを分けた。新しい保存項目や描画用の集計は加えなかった。
3. Fix Root Causes と Test Behavior, Not Implementation に従い、12列×8行で単位が切れる例、60列×5行で16桁の数字が短縮される例をテストしてから直した。期間、単位、数値が収まるか先に計算する。MCP の照合試験も期間名と数字が同じ行に並ぶレイアウトに対応した。
4. Prove It Works に従い、Linux の実端末と疑似端末、Wine 上の Windows 版、合成ログを使った両 CLI と5つの MCP ツールを検査した。移行は設定と DB のコピー、更新機能、復元と再適用の各経路で検査した。判定は [動作確認](docs/ACCEPTANCE.md) を参照。
5. Explain the Number に従い、0.1.1 の10分間の測定結果と旧版の長時間測定を分けた。[計測の記録](docs/PERFORMANCE.md) に環境、回数、範囲、再現コマンドを記す。

## 0.1.0 の計画と検証

|段階|完了条件|判定|
|---|---|---|
|0 調査|旧形式と現行形式の例、加算範囲、設計の比較、入力の試作|公式ソース、実際の CLI で作った合成ログ、Linux の端末を確認。利用者の実ログ、Windows Terminal は未検証|
|1 収集|再スキャン、複製、訂正、再開、日付境界で期待値と一致|合成ログで再起動10回と書き込み途中の強制終了からの復旧を確認|
|2 画面|通常起動で表示し、キーとホバー、設定を確認|Linux の Xfce Terminal で実際のポインター移動を確認。疑似端末では30列×8行、設定保存、再起動を検査。Wine の試験用コンソールに Windows 形式のマウス移動とフォーカスの信号を送り、展開と縮小を確認|
|3 連携と配布|読み取り専用 MCP、更新、ZIP の展開と起動|Linux と Wine で5ツール、3クライアント、再接続を検査。試験用の GitHub CLI で取得、検証、適用、復元、破損時の中止を確認。実際の非公開リリースからの取得は未検証|
|4 計測と配布判定|受け入れテスト、性能、非公開の配布先と Windows の結果を確認|[受け入れテスト](docs/ACCEPTANCE.md) と [計測の記録](docs/PERFORMANCE.md) を参照。GitHub の作成権限がなく、Windows ランナーでの配布判定は未実施|

## 配布候補の検査

- 収集と表示の実装は `d1eb365`。その後は試験用のスクリプト、配布手順と文書を更新した。検証した環境で受け入れテスト19件中17件を確認し、AT-15 と AT-19 は一部の環境で未実施。
- Linux 版と Wine 上の Windows 版で、システム時刻を変えずに午前0時をまたいだ。日付が変わる前後と追記後の3期間が、画面、CLI、接続を保った MCP で一致した。
- Linux で待機と1分ごとの追記、Wine で Windows 版の待機を各2時間検査した。最初のキーの遅れと比較試験を含めて [性能の記録](docs/PERFORMANCE.md) に残した。Windows 実機の速度は未確認。

## 収集と集計の分担

- 着手前に、合計に含める項目、時刻、欠損の扱いを定義し、Rust で型を検査した。
- 形式ごとの読み取りと期間集計は別々のモジュールで実装し、独立した合成例で試す。
- DB の書き込み、集計対象の選択、ファイルの読み取り位置は同じ担当が管理する。
- 統合後に CLI を起動し、繰り返し読み取りと障害からの復旧を確認する。

## 端末画面の分担

1. 設計と入出力の型を固定する。画面は集計サービスを呼び、直接 SQL を書かない。
2. 設定の入力と保存前の検証、バックグラウンド収集、描画と画面遷移を別々のファイルで進める。
3. 設定の確定と収集の実行は一つのワーカーに集める。UI は受け取った集計結果だけを描画する。
4. まとめてコンパイルし、実際の疑似端末で起動、入力、サイズ変更、編集と再起動を検査する。結果と残る制限を記録する。

## MCP と更新の境界

1. TUI で保存した設定は MCP が照会ごとに読む。SQLite は読み取り専用で開き、複数の集計は同じトランザクションで読む。Python の公式クライアント、実行中の TUI と組み合わせて試す。
2. 更新取得は固定した GitHub リポジトリの安定版を参照する。ZIP 全体と実行ファイルを照合する。取得、適用、前の版への復元を別の操作とする。検証前のファイルは起動しない。
3. 配布は同じファイル名とマニフェストの形式を使う。ソースの検査後に非公開リポジトリを作成する。Windows 側で展開テストに通った成果物だけをリリースに登録する。

## 検証から変更した点

|判断の根拠|変更|再検証|
|---|---|---|
|ファイルごとの合計では、履歴の複製と片方だけの削除を扱えない|各ファイルの記録を保持し、採用する応答と読み取り位置を同じトランザクションで確定|[保存方針](docs/ARCHITECTURE.md)、`tests/import.rs`、`tests/cli.rs`|
|累積区間のない Codex 応答を比べるとき、同じ量の候補を繰り返し調べていた|時刻の索引で絞り込み、応答ごとに照合した候補を1件だけ使う|修正前後の初回と1件追記を比較。`scripts/measure.py` の mixed|
|日時処理の依存先に [chrono](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) と [chrono-tz](https://rustsec.org/advisories/RUSTSEC-2026-0555.html) の保守終了通知。2025b では2026年9月のカサブランカの日付が1時間ずれた|Jiff 1.1.1 と IANA 2026f に変更。外部の時差ファイルは不要|DB の UTC ミリ秒、夏時間、1日が飛ぶ場合、Python との598地域の照合。変更後のロックファイルを再検査|
|同じ長さのログを更新時刻を保って差し替えると、Wine で以前の11トークンが残った。同じファイルの訂正も Linux と Wine で再現|ファイルの識別と変更時刻の検査を追加。Windows では作成時刻だけに頼らずファイル ID を使う|差し替えは19、訂正は16トークンに更新。通常の再収集、全件検査とも重複なし。変更がない場合の解析は0バイト|
|キー入力以外での縮小を疑似端末だけで判定できない|フォーカスを外している間は無操作の時間に含めない|端末別の結果と制限を [画面設計](docs/DESIGN_SYSTEM.md) と [試験記録](docs/ACCEPTANCE.md) に分けて記載|
|Codex CLI 0.172.0-alpha.2 は応答にモデル名を記録せず、Claude Code 2.1.353 は通信メタデータと費用の累積を別行に記録した|Codex はスレッドとターンが一致する指定を出典付きで集計。Claude は確認した補助行を除外|[隔離した CLI 試験](docs/LOG_FORMAT_RESEARCH.md) で両 CLI の Windows 版と Linux 版が作った記録を両 OS 向けの TokTock で照合。いずれも2,760トークン。DB 形式3から4への移行と旧版での再開も確認|
|Wine では最初のキーだけ100ミリ秒を超えた|入力を250ミリ秒遅らせた比較と、アプリを使わないキーの折り返し試験を追加|どちらでも最初の1回に遅れを確認。Windows 上での数字は別途測定する|
|下書きのファイルの内容や Windows の再実行を確定前に点検できていなかった|取得したバイト列を照合し、実行 ID と試行番号、成功状態を確定直前にも検査|GitHub 側の応答を模擬し、合成した ZIP と実際の検証用 ZIP の両方で配布試験14件に合格|
|推移の録画で、選択中の最大値の棒が空白に見えた|棒の高さと背景色を保ち、下線と強調色で選択位置を示す|ダーク、ライト、単色で0、最小、最大を検査。疑似端末では上下キーで選択を動かし、7本すべての高さが変わらないことを確認|
|更新の模擬試験だけでは、既定で外部に通信していないことを直接確認できない|Linux で通常起動、CLI、MCP のシステムコールを記録|合成ログを使った7通りで外部通信と外部コマンドの起動は0件。比較用のソケットと明示した更新確認は検出。再現手順は `scripts/offline_check.py`|
|別のフォルダーでビルドすると Windows 版の実行ファイルの日時が変わった|検証した GNU 版の日時と使用したツールを[ビルド手順](docs/ACCEPTANCE.md)に記録|ソース ZIP から日時を指定してビルドすると Windows 版の実行ファイルと配布 ZIP が元のファイルと一致|
|Wine の疑似コンソールは改行や空白を変換する。再描画すると古い桁が残ったように見えた|試験用端末のバッファーから変換前の描画命令を読み、スクロールした行を除いて再生|Linux と Wine で初回と97回の追記を比較。画面、CLI、接続中の MCP で全98回の値が一致。再現には `scripts/midnight_check.py` を使う|

## 開発手順の適用

導入した版と手順は [implement.md](implement.md) に記録した。`$pstack:poteto-mode` は専用の Codex CLI で有効化を確認した。Cloud の実行中の会話ではスキル一覧に追加されなかったため、固定した配布物の本文を読んで適用した。モデルの切り替えは行っていない。以下は、判断を変えた主な原則と実装箇所である。

- Model the Domain と Boundary Discipline に沿い、応答、内訳、品質を保存単位にした。収集元の形式から `src/domain.rs` の型へ変換し、CLI、TUI と MCP で同じ集計を呼ぶ。
- Make Operations Idempotent に沿い、再起動や複製で合計が増えないようにした。書き込みを途中で止めるテストも追加した。
- Prove It Works に沿い、通常起動、ZIP の展開、両 OS の CLI からの5ツールの呼び出し、試験用の別バージョンへの更新と復元を確認した。
- Experience First と Test Behavior, Not Implementation に沿い、推移の選択状態はセルの表示と疑似端末の両方で検査した。更新も画面で設定を切り替え、既定では無効なこと、同じものを再取得しないこと、手動で適用するまでは入れ替えないことを確認した。
- Explain the Number に沿い、メモリと時間は試験条件、試行数、最大値と再実行のコマンドを併記した。

## GitHub 側の未完了作業

1. 0.1.0 でソースの検証後、`HirotakaOKA/TokTock` の新規作成を `POST /user/repos` で試した。`private=true`、初期化なし。GitHub が HTTP 403（Resource not accessible by integration）を返した。その後の照会は HTTP 404 で、連携から見えるリポジトリはなかった。非公開で見えない既存リポジトリがないことまでは断定できない。
2. 権限が整ったら、所有者、非公開、書き込み権限、空の状態を確認する。既存のブランチ、タグや保護設定は変更しない。ローカルの main を通常の push で作成し、リモートのコミットと照合する。
3. 同じコミットで Windows のワークフローを実行する。成功した実行の成果物だけを `packaging/windows/publish.py` に渡し、タグ、配布物、SHA-256 と再取得したファイルを検証する。この手順を通るまで、Cloud で作った ZIP は検証版として扱う。
4. Windows Terminal でのホバーとキー操作、一般ユーザーでの初回起動、利用者の環境での実ログとの照合は、Windows ランナーの成功と区別する。調査には個人情報を含まない構造と合成例を使う。
