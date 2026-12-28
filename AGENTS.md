# TokTock のエージェント向けルール

- 報告とエージェント間のやり取りには、[$caveman](.agents/skills/caveman/SKILL.md) を利用すること。
- コーディングとリファクタリングには、[$ponytail](.agents/skills/ponytail/SKILL.md) を利用すること。
- 複数セッションにまたがる作業は、[計画索引](docs/tasks/README.md) を起点に [$manage-long-running-work](.agents/skills/manage-long-running-work/SKILL.md) に従って管理すること。

## 資料の探索と更新

- `docs/` の資料は、場所が分かれば直接開く。不明なら [資料一覧](docs/README.md) か最寄りの README から目的に合うリンクだけをたどる。案内が足りない場合は、候補のフォルダ内から検索する。
- 資料やフォルダの配置・用途を変えたら、該当する README と親の案内、影響を受けるリンクを更新する。新しい管理フォルダには用途と相対リンクを記した README を置く。移動時は新旧両方の親を確認する。
- 整理のために既存項目を移動・改名するときは、移動元・移動先・理由・参照元への影響を示し、承認された項目だけを移動する。

## 設計資料とコードマップ

- 新機能や公開契約・データモデルの重要な変更を設計するときは、Spec Kit（`$speckit-specify` / `$speckit-plan`）で対象の `specs/<feature>/` を作成・更新する。小規模な不具合修正や文書整備は既存の計画・依頼で扱える。
- 主要な入口・処理順・モジュールの責務が変わったら、`$codemap` で `CODEMAP.md` の該当フローを更新する。
- サービス境界・主要なデータストア・外部連携・デプロイ構成が変わったら、`$project-blueprint` で `project-blueprint/` の該当箇所を更新する。
- 複数コンポーネントにまたがる処理や、再試行・非同期処理・権限の変更をレビューするときは、`$codebase-workflow-mapper` で対象コミットの該当フローを HTML に出力する。

## Loom による並列作業とレビュー

<!-- loom:auto-pr HirotakaOKA/TokTock -->

- このリポジトリではグローバルスキル `$loom`（`~/.codex/skills/loom/SKILL.md`）を使う。着手時に計画へ機能ごとの必須タスク・担当・依存先・基点 SHA を記録する。計画のない小規模修正は依頼単位で扱う。独立した作業は worktree を分け、共有箇所は順に変更する。
- 通常開発と Dagu Development の完了時に、親の担当エージェントが `$loom review` を実行する。今回の機能の全タスク・受入条件・統合テストが同じ提出版で合格したら、`review/<機能ID>` を自動作成し、`HirotakaOKA/TokTock` へ push して `main` 宛ての PR を1件作成または再利用する。ローカル限定や送信禁止の指示を優先する。対象範囲・起点・送信先・権限が不明なら保留する。
- Dagu 内部のブランチや実行手順は維持し、最終結果と検証記録を確認する。部分成功、手動確認待ち、他セッションの作業、未提出の過去の成果、調査・試行・スキルの導入検証は自動提出しない。
- `main` へのマージと、ローカル・GitHub・Dagu のブランチや worktree の削除には、それぞれ対象を示してユーザーの承認を得る。承認後の変更は再確認する。実行記録や再開に必要な作業先を保持し、マージ後は以下の Windows ビルド手順に従う。

## 作業フォルダーの管理

- 新しい作業先はリポジトリ配下か OS の一時領域（Windows は `%TEMP%`）に限定する。ドライブ直下に作業フォルダーを作らない。パス長・容量・権限に問題があれば、範囲内で短縮するか、範囲外への作成前に場所と理由を示して承認を得る。
- 実行前に絶対パスを確認し、リンク先も含めて範囲を守る。長期の worktree、Dagu の履歴・証跡は Git のローカル除外を確認した `.worktrees/` 等に分離し、`cargo clean` の対象外に置く。再生成できるビルド出力は各作業先の `target/` に分ける。
- 一時検証は実行別に隔離し、終了時に証拠を保全して自動回収する。今回作成した使用終了済みの一時ファイルだけを対象とし、未コミット変更や登録済み worktree、再開に必要な資産は残す。終了時は残存先と理由を報告する。

## Dagu 開発

**通常の開発では `$dagu-development` を原則使用しない。** 実装・検証・独立レビューは Codex の標準機能で進める。

ユーザーが Dagu の使用を明示的に指定した場合に限り、ユーザー版 `$dagu-development`（`~/.codex/skills/dagu-development/SKILL.md`）と [開発 DAG の手順](.dagu/README.md) を使う。既存の実行には開始時の DAG と対応する手順を使う。親が同じ統合 SHA の必須検査、独立レビュー、必要な実機確認と完了記録を照合し、提出可否を `$loom review` で判断する。子の Codex は提出や再帰起動をしない。

## main へのマージ

- `main` にマージしたら、そのコミットから `python packaging/windows/build.py` で Windows x64 リリース版をビルドし、`target/x86_64-pc-windows-msvc/release/toktock.exe` を `dist/toktock.exe` にコピーすること。同じビルドの配布用 ZIP と SHA-256 チェックサムも `dist/` に更新すること。
- マージ作業を完了する前に、`dist/toktock.exe` と ZIP 内の実行ファイルが一致し、ZIP の SHA-256 がチェックサムと一致することを確認する。生成物はローカルの `dist/` に置き、Git の追跡対象から外す。

## GitHub Release の完了条件

- 配布の依頼では、PR のマージと Actions の成果物の保管は中間工程。公開 Release ページを開けて、`TokTock-Windows-x64.zip` と `TokTock-Windows-x64.zip.sha256` を未ログインで取得できることまで確認する。
- [Windows の公開手順](docs/UPDATES.md#publish-a-windows-release) に従う。既存タグ・Release と重複しない版を決める。保護された `main` のタグ先と合格した Windows CI のコミットを照合し、タグ、Cargo の版、ZIP の manifest、展開した x64 実行ファイルの `--version` を一致させる。
- 配布する ZIP を Windows x64 で展開・起動し、公開後は再取得した ZIP を、公開チェックサムと照合する。検証に失敗した下書きは公開せず、既存のタグや Release を上書きしない。
- 完了報告に公開 Release URL、コミット SHA、ファイル名、照合値と起動検証結果を含める。未公開や失敗の場合は、その項目と理由を明記する。

## フォルダー構成

- [src/](src/) は Rust の本体。ログ収集と照合は [collectors/](src/collectors/) と [scan/](src/scan/)、端末画面は [tui/](src/tui/)、Codex 利用枠は [quota/](src/quota/)、ポータブル版の更新は [update/](src/update/) にある。
- [tests/](tests/) は統合テストと [合成ログ](tests/fixtures/)。[examples/](examples/) には利用枠テスト用の模擬サーバーがある。
- [scripts/](scripts/) はログ収集、画面、MCP、性能の検証に使うスクリプト。
- [config/](config/) は [設定例](config/config.example.toml)、[.cargo/](.cargo/) は Cargo のターゲット設定。
- [packaging/windows/](packaging/windows/) は Windows ZIP の生成、展開試験、リリース処理。[.github/workflows/](.github/workflows/) に Windows CI の定義がある。
- ビルド出力は `target/`、最新の Windows x64 実行ファイル・配布用 ZIP・チェックサムは `dist/` に置く。
- [docs/](docs/) は [利用ガイド](docs/documentation.md)、設計、MCP 契約、検証記録。[docs/development/](docs/development/) に要件と開発手順、[docs/tasks/](docs/tasks/) に長期計画がある。
- [.agents/skills/](.agents/skills/) は Codex のプロジェクトスキル。[.agents/plugins/](.agents/plugins/) にローカル配布元の定義、[plugins/pstack/](plugins/pstack/) に pstack 本体がある。
