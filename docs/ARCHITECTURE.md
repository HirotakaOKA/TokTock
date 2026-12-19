# 使用量を保存して表示するまで

収集側がログの各行を読み、使う項目を選んで正規化する。SQLite に残すのは件数、使用量、時刻、検証したモデル名、識別子のダイジェストと出典の区分。DB には本文と生のパスを保存しない。手動で入力した収集先は設定ファイルに残る。集計側は期間とフィルターを受け取って結果を返す。端末と MCP はこの処理を共有する。

## 技術の選択

Windows x64 で利用者に別の実行環境を要求しないため、Rust と [rusqlite](https://docs.rs/rusqlite/) の bundled 構成を採用した。時刻は UTC で保存し、[Jiff 1.1.1](https://docs.rs/jiff/1.1.1/jiff/) で現地時間に換算する。画面は [Ratatui](https://ratatui.rs/)、入力は [Crossterm](https://docs.rs/crossterm/latest/crossterm/event/)、stdio は [公式 Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) を使う。OS 固有の処理は端末入出力、保存先の判定、ファイル操作と更新処理に置く。依存の正確な版は Cargo.lock で管理する。

Linux の疑似端末で、Crossterm 0.29.0 のマウス移動、フォーカス喪失と復帰、リサイズ、終了キーを試した。SQLite 3.55.0 が組み込まれた。Windows Terminal のホバーはこの試験から判断できない。

## 日付が変わる時刻

TUI、CLI と MCP は `src/clock.rs` と `src/aggregate.rs` を共有する。`jiff-tzdb` 1.0.0 に収録された [IANA 2026f](https://data.iana.org/time-zones/tzdb/NEWS) を実行ファイルに含めた。タイムゾーン名を OS の設定や外部ファイルから取得する必要はない。日本時間は `Asia/Tokyo` を使う。各地の時差が改定された場合は、時差データを更新したアプリを配布する。

今日、月曜始まりの今週、1日始まりの今月は現地の日付で区切る。午前0時が存在しない日はその日の最初の時刻から始める。午前0時が2回ある日は早い方を採用する。時間別の推移は、正時より前に時差が変わる場合、その時点でも区切る。`tests/periods.rs` では、日付が飛んだサモア、30分単位の夏時間、2026年に時差の扱いが変わったカナダの3都市を検査した。

DB には UTC の Unix 時刻をミリ秒に切り下げて記録する。検索区間の開始と終了はミリ秒に切り上げて比較し、開始を含め、終了を除く。時刻が欠けた応答は期間の集計から外し、診断に残す。

## 収集の単位をどう決めたか

ファイルごとの総数を足すと、同じ履歴のコピーを除けない。応答ごとに1行だけ残すと、採用したファイルが消えたときにもう片方の記録に戻せない。そこで各ファイルの記録を保存し、集計には応答ごとに1件を選ぶ。集計対象の選択と読み取り位置を同じトランザクションで更新する。

|判定条件|設計案 A|設計案 B|採用方針|
|---|---|---|---|
|再起動|既読部分を照合|境界を照合して定期検査|追記時に既読部分も照合する|
|複製|同一応答と累積区間を照合|応答優先で累積の重なりを判定|応答を優先。重複の疑いがある値は診断に保留分として示す|
|訂正|最後の完全な行|確定した応答を優先|確定の印、品質の順に優先する。Codex の同じ時刻の応答では、モデル名を直接記録した行を優先する。同じファイルで同条件なら後の行を使う|
|削除|正常に探索した後で除去|読めない場合は前回分を保留|探索失敗と削除を区別する|
|負荷|読み直しは増えるが検出が早い|背景での検査が複雑になる|変更なしのファイルはメタデータで判定。手動で完全な再検査もできるようにする|

同じモデル設定を引き継いだ2案を比較した。別ベンダーの審査はない。設計上の仮説は再スキャン、訂正、削除、プロセス強制終了の試験で確かめた。

## モデル名の出典

DB 形式4で `records.model_from_turn` を追加した。ターンの指定を使った件数は、確定した集計対象だけを選ぶ `usage` ビューを通して求める。ファイルの読み取り位置には解析処理の版を保存しており、版5への移行後は未変更のログも初回に読み直す。取得できなかったファイルは前回の結果を残すため、再読できるまでは旧版の結果が混ざる。MCP と集計コマンドは形式の変更を行わない。

## 並行処理と復旧

SQLite の [WAL](https://www.sqlite.org/wal.html) を使い、収集側と表示側で接続を分ける。収集処理は `data/collector.lock` に対する OS のファイルロックで1つに制限する。SQLite が使用中の場合は最大3秒待つ。MCP からは読み取り専用で開き、同じ照会の結果を一貫させる。実行中に DB ファイルや -wal、-shm を個別に移動しない。

## どのファイルを読むか

Windows では [GetDriveTypeW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getdrivetypew) でネットワークドライブを除外する。ログを開いたら、同じハンドルから [GetSecurityInfo](https://learn.microsoft.com/en-us/windows/win32/api/aclapi/nf-aclapi-getsecurityinfo) で所有者の SID を取得する。[GetTokenInformation](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation) で取得したプロセスの利用者と [EqualSid](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-equalsid) で照合する。Linux では開いたファイルの所有者 UID と実効 UID を照合する。

この検査はログを開いて読むときに行う。読み取れない場合は直前の集計値を残し、診断に表示する。信頼できるローカルの保存先を前提とし、上位フォルダーのすり替えや同じアカウントで行われる改変まで防ぐものではない。

## 同じ大きさのファイルが置き換わったら

Windows では [GetFileInformationByHandleEx](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex) で [ファイル ID とボリュームの情報](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info) を取得する。128ビットの ID を取得できないときは [GetFileInformationByHandle](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfileinformationbyhandle) のファイル番号を使う。取得できれば [ChangeTime](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_basic_info) も加え、ハッシュ値だけを DB に残す。Linux ではデバイス番号、inode 番号、状態変更時刻を使う。

これらの識別情報、更新時刻、サイズ、解析方法の版が同じなら、通常はファイルの中身を読み直さない。サイズが増えた場合は確定済みの部分をすべて照合する。ファイルが置き換わっていても、確定済みの部分が一致したときだけ続きから解析する。読み取りの途中で変化した場合はそのファイルの更新を取り消す。時刻の精度が粗いファイルシステムなどで全項目が同じなら、`scan --verify` で本文を保持せずに全件を再検査できる。
