# 開発手順

1. 添付仕様を読み、公式の記録形式を比較する。記録の例と不明点を docs/LOG_FORMAT_RESEARCH.md に残す。実ログを持ち出さない。
2. 再現テストから始める。比較した設計、採用理由、保存する情報を docs/ARCHITECTURE.md に記す。scan、doctor、期間集計の順に実装し、重複と再起動を検証する。
3. UI/UX Pro Max で比較した案を端末の列と行に合わせ、docs/DESIGN_SYSTEM.md に記す。標準の起動経路から操作し、キー、ホバー、縮退、保存後の再起動を確認する。
4. MCP の契約と並行読み取りをテストする。配布用の ZIP を展開し、更新の成功と失敗をテストする。測定条件と結果を plans.md と docs/ に残す。
5. 差分と機密の混入を調べ、ローカル検証後に指定の空の非公開リポジトリだけに push する。Windows のクリーンビルドと展開テストに成功した ZIP だけを登録する。コミット、可視性、実行結果、ダウンロードしたファイルを照合する。

## 開発用スキルの再現

製品外の作業用フォルダーと新規の専用 CODEX_HOME を使う。既存の設定は移さない。以下のスキルは配布物には不要。

- [pstack の導入ガイド](https://github.com/HirotakaOKA/pstack-codex-port/blob/fafc4ab1577669832e8db6692bf737712f53bebe/distribution/README.md) の main を上記コミットで固定。distribution の Git tree は ecfad48d64d0edac9a55a9591c996200c1680b34。codex の 246b7554218a275e6c0cf0053188dc85872c5692 と同一。Node 24.22.3、Codex CLI 0.172.0-alpha.2、pstack 0.15.51-codex.1 を使用した。
- distribution で `node pstack.mjs verify` を実行する。`codex plugin marketplace list --json` と `codex plugin list --marketplace pstack-local --json` で競合がないことを確かめる。未登録なら `codex plugin marketplace add . --json`、`codex plugin add pstack@pstack-local --json` の順で登録。返された installedPath を使い `node pstack.mjs verify --cache <installedPath>` と一覧で版・有効状態・出所を照合する。
- 同じプロファイルの新しい会話で `$pstack:poteto-mode` を選ぶ。今回、配布元291件、キャッシュ、CLI の skills/list で60件の有効化を確認した。進行中の Cloud 会話には追加分が現れなかったので、照合済み本文の手順を手動で適用した。CLI のモデルを別途起動した実績や、ホストでのネイティブ選択の証拠とは区別する。
- [natural-japanese](https://github.com/coji/natural-japanese/tree/840bd400cbcb64c8b64d492a144da54fc05776c5/skills/natural-japanese) のガイドと調査レポートの基準を使う。利用者向け文書を作成し、スキルのディレクトリで `uv run scripts/lint.py --genre tech --json <文書>` と `uv run scripts/calques.py <文書>` を実行する。数値・操作は実物と照合する。
- [UI/UX Pro Max の README](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill/tree/0e3b53b6ee21e4c5e7c2b8a0a2daf55238f98eb2) を参照。専用ディレクトリで `npm install --ignore-scripts ui-ux-pro-max-cli@2.15.0`、`npx --no-install uipro init --ai codex --offline`。Git の cli/package.json（2.5.0）と npm 配布版は版が異なる。検索には npm 同梱の Python スクリプトを使う。検索条件は docs/DESIGN_SYSTEM.md に記す。
