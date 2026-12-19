# TokTock 0.1.1 の動作確認

2026-12-19 に Codex Cloud で Linux 版を検査し、Windows x64 用にビルドした実行ファイルを Wine 10 で動かした。

**クリーンな Windows での試験と、利用者の実ログとの照合は未実施**。Windows 初版の合格判定は保留している。

検証には合成データを使った。項目の出典と集計から除いた値は [ログの調査記録](LOG_FORMAT_RESEARCH.md) に記した。ソースの `docs/toktock.cast` には Linux の疑似端末の出力だけを収録した。`asciinema play docs/toktock.cast` で再生できる。

## 0.1.1 で確かめたこと

基準は 0.1.0 の `e6cb57b`。画面とテストを更新したコミットは `ba27875`。起動方法、キー割り当て、収集と集計、DB の形式、設定の形式、MCP、更新処理はそのままにした。

|検査|環境と結果|
|---|---|
|旧版との比較|同じ合成ログを Linux の疑似端末で開き、76列×5行と84列×24行の出力を比較。今日19,739、今週237,209、今月293,125。合計と構成比は新旧で一致した|
|小さな画面|Rust のテストで幅12～76列、高さ3～8行の390通りを確認。12列×8行で単位が切れた例を修正した。12列×3行など3期間が収まらない大きさでは表示を広げる案内を出す|
|テーマと文字|Linux の実行ファイルを11通りの配色と罫線で起動した。モノクロ、`NO_COLOR`、ASCII、16色、256色とフルカラーを含む。ロゴの境界は69列×24行、70列×22行、70列×23行で検査。結果は[画面設計](DESIGN_SYSTEM.md)に記録した|
|モデル名と桁数|共通の長い接頭辞を持つ2モデルを合成し、`max` と `mini` の末尾と割合を照合した。日本語の長い名称は描画テスト用の値で試した。収集時に許可するモデル ID の範囲は変更していない。16桁の実数は横幅60列でロゴより優先する|
|キーとリサイズ|疑似端末で3テーマ各35サイズ、6画面を操作し、84列×24行に戻して合計を照合した。日本語を含む収集先、表示順、設定の保存、再起動も検査した|
|マウス|Cloud の Linux 版 Xfce Terminal で、枠内への移動で展開し、無操作で畳まれることを確認した。固定、推移の選択、提供元への切り替え、設定からの復帰、ウィンドウの縮小と終了も試した。最小幅の修正後は疑似端末で再検査した|
|自動テスト|Linux x64 と Wine 10 上の Windows x64 版で Rust 各120件が合格。両方で Clippy、Linux で rustfmt を実行。Linux で32種類の入力順と598地域、258,934区間を照合した|
|CLI と MCP|外部通信を遮断した環境で公式 CLI が書いた合成応答は、Codex 110、Claude Code 2,650、合計2,760トークン。Linux と Wine 上の Windows で読み取りと全5ツールの照会を確認した。MCP の試験では、期間名と数値が同じ行に並ぶ場合も3期間すべてを照合するよう試験側を修正した|
|通信|Linux の既定の7経路で外部コマンドとインターネット用ソケットの作成は0件。設定画面で自動取得を有効にした場合は、模擬した GitHub CLI から検証済み ZIP を取得し、適用前に止まった|
|同時読み取り|Wine の疑似コンソールで ZIP を展開。8回の書き込み中に3接続で703回、MCP から照会した。未確定の値は返らなかった|
|使用量の追記|Linux と Wine で、初期状態と97回の追記後に3期間の合計を比較した。TUI、CLI、接続中の MCP が全98回一致。日付をまたぐ実時間での記録は下の旧版の試験を参照|
|負荷|[0.1.1 の測定結果](PERFORMANCE.md) に起動、切り替え、待機中の負荷、1,000ファイルの初回取り込みと再収集を記載した|

### 設定と DB の引き継ぎ

0.1.0 の配布 ZIP から起動し、合成ログ2件、3応答、計2,727トークンを収集した。テーマをライトに、表示順を今月、今日、今週に変更した。Windows 版を Wine 10 上で検査した。

- [手元の ZIP での移行](UPDATES.md#手元の-zip-で-010-から移る) では、新しい展開先に旧版の `config` と `data` をコピーした。起動前に設定と DB のハッシュを照合し、表示順、CLI の値、MCP の5ツールを確認した。旧フォルダーの設定、DB、実行ファイルのハッシュは変わらなかった。
- 更新機能では、試験用の GitHub CLI から 0.1.1 の ZIP を取得して保管し、適用、0.1.0 への復元、再適用を試した。実行ファイルを入れ替えたときに設定と DB のハッシュは変わらず、再走査で新たに解析した量は0バイトだった。
- 別途、0.1.1 から試験用の 0.1.2 に更新し、DB の移行と復元を確かめた。通信の失敗、ZIP や復元用ファイルの破損も試し、不正なファイルの適用を中止することを確認した。試験用の実行ファイルや模擬した GitHub CLI は配布物に含まない。

### 残っている確認

Windows 標準ユーザーでの展開と起動（AT-15）、Windows Terminal などでのキー操作、ホバー、フォントと幅（AT-19）、実際の非公開リリースからの取得、利用者の実ログは未検証。Wine の疑似コンソールには Windows 形式の入力を送った。Windows の実端末、Windows ランナーとは検証条件が異なる。

## 0.1.0 の受け入れテストと補足記録

以下は旧版を評価したときの記録。「更新と配布の試験」に登場する試験用 0.1.1 は、当時のソースの版番号を一時的に変更したものだ。今回の画面変更を含む 0.1.1 の結果は上に記した。

「確認」は表の条件で期待値と一致した項目、「一部」は試していない環境が残る項目を示す。Rust の自動テストは Linux と Wine で各118件に合格した。OS によって一部の試験が異なる。

|番号|判定|確かめたこと|
|---|---|---|
|AT-01|確認|`tests/cli.rs` で別プロセスから10回読み、合計が一定。未変更時に解析するバイト数は0|
|AT-02|確認|`tests/import.rs` で同じ応答の累積、増分、応答 ID 付き記録を混ぜた。別ファイルや再起動を挟んでも重複しなかった。時刻差5秒と5.001秒、同点、時刻不明の組み合わせも検査|
|AT-03|確認|`tests/accounting.rs` で入力100のうちキャッシュ読み取り40、書き込み60、出力10のうち推論5。合計110|
|AT-04|確認|同じ Claude の応答が複数行に分かれ、出力が小さい値に訂正されても最後の確定値だけを加算。複数の応答に該当する記録は保留|
|AT-05|確認|改行待ち、壊れた行、8 MiB を超える行を区別。追記と次の正常な行を取り込めた|
|AT-06|確認|短縮、上書き後の追記、複製、削除、再作成を検査。探索失敗と削除を区別し、保持した履歴は診断に表示|
|AT-07|確認|`tests/periods.rs` で年初、月初、月曜が重なる日本時間の元日、閏日、夏時間、暦から1日を省いた地域を検査。実際に日付が変わる前後の表示と、Python の時差データとの照合結果は後述|
|AT-08|確認|画面で日本時間から UTC に変更。画面に描かれた3期間の数値、CLI、MCP が変更前後と追記後に一致|
|AT-09|確認|モデル不明、内訳欠落、時刻不明、未対応形式を検査。時刻不明の量は診断に残し、期間別の合計から除外|
|AT-10|確認|Linux の疑似端末でダーク、ライト、単色の3テーマを試した。それぞれ35通りの画面サイズで操作し、84列×24行に戻して3期間の数値を照合。ホバーを無効にしてキーで展開し、推移の棒の高さが選択によって変わらないことも確認|
|AT-11|確認|枠内でのマウス移動、無操作、固定、設定と日付の編集、フォーカスの移動と復帰を検査。端末別の差は次の表を参照|
|AT-12|確認|不正な値、同時編集、書き込み失敗の後も元の設定は同じ。長い日本語のパスの編集、収集先の追加と削除、再構築も検査。Windows 版ではファイルの置換を禁止した状態で失敗させ、解除後に再試行できた|
|AT-13|確認|TUI を動かしたまま接続、30トークンの追記、切断、再接続を実施。Windows 版では別に3接続を同時に試し、書き込み途中の未確定の値が返らないことを確認|
|AT-14|確認|Python MCP SDK、Codex CLI、Claude Code のそれぞれから5つのツールを実行。標準出力の各行を JSON として検査|
|AT-15|一部|Wine で日本語と空白を含む新しいフォルダーに ZIP を展開し、別の作業場所から起動。Wine 上の [IsUserAnAdmin](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-isuseranadmin) は真を返した。Windows の標準ユーザーでは未検証|
|AT-16|確認|Linux で1,000ファイルのサイズを約19 MiB から約316 MiB に増やして比較。[測定方法と数値](PERFORMANCE.md) を参照|
|AT-17|確認|親子、複数セッション、同じ応答の引き継ぎを検査。帰属の根拠がない応答を親や子に振り分けなかった|
|AT-18|確認|WAL への書き込みを検知してプロセスを強制終了。再起動と再収集で重複なし。DB への書き込み失敗時は読み取り位置も戻った。初回収集中にキーで終了し、再起動して残りを取り込む操作も検査|
|AT-19|一部|Linux の端末、疑似端末、Wine の互換実装でキー操作を確認。Windows Terminal、VS Code、旧コンソールは未検証|

### 端末による違い

|環境|確認範囲|使い方|
|---|---|---|
|Linux の Xfce Terminal|実際のマウスポインターを枠内へ動かし、展開と8秒後の縮小を確認。固定、推移、内訳、設定、終了も確認|ホバーまたは `Enter`|
|Linux の疑似端末|マウス移動とフォーカスの信号、リサイズ、キー操作、単色と ASCII 罫線を自動検査|画面と操作を再現する試験に使用|
|Wine 10 の ConPTY|入出力を明示した補助プロセス経由で起動、推移、設定、診断、終了を確認。Windows のマウス移動とフォーカスの信号に反応した。端末のエスケープシーケンスによるホバーは確認できず、サイズ変更 API は未実装|キー操作を確認。Windows 実機でのポインター移動は未検証|
|Windows Terminal 上の PowerShell、VS Code 統合ターミナル|未検証。PowerShell はシェルで、マウス移動の通知は端末に依存する|移動で開かなければ `Enter`。設定でホバーを無効にできる|
|従来の Windows コンソール、表示が乱れる環境|カラー、罫線、マウス入力は保証しない|単色、ASCII 罫線、`tui --once` を試す。日本語を表示できるフォントが必要|

画面サイズの試験では、1列×1行から130列×48行までを選び、サイズを変えるたびに概況、推移、内訳、診断、ヘルプ、設定へ移動した。24列×8行と47列×5行では、小型表示で3期間の数値と構成比を同時に確認できた。極端に小さい場合は、サイズを戻すと元の表示に復帰することを確かめた。

`packaging/windows/console_events.py` は、ZIP を展開した後、試験用の疑似コンソールで [WriteConsoleInputW](https://learn.microsoft.com/en-us/windows/console/writeconsoleinput) を使う。枠外の移動では表示が変わらず、枠内で展開した。フォーカスを外して9秒待っても縮まず、戻すと無操作で小型表示に戻った。この試験だけでは、実際の端末がポインターの動きを通知するかは分からない。

Wine 10 の疑似コンソールで、[制御シーケンスの処理](https://learn.microsoft.com/en-us/windows/console/setconsolemode) を有効にしても、画面のバッファーに制御文字が残った。出力の途中に改行が入ったり、空白が消去命令に置き換わったりしたため、改行だけを除くと差分描画の桁がずれた。そこで、日付変更と連続追記の試験では [ReadConsoleOutputCharacterW](https://learn.microsoft.com/en-us/windows/console/readconsoleoutputcharacter) で試験用コンソールのバッファーを直接読み、`pyte` で描画を再現した。Windows Terminal での文字幅や配置は判定していない。

### 数値の照合

#### 収集と再構築

- `scripts/native_logs.py` で実際の Linux 版と Wine 上の Windows 版の CLI に合成応答を書き出させた。Codex CLI は新旧2形式を残し、Claude Code は同じ応答を2行に分けた。両方のログを両方の TokTock で検査した。再起動と全件検査を経ても110と2,650の計2,760トークン。モデル名は1件がターンでの指定、1件が応答の記録で、不明は0件だった。
- `4f12382` で作成した DB 形式3を読み取り専用で開くと、新版は変更せずに移行を促した。`scan` で形式4に移行すると、元の DB のバックアップが読めた。旧版で書き込みを試しても移行後の DB は変わらなかった。
- 配布テストでは Codex と Claude Code の2ファイルに3応答を用意した。総数は2,727、キャッシュ読み取り2,041、書き込み560、推論5。時刻を固定した CLI の3期間、MCP のモデル別と24区間の合計が一致した。
- `scripts/settings_check.py` で、画面から日本語と空白を含む3か所を指定した。表示順、テーマ、提供元別の割合を変えて再起動し、数値を CLI と照合した。1か所を外すと37応答を保ったまま、診断に前回分の1ファイルが表示された。`rebuild` 後は36応答になり、3期間とも差は110トークン。元の DB の内容は変わらなかった。
- `scripts/replay_check.py` は提供元ごとに8セッション、各30応答を作り、重複や訂正を入れる前の数値を正解とする。Linux で32通り、Windows 版を Wine で4通り試した。各480応答について、書きかけ、追記、再起動、複製、元ファイル削除、完全な再検査の各段階で内訳と合計が一致した。

#### タイムゾーンと日付変更

- `scripts/mcp_client.py` は日付が変わる時刻の違いを利用し、一方の「今日」だけに入る101トークンを用意する。試験時の日本時間の今日、今週、今月は19,739、237,310、293,226。UTC に変えると19,840、197,915、293,226。30トークンを追記した後は19,870、197,945、293,256だった。実行する日によって週と月が変わる。
- `scripts/calendar_check.py` は [Python の zoneinfo](https://docs.python.org/ja/3/library/zoneinfo.html) と `tzdata` 2026.6 を使い、IANA 2026f の598地域で日・週・月の境界を計算した。1,472応答を取り込み、2026年とその前後を含む検索範囲に入った1,462応答を照合した。MCP が返した計258,934区間の開始・終了、件数、合計が一致した。旧版 `3efe1b6` はカサブランカの2026年9月21日の始まりを UTC で1時間早く返した。
- `scripts/midnight_check.py` で、端末と MCP を開いたまま2026年12月19日から20日への切り替わりを確認した。ホストの時刻は変えていない。Linux 版を `Asia/Kabul` で試し、次に `Asia/Dubai` で Linux 版と Wine 上の Windows 版を2つずつ起動した。記録を変更せずに待つと、今日が12,345から0に変わった。今週は12,655、今月は12,768のまま。67,890トークンを追記すると、画面、CLI、MCP のいずれも67,890、80,545、80,658になった。
- `Asia/Dubai` の4回は起動時刻をずらし、既定の15秒間隔で収集した。日付が変わってから「今日」に0が表示されるまで、Linux では0.572秒と13.019秒、Wine では0.904秒と4.302秒だった。収集のタイミングで変わるため、OS 間の処理速度の比較には使えない。

#### MCP の接続と追記

連続追記の試験では、Linux 版と Wine で動かした Windows 版のタイムゾーンを `Asia/Tokyo` に設定した。最初の状態と97回の追記後に、端末の表示、CLI、接続中の MCP を照合した。98回とも3期間の合計が入力から求めた値と一致した。最後の値は今日195,042、今週207,697、今月207,810。

Python MCP SDK 1.29.0、Codex CLI 0.172.0-alpha.2、Claude Code 2.1.353 から5つのツールを実行した。接続手順と公開する情報は [MCP の仕様](MCP_CONTRACT.md) に記した。

外部通信を遮断して、Linux 版どうしと Wine 上の Windows 版どうしでクライアント登録から削除まで試した。日本語と空白を含むフォルダーに実行ファイルを置き、合成応答から読み取った2,760トークンを照合した。Codex は `app-server` 経由で、Claude Code はローカルの模擬サーバーが返した `tool_use` の指示で照会した。週の総数、提供元・モデル別の内訳、日別7区間の合計、セッション、収集状態が CLI と一致した。実行ファイル、設定、DB のハッシュは変わらなかった。外部の AI モデルは使っていない。

Windows の ZIP を展開し、Python MCP SDK から同時に3つのサーバーへ接続した。別のプロセスが Codex の応答を200件ずつ8回取り込む間に、計938回照会した。各接続で、すべての更新前後の値と関連のないセッションの合計を検査した。最終的に Claude Code が1,000応答、Codex が1,800応答、計28万トークンで、DB の整合性検査にも合格した。

同じ条件を Windows で再現するために、Python の標準ライブラリだけで動く `packaging/windows/parallel_mcp.py` も用意した。Wine 上では3接続で747回照会した。書き込みにかかる時間に応じて照会回数は変わる。読み取りごとに確定前か確定後のどちらかの値になること、内訳の合計が一致することを確認する。

### 更新と配布の試験

Linux では `strace` 6.13 で通常起動、`tui --once`、`scan`、`doctor`、`summary`、`sessions`、`mcp` の7通りを調べた。既定の状態では外部コマンドの起動も、IPv4、IPv6、パケット用のソケットの作成もなかった。通常起動では最初の集計表示から32秒間待った。比較のために Python で接続先のないソケットを作ると記録された。`update check` を明示すると、試験用の `gh` に届き、模擬した失敗が利用者に伝わった。

Wine 10 では `strace -ff -e trace=socket,connect,execve,execveat` で、展開した ZIP のコマンドと疑似コンソールでの通常起動を追跡した。比較のために `cmd.exe` で `echo` だけを実行した場合も、Wine の起動1回につき IPv4 の UDP ソケットが7個、`wineboot.exe` によるポート0への `connect` が2回あった。どの試験でも、ほかの IP ポートへの接続は記録されなかった。Windows 上での通信は未検査。

GitHub CLI の応答をローカルで再現した。Linux 版と、Wine 上の Windows 版の両方で設定画面を開き、更新の自動取得を切り替えた。初期状態では通信を始めず、有効にして保存すると検証済みの ZIP を取得し、適用前に止まった。同じ配布物を再取得せず、無効にした後は起動しても確認を始めなかった。`scan`、`doctor`、`tui --once` も更新を確認しなかった。

Windows 版では別にビルドした試験用の 0.1.1 に入れ替え、0.1.0 に戻して再適用した。通信失敗、配布元の不一致、ダウンロード中と保存後の破損、復元用ファイルの破損を試した。検証できないファイルは適用せず、設定と DB のハッシュは変わらなかった。実際の非公開リリースと GitHub Actions を使った試験は残っている。

実行ファイルを入れ替えた後の `scan` で初期の DB 形式1から4への移行も試した。バックアップを検査し、合計2,727トークンと再スキャン時の解析量0バイトを確認した。バックアップを別名でコピーして復旧し、元の DB とバックアップが変わらないことも調べた。さらに Windows 用の開発版 `c041883` が作成した形式3の DB を、試験用 0.1.1 に入れ替えて形式4に移行した。旧版に戻すと形式4の DB を変更せずに停止した。[復旧手順](../documentation.md) に沿って、形式3のバックアップを `data/recovered.sqlite3` にコピーした。旧版で `scan --verify` と `doctor` を実行すると、合計は2,727トークン。残した形式4の DB のハッシュは変わらなかった。

配布の試験14件は、合成した ZIP と、実際にビルドした Windows 版 ZIP の両方で実行した。GitHub への通信は模擬した。下書きの作成後にリポジトリが公開に変わる、main が移動する、タグが作られる、Windows の試験が再実行される、ダウンロードした内容が変わるといった場合には、下書きを確定しなかった。試験の条件は [GitHub Actions の実行情報](https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run) と [リリースのファイル情報](https://docs.github.com/en/rest/releases/assets#get-a-release-asset) に合わせた。

## 0.1.1 の再実行

ソースのルートで実行する。Rust 1.100.1 と Cargo.lock、Linux の端末試験には Python 3.12、pexpect 4.9.0、pyte 0.8.2、mcp 1.29.0、tzdata 2026.6 を使った。最後の2つのコマンドには Codex CLI と Claude Code が必要。専用の一時設定を使い、利用者の設定を変更しない。

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
python scripts/replay_check.py target/release/toktock --seeds 32
python scripts/terminal_check.py target/release/toktock
python scripts/terminal_check.py target/release/toktock --sizes
python scripts/visual_check.py target/release/toktock
python scripts/settings_check.py target/release/toktock
python scripts/midnight_check.py target/release/toktock --timezone Asia/Tokyo --updates-only 97
python scripts/offline_check.py target/release/toktock
python scripts/mcp_client.py target/release/toktock
python scripts/calendar_check.py target/release/toktock
python scripts/client_check.py target/release/toktock
python scripts/native_logs.py target/release/toktock
```

日付が変わる場面も試す場合は、指定した地域の午前0時の5分ほど前に `--updates-only 97` を外して実行する。Windows では実行ファイルの代わりに `dist/TokTock-Windows-x64.zip` を渡す。この試験には `pyte` と `tzdata` が必要。Wine 10 のときだけ `--console-bridge` を付ける。

`native_logs.py` は Linux x64 用で、`bwrap`（bubblewrap）、Python 3、Codex CLI 0.172.0-alpha.2、Claude Code 2.1.353 を使った。`--codex` と `--claude` に各 CLI 本体のパスを指定できる。起動用のスクリプトは使わず、単体で動くバイナリを指定する。外部通信を遮断できなければ終了する。両 CLI と同じ OS 向けの TokTock があれば、合成ログの検査後に MCP の登録、照会、削除も試す。

Wine で再現するには、Debian 版 Wine 10 の `usr` ディレクトリ、x64 用の zlib1.dll、Windows 版の各 CLI 本体を用意する。公式 npm パッケージ `@openai/codex@0.172.0-alpha.2-win32-x64` と `@anthropic-ai/claude-code-win32-x64@2.1.353` は取得時にレジストリの SHA-512 と照合した。次の例では `WINE_USR` をそのディレクトリ、`CODEX_EXE` と `CLAUDE_EXE` を各実行ファイルのパスとする。テスト用の Wine 環境は毎回作り直す。先に Windows 版をビルドしておく。検証に使う実行ファイルには、同じ版の ZIP を展開したものも指定できる。

```sh
python scripts/native_logs.py target/x86_64-pc-windows-gnu/release/toktock.exe \
  --codex "$CODEX_EXE" --claude "$CLAUDE_EXE" --wine-usr "$WINE_USR" \
  --also target/release/toktock
python scripts/native_logs.py target/release/toktock --wine-usr "$WINE_USR" \
  --also target/x86_64-pc-windows-gnu/release/toktock.exe
```

Linux から Windows 用の検証版を作るには、Rust 1.100.1、Python 3.12.14、zlib 1.3.2、GNU binutils 2.44 の `objdump` を使った。以下はソースを新しいフォルダーに展開し、専用の仮想環境を有効にしてから実行する。

```sh
rustup target add x86_64-pc-windows-gnu
uv pip install cargo-zigbuild==0.25.1 ziglang==0.15.2
SOURCE_DATE_EPOCH=1797717600 python packaging/windows/build.py --cross
sha256sum target/x86_64-pc-windows-gnu/release/toktock.exe
python packaging/windows/test_publish.py --package
```

実行ファイルの日時をそろえるために [SOURCE_DATE_EPOCH](https://sourceware.org/binutils/docs/ld/Options.html) を2026年12月19日22時00分 UTC に固定した。GNU 版の実行ファイルの SHA-256 は `fa0809937c15d8b97818933c7f446f7bef779dbc285974e930b086d1562fbae2`。ZIP は同じ版の文書を含めて作り直し、配布した `.sha256` と照合する。すでにビルド済みのフォルダーでは、日時の指定を変えてもリンクし直さないことがある。

Windows の開発環境では Visual Studio の C++ ビルドツール、Windows SDK、Rust の MSVC 版、Python 3.13 を使う。次のコマンドで ZIP を作り、展開後の動作と復元を試す。ZIP を使う人はこれらの開発用ツールをインストールする必要はない。

```powershell
cargo test --locked --target x86_64-pc-windows-msvc
python packaging/windows/test_publish.py
python packaging/windows/build.py
python packaging/windows/test_publish.py --package
python packaging/windows/smoke.py --console
python packaging/windows/console_events.py
python packaging/windows/parallel_mcp.py
python packaging/windows/performance.py --busy --repeats 1
python scripts/replay_check.py target/x86_64-pc-windows-msvc/release/toktock.exe --seeds 4
python packaging/windows/update_check.py --console
```

Windows では ZIP を書き込み可能な新しいフォルダーに展開し、標準ユーザーで `.\toktock.exe` を実行する。枠内へポインターを動かす。8秒待って畳まれることを確認し、`Enter`、`Space`、`2`、`3`、`4`、`Esc`、`d` の順に試す。画面の縦横を縮めて戻す。`q` で元の端末に戻り、`.\toktock.exe doctor` で DB の状態を確認する。

## 画面の記録

比較画像では同じ2ファイル、36応答の合成ログを旧版と新版で読み、同じ大きさで端末に書いた文字と色を左右に並べた。別添の GIF は7場面。枠の外に説明を加え、読める長さに合わせて表示時間を決めた。スライドが切り替わる間隔はアプリの処理時間を示さない。

ソースに収録した `docs/toktock.cast` は同じ版の操作試験で記録した84列×24行の端末出力で、テーマや画面サイズを比較した別添の GIF とは収録範囲が異なる。次の例で [agg 1.9.0](https://github.com/asciinema/agg/releases/tag/v1.9.0) を使って操作の様子を再生用の GIF にできる。

```sh
agg --font-family "DejaVu Sans Mono,Noto Sans Mono CJK JP" \
  --font-size 24 --line-height 1.32 \
  --theme 11111f,f3f1ff,151329,ff8980,c2f677,ffd372,7bb1ff,bc9bff,a9ebff,f3f1ff \
  --last-frame-duration 1 docs/toktock.cast TokTock-0.1.1-session.gif
```
