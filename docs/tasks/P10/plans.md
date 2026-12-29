# P10 Windows デスクトップの Dagu 運用

試行当時の Windows DAG は `git show 850c8e9:.dagu/workflows/toktock-windows.yaml` で確認できる。現在の手順は [開発 DAG の説明](../../../.dagu/README.md) を参照。Dagu のフォルダーへの同期を取りやめたため、同期コマンド、Codex Hook、配置先のコピーと専用 worktree を撤去した。

| 項目 | 状態 | 記録 |
| --- | --- | --- |
| W01 手動試行 | 検証済み | 試行版 `3d36db5` の Dagu 実行で全7ステップが成功した。試行 ZIP とチェックサムは `target/dagu-pilot-artifacts/` に退避した。 |
| W02 CI 検証 | 原本の検証を継続 | Windows CI の `dagu validate .dagu/workflows` を維持する。 |
| W03 Hook 自動反映 | 取消 | 同期運用の取りやめに伴い、専用 Hook と設定を削除した。 |
| W04 Low 開発タスクの手動試行 | 検証済み | [W04 の検証記録](#w04-low-開発タスクの手動試行) |
| W05 Low 開発のエラー再発防止 | 検証済み | [W05 の計画と検証記録](#w05-low-開発のエラー再発防止) |
| W06 High 開発の手動試行 | 検証済み | [W06 の計画と検証記録](#w06-high-開発の手動試行) |
| W07 Overview の範囲表示の改修 | 検証済み | [W07 の原因記録と検証結果](#w07-overview-の範囲表示の改修) |
| W08 Low のコンパイル修正と最終検証の分離 | 検証済み | [W08 の検証記録](#w08-low-のコンパイル修正と最終検証の分離) |
| W09 Overview の Month 横軸 | 検証済み | [W09 の原因記録と検証結果](#w09-overview-の-month-横軸) |
| W10 High のコンパイル修正と部分成功 | 検証済み | [W10 の検証記録](#w10-high-のコンパイル修正と部分成功) |
| W11 High・Low の選択的参照 | 検証済み | [W11 の計画と証跡](W11.md) |
| W12 High の検証・独立レビュー・初期差分 | 検証済み | [W12 の計画と証跡](W12.md) |
| W13 Dagu High の検証証拠と異常停止後の復旧 | 検証済み | [W13 の計画と証跡](W13.md) |
| W14 Dagu Low の検証証拠と異常停止後の復旧 | 検証済み | [W14 の計画と証跡](W14.md) |
| W16 公式 Coding Agent Loop | 移行試験済み | [移行と検証](W16.md) |
| デマンド・Activity の提出 | マージ済み | [PR #10](https://github.com/HirotakaOKA/TokTock/pull/10) の製品 12 ファイルを `0661c1f` で統合。W16 の実行 `c9c57a70eb6b` は AC-025〜029 の実機確認待ち。[再発防止](demand-activity-lessons.md)・[スキルの改善提案](dagu-skill-proposals.md) |

> 旧環境の履歴。掲載当時のファイルは `git show c5a6be8:.dagu/README.md` のように確認する。現在の開発手順は [開発 DAG](../../../.dagu/README.md) と [W16](W16.md) を参照。

## W04 Low 開発タスクの手動試行

承認済みの計画に沿って、基点 `b3689367114fdd28aeaea09dea9a563c79b5d0db` から `codex/dagu-desktop-operations` に 開発 DAG（当時の `.dagu/workflows/toktock-development-low.yaml`） と 起動スキル（当時の `.agents/skills/dagu-development-low/SKILL.md`） を追加した。

- 実装コミット `bc7140636b221e76543f3ffe5ade77fce9aa2af5` を基点にした Dagu 2.31.1 の実行で Local Codex の編集提案、`git diff --check`、配布テスト20件、読み取り専用の差分レビューが合格した。試行の README 変更は `10af3e6b880ac350cfff12734c0e1c7f8f81833d`。成果物とログは `target/dagu-development/<実行ID>/` に保存した。
- Windows 上の Codex 書き込みサンドボックスでファイル操作が起動できなかったため、Codex の読み取り専用の編集案をランナーが検証して適用する構成にした。失敗した試行の worktree とログも同じ親フォルダーに残した。
- Python 3.13 で 回帰テスト（当時の `.dagu/test_development_low.py`） 5件が合格した。初回成功、修正後成功、修正2回で停止、対象外編集の拒否、中断後の引き継ぎを検証した。Windows CI に同じテストを追加した。変更対象は既存ファイル1件以上の Low タスク。Medium・High、状態からの自動再開、push・PR は後続段階で扱う。

## W05 Low 開発のエラー再発防止

作業ブランチは `codex/dagu-desktop-operations`、基点は `35f0425a00df652b8fec29cf810cb534a7aa3425`。

- 実行ではログイン後にモデルが拒否された。指定モデルを worktree 作成前に実際の Codex CLI で照会し、利用できない場合はモデル名とログを案内する。
- 実行では手書きの整形修正が再び `cargo fmt --check` に失敗した。今回変更した Rust ファイルを `rustfmt` で整形してから、差分範囲と既存のリポジトリ全体の整形チェックを検証する。
- 同実行の2回目の修正案は、1件が同一内容だったため、実変更2件も適用されなかった。同一内容を省いて実変更を検証する。実変更ゼロ、対象外パス、一致しない実変更は書き込み前に停止する。

### 検証結果

- 実機の Dagu 2.31.1 で、実行が `gpt-6.2-sol` をモデル照会で拒否し、worktree を作らず停止した。実行 は `gpt-5.6-luna` の照会を通過し、README の試行コミット `38dc5d68e9da1c746ec580ce276e6245921193d7` を作った。
- 元の Rust の編集案を隔離ディレクトリで再生した。初回案の整形差分を再現し、変更ファイルへの実際の `rustfmt` 適用後に整形確認が合格した。2回目の修正案は同一内容の1件を省き、実変更2件を適用できた。以前の試行 worktree とコミットは保持した。
- Python 3.13 の回帰テスト9件、DAG 2本の `dagu validate`、スキルの構文確認が合格した。

## W06 High 開発の手動試行

試行対象の基点は `b78f6a3efdf62f1b641226b85664227f859c32ec`。作業ブランチ `codex/dagu-desktop-operations` の `375edfc19809f9b6464d1a1c526b5180e3d33efa` に、計画 DAG、実行 DAG、High スキルを追加した。

- 独立レビューに合格した計画をハッシュで指定して手動承認する。許可した既存ファイルを対象に、分岐・合流する依存を1件ずつ実行する。
- 各タスクのテスト・独立レビュー、ローカル取り込み、同じ統合SHAの回帰テストと全体レビューを確認する。
- Low と High の回帰テスト、現行 Windows 版 Dagu での原本検証と直接起動を確認する。

### 検証結果

- Windows の Dagu 2.31.1 で、試行 の計画 DAG と実行 DAG が成功した。既存の `README.md` だけを編集する4タスクで、`a → b`、`a → c`、`b と c → d` を依存順に1件ずつ実行した。4件とも個別テストと独立レビューが合格した。
- ローカルの統合コミット `1faae6f0bf62bc042ac2499d5f06a5b863d4d494` で、Rust の整形・Clippy・テスト、Windows 配布テスト20件、独立した全体レビューが合格した。同じ SHA を検証した記録は `target/dagu-development-high/<実行ID>/result.json` に保存した。
- Python 3.13 の回帰テスト16件（Low 9件、High 7件）、DAG 4本の `dagu validate`、High スキルの構文検証が合格した。

## W07 Overview の範囲表示の改修

承認済みの改修計画に沿って、Today の横軸は `HH:mm`、30 days はグラフ左上に対象月 `yyyy/mm`、横軸に `dd`、12 months の横軸は `yyyy/mm` とする。30 days が月をまたぐ場合は開始月と終了月を併記する。計画の読み取り元は `codex/dagu-desktop-operations` の `9ccc21a61032d06db58222f1499b07c4d3cf9806`。Dagu Low 実行の基点は、前回の変更を含む配置版 `c72ad5c8815e8cf3aaae733982577cd021b22da7`。

### 実装漏れの原因

- 前回の Dagu 実行では、依頼をプリセット別の合格条件に落とす際に Today の時刻、30 days の曜日・時刻、12 months の日付・曜日・時刻を省いた。手動で引き継いだ `c72ad5c` は、その狭い合格条件に沿って表示した。配置済みバイナリの SHA-256 は同コミットのビルドと一致した。
- 変更したのは Overview の Trend 見出しに付く期間ラベル。上部の `Range` 行とグラフ横軸は別の描画経路だった。前回の回帰テストはラベル生成関数が短い文字列を返すことを確認したが、実際の Overview に必要な項目が見えるかは確認していなかった。配置後の検証はバージョンと SHA-256 の照合までだった。
- 横軸は粒度ごとに時刻、月日、年月のいずれかを描画しており、全区間のラベルが収まらない幅では全目盛りを省略していた。

### Dagu Low の受入条件に反映する再発防止策

- 実行前に各プリセットの必須項目、開始・終了の意味、表示位置を具体的な表示例にし、`request.json` の合格条件とテストに同じ内容を書く。
- 固定日時で Overview を通常幅と狭幅で描画し、横軸と 30 days のグラフ左上に指定形式が見え、目盛りが重ならずに棒と対応することを確認する。年・月またぎと設定タイムゾーンに加え、既存の 24h・Month と Trend ページを回帰確認する。
- 完了報告には Dagu の実行 ID、実装コミット、Windows x64 での画面確認を残す。配置する場合は確認したバイナリと配置先の SHA-256 を照合する。

### 検証結果

- Dagu Low は2回の自動修正後も、生成された回帰テストに存在しない `App::test` 呼び出しが残り、Clippy のコンパイル段階で停止した。失敗時の差分とログは `target/dagu-development/<実行ID>/` に保存した。
- 同じ worktree で、実在する `App::new` を使った画面テストに修正し、目盛りを棒の区画に合わせた。専用ブランチの実装コミットは `dbcb5dc47413fb01adc08370c8e59849ea53ff5d`。整形、Clippy、Windows x64 の Rust テスト171件、配布処理テスト20件が合格した。固定日時の画面テストでは30 days の単月・年またぎ・3か月にまたがる期間も確認した。
- Windows x64 の開発ビルドを実行し、ConPTY の44列と96列それぞれで3プリセットの横軸と30 days の月表示を確認した。確認した実行ファイルの SHA-256 は `a0be95f66d8de0b091ae9c36921f0448572e24d487143e4eb060b01bce259d78`。結果は `manual-conpty.log` に保存した。

## W08 Low のコンパイル修正と最終検証の分離

承認済みの計画に沿って、`codex/dagu-desktop-operations` の `9ccc21a` を基点に Low ランナー（当時の `.dagu/development_low.py`） を改修した。実装は `5f4fb8fcfbde9d8951c641adf7c6af299a945b89`。実行時間とコンパイル修正回数に上限を設けず、停止条件（当時の `.dagu/README.md`） に従って手動で引き継ぐ。

- Windows の Dagu 2.31.1 で DAG 4本の構文検証に合格した。Python 3.13 の回帰テスト26件で、最終検証・レビューの単発実行、失敗時の証跡とコミット抑止、差分変更の検出、High の共通修正上限2回を確認した。Low スキルの構文検証も合格した。
- 小規模な Rust プロジェクトでテストの未定義変数を順に置換し、実際の `cargo check --all-targets` が3回連続で失敗した後、4回目に合格した。編集案は固定し、各回の最新診断を確認した。ログは `target/dagu-development/cargo-low-1h6kjmn6/compile-0.log` から `compile-3.log`。
- 実行では置換元の日時文字列が一致せず、書き込み前に停止した。新しい依頼で置換箇所を1行に絞り、実行で `src/clock.rs` の日時テストに入力例を1件追加した。コンパイル失敗は0回。差分検査、整形、Clippy、Windows x64 の Rust テスト169件、配布処理テスト20件、独立レビューが各1回で合格した。
- 実行記録は `target/dagu-development/<実行ID>/` に保存した。成功時の `stages.log`、`result.json`、`changes.patch` を確認し、候補差分と専用ブランチのローカルコミット `5d56e57ebee12b06cef8ba50be11363082cc409e` の差分が一致した。

## W09 Overview の Month 横軸

承認済みの修正計画に沿って、日単位の Month の横軸に年月内の日付を `dd` 形式で表示する。ランナーは `4213f6f`、Dagu Low 実行の実装基点は配置版 `dbcb5dc47413fb01adc08370c8e59849ea53ff5d`。

前回は Month を表示の維持対象とし、実画面の描画テストから外していた。Month が通る従来の横軸は日単位の目盛りに1日あたり6列を要求するため、31日ある月は186列未満で目盛りを一括で省略した。今後は横軸の変更時に、維持対象も含めて各プリセットを通常幅・狭幅で描画し、横軸に表示すべき目盛りを確認する。

Dagu Low はコンパイル失敗0回で実装を通過し、最終検証の画面テストで停止した。生成テストが Month の期間見出しを年月単独の行として比較していた。ログは `target/dagu-development/<実行ID>/check-3.log`。DAG を再実行せず、保存された worktree で画面テストを修正し、30 days の従来の描画分岐を維持する形に調整した。

手動修正のローカルコミットは `8c46d429ec305e7402913198854d1ad080f185ab`。差分検査、整形、Clippy、Windows x64 の Rust テスト171件、配布処理テスト20件、独立レビューが合格した。固定日付の描画テストで31日ある月とうるう年2月を、Windows x64 開発バイナリの ConPTY 確認で44列と96列の Month、Today、30 days、12 months を検証した。実行フォルダーに `manual-result.json`、`manual-test.log`、`manual-conpty.log`、`toktock.exe` を保存した。

承認済みのマージ計画に沿って、Overview の表示修正3件を [PR #9](https://github.com/HirotakaOKA/TokTock/pull/9) で GitHub の `main` に取り込んだ。マージコミットは `b13bcccdcbe5764f0f2a681b4ca70f3154d2bb58`。同コミットから Windows x64 v0.4.1 をビルドし、44列・96列の表示を確認した。ローカルの `dist/` に実行ファイル、ZIP、SHA-256 を配置し、照合結果を `target/main-overview-merge/dist-verified.json` に保存した。 [マージ後の Windows CI](https://github.com/HirotakaOKA/TokTock/actions/runs/51903925737) は、Quota の表示待ちによる初回停止後、同じコミットの再実行で合格した。

## W10 High のコンパイル修正と部分成功

承認済みの計画に沿って、`4213f6f` を基点に `0879bc82f6700d2bfd4a37d22c8db7a1e0ba08bd` で High ランナー（当時の `.dagu/development_high.py`） を改修した。Low とコンパイル修正を共用し、個別検証とレビュー（当時の `.dagu/README.md`） は High で初回を含め各2回、Low で各1回とした。計画の承認方法と既存の2本の High DAG は維持した。

- Windows で Python 3.13 の回帰テスト33件（High 15件、Low 18件）、Dagu 2.31.1 の `dagu validate .dagu/workflows` 4本、High スキルの構文検証が合格した。統合0件、保留の連鎖、部分成功時の回帰失敗、証跡の不一致、中断、全体レビューの指摘も確認した。
- 小規模な Rust プロジェクトでテスト内の未定義変数を固定の編集案で置換した。`cargo check --all-targets` は3回失敗し、4回目に合格した。差分検査、整形チェック、Clippy、Windows x64 テスト、模擬レビューは各1回。記録は `target/w10-rust-m3drh79o/record.json` と `stages.log`。

### Windows での High DAG 実行

W06 の承認済み計画と保存済み Codex 応答を2つの隔離した Git 複製で再生した。新規のモデル呼び出しは行っていない。両方で計画の SHA-256 を照合し、実際の Dagu、Git、Clippy、Windows x64 の Rust テスト169件、配布処理テスト20件を実行した。初回は隔離先のライブラリパスが262文字以上となり、リンク時に LNK1104 が発生した。試験環境だけ Cargo の出力先を短くして再実行し、両方の回帰テストが合格した。

| 試行 | 結果 |
| --- | --- |
| 全件成功 | A〜D を統合。回帰・全体レビュー・`result.json` の SHA が `b8e5026af1b448eadf61dcef5175361b4526327e` で一致。終了コード0。 |
| 部分成功 | B のレビューに2回指摘を注入。C は A から成功し、D は保留。A と C の統合 SHA `33e54d769a082c1f63ab799008b0e3fcf4d86fd3` で回帰のみ合格。全体レビューと `result.json` を省き、想定どおり終了コード1。 |
