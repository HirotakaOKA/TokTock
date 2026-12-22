# TokTock のエージェント向けルール

- 報告とエージェント間のやり取りには、[$caveman](.agents/skills/caveman/SKILL.md) を利用すること。
- コーディングとリファクタリングには、[$ponytail](.agents/skills/ponytail/SKILL.md) を利用すること。
- 複数セッションにまたがる作業は、[計画索引](docs/tasks/README.md) を起点に [$manage-long-running-work](.agents/skills/manage-long-running-work/SKILL.md) に従って管理すること。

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
