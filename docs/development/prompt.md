# TokTock の受け入れ条件

Codex CLI と Claude Code の利用者が、端末を離れずに期間ごとの使用量と内訳を確認できるようにする。Windows x64 用のポータブルな集計ツールとして配布し、Linux でも同じコアをビルドできる構成にする。依頼者の構築指示書（2026-12-19、全660行、FR-01〜18、AT-01〜19）と追加の更新要件を以下に整理した。原本と作業履歴は配布しない。

## 機能と制約

- FR-01、02、11、16　Codex CLI と Claude Code の JSONL を自動検出し、手動で複数の場所を指定できるようにする。改行までを増分で読む。応答を一意化し、キャッシュと推論の内数を二度足さない。時刻・モデル・親子の関係が不明なら推測しない。訂正、再開、複製、破損、削除、異常終了でも、集計と読み取り位置を同時に確定する。
- FR-03、04　UTC で保存する。初期値は Asia/Tokyo。現地の今日、月曜始まりの今週、1日始まりの今月を同時に示す。期間は開始を含み終了を含まない。絞り込んだ総量を構成比の分母とする。
- FR-05〜10、14　小型の枠内に時刻、3期間、今週の上位2モデルと残りを表示。端末内で詳細、期間別推移、モデル・プロバイダー、設定、ヘルプ、診断を切り替える。キーボードだけで操作できる。対応端末ではホバーで展開。編集・操作中と固定時を除き、無操作で畳む。幅、色、罫線に応じて調整する。設定を検証し原子的に保存する。欠損、推定、未対応、更新遅延を示す。
- FR-12、15　ZIP を書き込めるフォルダーに展開して起動。通常利用は追加ランタイム、管理者権限、外部通信不要。既定では設定と DB をフォルダー内に保存。初版は Windows x64。OS 依存は境界に置く。
- FR-13　同じ exe の stdio MCP で期間、推移、モデル、セッション、収集状態を照会。TUI と同じ集計を使う。DB 読み取り専用。応答に時刻・範囲・鮮度・品質を含め、範囲・件数を制限。記録の収集、ファイル操作やコマンド実行をクライアントに許さない。
- 追加要件　GitHub の非公開 HirotakaOKA/TokTock の安定版に限定。更新の自動取得は明示的に有効にした時だけ。認証は gh に任せる。版、対象、正規メタデータ、ハッシュを照合し、適用と取得を分離する。検証に失敗したものは起動しない。前版、設定、DB を保護する。
- 会話本文、環境変数の中身、資格情報、生ログ、個人パスを履歴・配布物に入れない。集計対象は usage と必要なメタデータに限る。テストは合成データを使う。FR-17 の CSV、FR-18 の料金、契約の残枠、OS の外枠・最前面表示は初版の対象外。
- 目標は既存 DB の起動2秒以内、キー反応100 ms以内、100セッションでアイドル時の RSS 50 MiB 以下、CPU 平均1%未満。OS、データ量、測定時間、未検証条件を併記する。1000ファイルの取り込みと長時間動作も検証する。

## 0.1.1 の画面変更

- 基準は 0.1.0 の `e6cb57b1ff1b69de6603f29d08d849795ce6d20a`。変更は画面の描画、版、説明と検証に限る。ログ読み取り、SQLite、集計、キー割り当て、設定の形式、MCP、更新との互換性を維持する。
- コンパクト表示を優先する。濃い墨紫の背景と青紫のピクセル文字、シアンの案内、暖色のキーを使う。通常幅の概況に独自の立体文字を置き、狭ければロゴを縮めるか省く。参照画像や他製品の画面を同梱しない。
- 同じ合成ログと画面サイズで新旧の出力を比較する。文字と数字だけでも区別できること、日本語の幅、長い名前、単位、ダークとライト、色数、ASCII、NO_COLOR、縮小と復帰、キーとホバーを検査する。
- 旧版を残して、Windows ZIP、SHA-256、画面例、ソース ZIP と Git bundle を 0.1.1 と明記して別に納品する。

## 0.1.2

- Start at `4f9fab0fbdffe241ab90d6a0bb7ac4a02c145e68`. Keep the 0.1.1 layouts. Add a quiet horizontal violet, blue and cyan gradient and changing shade to both TT and TOKTOCK. Keep the lettering, pointer targets, selected row, charts and all data cells in place.
- Let users stop motion in Settings. Pause it when the mark is absent or the terminal reports lost focus. Keep ASCII, monochrome, NO_COLOR and low-color output still.
- Use English for all application text, CLI and MCP descriptions, notices, release text and shipped documents. Keep caller data, paths, models, arguments, identifiers, public keys and storage compatible.
- Check the final binaries with synthetic data. Compare time samples, verify English coverage, test the opt-out and old data, measure idle CPU and distinguish Wine from Windows.
- Keep all earlier artifacts. Deliver a separate 0.1.2 ZIP, SHA-256 file, recording as a GIF, source ZIP and Git bundle. Only use GitHub if HirotakaOKA/TokTock already exists, is private and grants write access.

## 成果物

- 配布用の Windows x64 ZIP と SHA-256、ライセンス表示、起動方法・実測値・制限事項を示した [README.md](../../README.md)、操作と復旧を説明する [利用ガイド](../documentation.md)。
- Cargo.lock で版を固定したソース、合成ログ、テスト、Windows のビルドと配布の手順、機密を含まない端末の録画。
- docs/LOG_FORMAT_RESEARCH.md と docs/DESIGN_SYSTEM.md、設計・MCP・更新の仕様、AT-01〜19 の結果と再実行手順、測定条件と結果。

## 進め方と完了条件

実装前に [計画索引](../tasks/README.md) から対象の計画を確認し、実装と検証は [開発手順](implement.md) に従う。調査と計画、収集と DB、TUI、MCP と配布、性能検証の順で進める。開発用の外部スキルは指定の用途だけに使う。

自動テストと実際の画面・クライアントからの操作を確認する。実ログと合成例、Windows と互換環境の結果を区別する。確認が残る受け入れ条件を合格として扱わない。

0.1.1 ではリポジトリを新規作成しない。既存の HirotakaOKA/TokTock が非公開で書き込みも許可されていることを確認できたときだけ、検証した最新の main を push する。既存の内容や保護設定は変えない。Windows のクリーンビルド、展開後の起動、集計、MCP に合格した ZIP を非公開リリースに登録する。公開範囲、main、タグ、実行結果、配布バイト列が一致して初版配布を完了とする。

## 0.2.0

- Add optional Codex account limits to 0.1.2 as one change. Preserve English throughout the product, Windows x64 portable packaging, the existing token index, update rules and read-only MCP contract. Keep older releases intact.
- Opt in before starting Codex. Use the installed official App Server. Verify provider, active user and workspace. Never parse credentials, persist raw messages, fall back across accounts, infer percentages from logs or add different buckets.
- Classify windows by duration. Keep unrecognized windows and history in SQLite, deduplicate captures and support retention. Read only verified cache data from MCP. Distinguish unavailable, failed and stale readings.
- Show a responsive used-percentage bar for the official week above the three local calendar totals. Show optional short-term usage, local reset times, countdowns and last read in details. Preserve mouse, keyboard, motion controls and static fallbacks.
- Test the [15 acceptance cases](../ACCEPTANCE.md), protocol and release paths without personal logs or credentials. Label simulated data, Wine and unverified live account checks accurately. Publish only to a verified writable private HirotakaOKA/TokTock.

## 0.2.1

Keep the 0.2.0 static artwork, palette, shadows and English labels. Animate both Ts, then the seven letters on entry to Overview, using center-based scale and depth-linked shadows. Keep data, charts, hit areas and frame boundaries fixed. Respect disabled and reduced motion, terminal capabilities and visibility. Stop high-frequency polling at rest. Use no additional fonts, rotation, recordings, frame assets or renderer comparisons. Preserve collection, quota, SQLite, MCP and portable updates. Verify Windows x64 and Linux separately, label emulation and report the [nine motion criteria](../ACCEPTANCE.md#version-021).
