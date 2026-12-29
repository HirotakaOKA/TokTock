# TokTock の開発 DAG

[開発スキル](../.agents/skills/dagu-development/SKILL.md) は単一・複数タスクを同じ [toktock-development.yaml](workflows/toktock-development.yaml) で扱う。親の Codex に「$dagu-development で、対象、必須条件、変更可能なファイルを確認して進めて」と依頼する。提出とリリースは別操作。

### 起動環境

- 信頼したローカルの短いパスにある TokTock のルートで、PowerShell 7、Dagu 2.31.1、Python 3.12、Git（merge-tree --write-tree 対応、ローカル author 設定済み）、Rust 1.100.1 x64 MSVC、rustfmt、Clippy、Windows SDK を使う。Rust の依存は事前に取得する。複数案件を同時ビルドするとページング領域が不足し得る。実行ごとにビルド先を分け、Cargo の同時ジョブ数を3にする。
- 専用の標準ユーザー、専用 CODEX_HOME と DAGU_HOME、認証済みの codex.exe と同梱の Windows sandbox ヘルパーを用意する。シェルと Python は sandbox から実行できる版を PATH の先頭に置く。検証した組み合わせは npm 版 Codex 0.144.6、Python 3.12.14。別の配布物では同じ名前の実行ファイルでもヘルパーや ACL が違う。Dagu と scheduler で同じアカウント、PATH、環境変数を使う。
- 必要なときだけ WSL の一般ユーザー、bwrap、cc、Python 3、pexpect と pyte を準備する。TOKTOCK_WSL_CACHE は WSL の ~/.cache/ にある既設の toktock- で始まる名前。配下に bin、rustup/toolchains/1.100.1-x86_64-unknown-linux-gnu、cargo/registry/{index,cache}、python が必要。候補の git archive を新規の隔離領域で展開し、オフラインでビルドして scripts/demand_check.py の全4項目を確認する。
- 作業先に秘密や無関係な資料を置かない。Codex の書込制限は読取許可リストを意味しない。CLI の認証・モデル通信とローカルの検査は分離する。実装のみ workspace-write、独立レビューは read-only。個人設定・フック・アプリ・プラグイン・別エージェント・Web 検索を無効にする。Windows の elevated は sandbox の方式。シェルとプロジェクト規則は有効。認証情報を依頼ファイルへ転記しない。

### 手動起動例

計画段階で実装者とは別に、親またはレビュー担当が基点、全タスクの目的、受入条件、許可範囲と検証方針を確認する。各指示に対象、守る仕様、実行すべきテスト、実機操作と期待値を書く。以下のサンプルは隔離コピーでのみ使用する。環境に合わせて DAGU_HOME 等を設定済みとする。

~~~powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
codex.exe login status
dagu validate .dagu/workflows
$id = [guid]::NewGuid().ToString('N').Substring(0,12)
$run = New-Item -ItemType Directory -Path "target/loop/$id"
'新規 tests/loop_sample.rs に clamp_below を追加。(-1i32).clamp(0,5) が 0 と一致することをテストする。既存テストは維持。' |
    Set-Content "$run/a.md" -Encoding utf8
$task = @{
    id='a'
    depends=@()
    files=@{'tests/loop_sample.rs'='A'}
    brief=(Get-FileHash "$run/a.md").Hash.ToLowerInvariant()
    linux=$false
}
@{base=(git rev-parse HEAD); manual=$false; tasks=@($task)} |
    ConvertTo-Json -Depth 8 | Set-Content "$run/request.json" -Encoding utf8
Get-Content "$run/request.json","$run/a.md"
$approval = (Get-FileHash "$run/request.json").Hash.ToLowerInvariant()
$approval
~~~

内容を確認して承認したダイジェストを使う。再開時にハッシュを作り直して承認不一致を隠さない。

~~~powershell
dagu start --run-id=$id .dagu/workflows/toktock-development.yaml -- "APPROVAL=$approval"
dagu status --run-id=$id toktock-development
~~~

- ID は英小文字・数字8〜32字で使い捨て。タスク ID は英小文字始まりの英小文字・数字・ハイフン24字以内。integrated、manual、OS の予約名は禁止。承認ハッシュには指示本文の SHA-256、基点コミット、順序、依存、編集、検査設定が含まれる。DAG と検査実装も基点の追跡版に揃える。
- files はリポジトリ相対の正確なパスと操作を指定する。A は追加、M は変更、D は削除。対象は src、tests、examples、docs の配下とルート README.md。制御・検査定義、リンク、資格情報、想定外の未追跡・無視ファイルは拒否。ビルド出力 target/ は候補に含めない。src/tui/ の変更には linux=true が必須。それ以外で実 PTY を要する場合も明示する。manual=true は統合版の Windows 実機確認が必須のときに指定。
- 複数の場合は a.md と同様に b.md を用意し、tasks に順に追加する。例えば b の depends を @('a')、files を @{'tests/loop_sample.rs'='M'} とする。前方参照、循環、依存辺のない同じファイルの編集は拒否。Dagu の foreach で順に処理し、各タスクの親は宣言した依存先だけを統合した SHA。失敗時は未完了扱いで後続を止め、合格済みの候補を残す。
- 任意の seed は、その親だけを持つ許可範囲内のローカルコミットの完全 SHA。新しい worktree に一度だけ展開しツリーを照合する。候補が十分なら無意味な編集を強制しない。

### 工程と証拠

1. Dagu が専用 worktree を作成。Git、Cargo、所有者設定、TEMP、リンカー、キャッシュと必要な WSL をモデル起動前に確認する。
2. [公式の Inner Loop](https://docs.dagu.sh/ai/loops/inner-loop) に沿い、[Codex harness](https://docs.dagu.sh/step-types/harness/codex) が検索・編集・コンパイル・対象テスト・修正まで行う。condition は候補を固定し、別のチェックアウトで git diff --check、cargo check、fmt --check、Clippy、Windows 全 Rust テスト、配布処理テストと必要な Linux 検査を実行。検査が失敗したらその時点で打ち切る。修正可能な失敗は同じ worktree と Repeat Context、failure.log、該当ログを渡す。初回込み3回、上限到達は失敗。実装とレビューの各ステップは20分、統合回帰は40分のタイムアウトを設定。検査コマンドにも個別上限がある。全工程の60分完了を保証する値ではない。
3. 各候補の独立レビューで差分全体、要件、テストの弱体化、検査結果を確認。承認、対象 SHA、具体的根拠、未解決・未検証なしが必要。合格したコミットをローカル統合して回帰と全体レビューを行う。レビューの形式や判断が不明なら止める。
4. [公式の Outer Loop](https://docs.dagu.sh/ai/loops/outer-loop) の人の判断は manual のときだけ行う。待機中は完了扱いにしない。実行時の定義を同じ scheduler から再開可能な状態で保持する。Dagu 2.31.1 の push_back は inspect に1回だけ戻せる。2回目は再確認前に失敗する。
5. 実行ルート target/loop/{id}/ 以下の各タスクと integrated に作業先 work/、検査記録 verified.json、ログ try-N/logs/ または regression/logs/、review.jsonl と decision.json を残す。commands.jsonl はコマンド、対象 SHA、秒数、終了値を保持。refs/dagu-proof/ に検査・レビューのハッシュを固定し、verified/{id}/{task} に確認したコミットを残す。完了条件は Dagu の成功と result.json、統合 SHA、検査・承認証拠の一致。統合先はローカルの dagu/{id}/integrated。

### 実機確認と中断

人が対象 SHA を実測し、実行ルートの manual.md の1行目に PASS と空白と完全 SHA、2行目以降に操作・結果・証拠を記録する。以下は確認完了と差し戻しのどちらか一方を使う。Dagu の同じ home で scheduler が必要。

~~~powershell
$digest = (Get-FileHash "$run/manual.md").Hash.ToLowerInvariant()
dagu human-task complete toktock-development --run-id=$id --step=confirm --input "digest=$digest"
# 再確認が必要なときだけ
dagu human-task push-back toktock-development --run-id=$id --step=confirm --expected-iteration=0 --input "feedback=境界条件の実測を追加"
~~~

環境・権限・範囲の異常は編集の再試行に入れない。条件検査が blocked を残す場合は反復を終了し、続く evidence が失敗する。検査コマンド自体を起動できない場合も上限を越えて継続しない。Dagu のステップログ、実行 ID、基点、作業先、候補 SHA、最後の成功、停止理由と次の操作を引き継ぐ。履歴を上書きしない。人の確認待ち以外で途中からの自動再開は行わない。応答不明なら同じ候補を読み取り専用で再確認し、解消するまで保留。修正が必要なら指摘を受入条件として新規 ID と seed に引き継ぎ、再検査・再レビューする。仕様や基点・権限の変更は再承認する。

[candidate.py](candidate.py) は各ステップの入力、Git の操作範囲、証拠と判定を照合する。[product_checks.py](product_checks.py) は固定の製品検査を提供する。モデル起動、反復、待機、分岐は Dagu が担当。ローカル管理者による Git 参照と証拠の同時書き換えは防御範囲外。旧実行は履歴参照専用で、新入口には渡せない。
