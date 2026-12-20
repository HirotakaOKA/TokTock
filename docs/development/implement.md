# 開発手順

## Version 0.2.1

Start from the 0.2.0 checkout and preserve a release binary with motion disabled for the resting-cell test. Read the masks, existing half blocks, static palette, layout limits and event loop. Implement the shared glyph transform directly. Verify the production PTY and extracted Windows executable, including the nine individual outlines, deadlines, interruption, resize, migration and quota countdown. Use [the motion tests](../ACCEPTANCE.md#version-021) and [measurement procedure](../PERFORMANCE.md#version-021). Keep the single evidence sheet outside both source and product archives.

## Version 0.2.0

Use 0.1.2 as the comparison build. Inspect the [installed App Server protocol](../LOG_FORMAT_RESEARCH.md#codex-account-limits-investigated-for-020) and current official README before changing quota handling. Keep network-dependent reads opt-in. Work directly, without restarting the earlier automation mode. Use the pinned UI/UX Pro Max searches from [the display guide](../DESIGN_SYSTEM.md) for percentage displays, contextual updates and accessible warnings.

Keep RPC, identity checks, storage and worker lifetime in `src/quota/`. Use `examples/quota_fixture.rs` only with synthetic data in a temporary directory. Run the [offline suites and signed-out probes](../ACCEPTANCE.md). The tests never require a user to share a login or an authentication file. Check both an ordinary ZIP upgrade and a verified offline update fixture against the previous package.

## Version 0.1.2

Keep the 0.1.1 code and ZIP as the upgrade fixtures. Use the [0.1.2 test commands](../ACCEPTANCE.md) with synthetic data. Run `scripts/motion_check.py` from a POSIX terminal and check the extracted Windows executable separately. The packaged documentation, release text, and all human-readable product strings use English. Earlier Japanese writing instructions apply to older releases.

For this update, the user stopped poteto-mode after the initial work. The remaining implementation and release checks ran directly. The older setup notes below describe the prior environment.

## 作業単位

要件は [受け入れ条件](prompt.md) を参照する。[計画索引](../tasks/README.md) から対象計画と作業項目を特定する。作業前に未完了の項目、関連ファイル、受け入れ条件、現在の差分を確認する。利用者の作業を残し、関係のない修正を混ぜない。

実装・検証・文書更新を一組にして、検証した単位ごとにコミットする。外部権限や環境が不足する場合は、対象の作業項目に保留理由と解除条件を記録し、独立して検証できる作業を続ける。

## 実行順

1. 添付仕様を読み、公式の記録形式を比較する。記録の例と不明点を docs/LOG_FORMAT_RESEARCH.md に残す。実ログを持ち出さない。
2. 再現テストから始める。比較した設計、採用理由、保存する情報を docs/ARCHITECTURE.md に記す。scan、doctor、期間集計の順に実装し、重複と再起動を検証する。
3. UI/UX Pro Max で比較した案を端末の列と行に合わせ、docs/DESIGN_SYSTEM.md に記す。標準の起動経路から操作し、キー、ホバー、縮退、保存後の再起動を確認する。
4. MCP の契約と並行読み取りをテストする。配布用の ZIP を展開し、更新の成功と失敗をテストする。測定条件と結果は [試験記録](../ACCEPTANCE.md) または [性能測定](../PERFORMANCE.md) に残し、作業項目からリンクする。
5. 差分と機密の混入を調べ、ローカル検証後に指定の空の非公開リポジトリだけに push する。Windows のクリーンビルドと展開テストに成功した ZIP だけを登録する。コミット、可視性、実行結果、ダウンロードしたファイルを照合する。

## 検証と復旧

- 不具合は再現条件を絞り、可能な限り先に失敗するテストを追加する。原因を修正して関連試験と回帰試験を行う。検査条件を緩めて通さない。
- Rust の変更には `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`、`cargo build --release --locked` を実行する。Windows は対象を `--target x86_64-pc-windows-msvc` で明示する。
- 画面と MCP は docs/ACCEPTANCE.md、負荷は docs/PERFORMANCE.md に従い、最終の実行ファイルを使う。試験データは自動生成したものに限定し、既存のログや設定と混ぜない。
- 進捗と再開地点は対象計画に記し、詳細な証拠は該当する試験記録に残す。利用者に見える変更は [利用ガイド](../documentation.md) と [README.md](../../README.md) に反映する。機能を追加したときは実装箇所、制約、復旧方法、再検証の手順を見直す。
- 配布前に `git diff --cached --check` と対象ファイル、履歴、ZIP 内の一覧を確認する。試験用のバイナリ、開発プロファイル、個人のパス、実ログを含めない。

## 画面の変更を検証する

1. 0.1.0 の確定コミット `e6cb57b` のアーカイブを別の場所でビルドする。通常の端末起動で `scripts/terminal_check.py` の `fixture` が作る同じログを開き、時刻、3期間、構成比を同じ幅で照合する。
2. 最新版で `python scripts/visual_check.py target/release/toktock` を実行する。続けて `scripts/terminal_check.py` の通常試験と `--sizes` を実行し、表示を変えた後も3期間の値を照合する。操作と表示の検査は docs/ACCEPTANCE.md にまとめる。
3. 旧版の ZIP は変更せず、一時フォルダーで設定と DB を作り、同じ場所を新しい実行ファイルから開く。並べ替えた期間、CLI、MCP、再読み込み時の解析量を比較する。更新の試験用に作った次の版は配布しない。
4. Library 用には ZIP の中身を変えず外側の名前に版を付け、照合ファイルの対象名も合わせる。GitHub Releases 用のファイル名は更新機能が照合するため変更しない。

## Windows での配布判定

Wine での検証と Windows 上での合格判定を区別する。Windows Terminal での対話、実機、実ログの検証状況は別に報告する。

1. 既存の指定リポジトリが空で非公開、かつ書き込み権限を確認できた場合に限り、新規の main を通常の push で作る。以降の修正でも既存ブランチやタグを強制更新しない。
2. `.github/workflows/windows.yml` は指定リポジトリの非公開 main 用。処理の最後に、試験済み ZIP とチェックサムだけを Actions の成果物として保管する。
3. Windows のワークフローでビルドと展開試験に合格したら、該当の main をチェックアウトし、変更のない状態で `python packaging/windows/publish.py RUN_ID` を実行する。RUN_ID には同じコミットで成功した Windows の実行番号を指定する。これは GitHub 上でリリースを作成するコマンド。試験には `python packaging/windows/test_publish.py` を使う。
4. 下書きから配布物をダウンロードして Windows の成果物と照合する。非公開の main、試験の成功、実行 ID と再実行の回数、タグの有無を再確認してから確定する。確定後もタグ先と配布ファイルの内容を検査する。途中で失敗したら先に GitHub 上の状態を確認し、既存の配布物を上書きしない。

## Git の履歴を復元する

Cloud の作業フォルダーを使えない場合は、0.1.1 に付属の `TokTock-0.1.1-main.bundle` からローカルの main を復元できる。初回の接続先はこのファイルになるため、snapshot に名前を変更する。

```sh
git clone --branch main TokTock-0.1.1-main.bundle TokTock
cd TokTock
git bundle verify ../TokTock-0.1.1-main.bundle
git remote rename origin snapshot
git fsck --full
git log -1 --format=%H
```

指定の GitHub リポジトリを使える場合は、次の読み取り操作で所有者、非公開、書き込み権限、既存の参照を調べる。照会に失敗した場合や、記録済みのブランチやタグがある場合は作成や上書きをしない。

```sh
gh api repos/HirotakaOKA/TokTock --jq '[.full_name,.visibility,.permissions.push,.archived]'
git ls-remote https://github.com/HirotakaOKA/TokTock.git
```

## 開発用スキルの再現

製品外の作業用フォルダーと新規の専用 CODEX_HOME を使う。既存の設定は移さない。以下のスキルは配布物には不要。

- [pstack の導入ガイド](https://github.com/HirotakaOKA/pstack-codex-port/blob/fafc4ab1577669832e8db6692bf737712f53bebe/distribution/README.md) に従い、main の `fafc4ab1577669832e8db6692bf737712f53bebe` に固定。distribution の Git tree は ecfad48d64d0edac9a55a9591c996200c1680b34。codex の 246b7554218a275e6c0cf0053188dc85872c5692 と同一。Node 24.22.3、Codex CLI 0.172.0-alpha.2、pstack 0.15.51-codex.1 を使用した。
- distribution で `node pstack.mjs verify` を実行する。`codex plugin marketplace list --json` と `codex plugin list --marketplace pstack-local --json` で競合がないことを確かめる。未登録なら `codex plugin marketplace add . --json`、`codex plugin add pstack@pstack-local --json` の順で登録。返された installedPath を使い `node pstack.mjs verify --cache <installedPath>` と一覧で版・有効状態・出所を照合する。
- 同じプロファイルの新しい会話で `$pstack:poteto-mode` を選ぶ。今回、配布元291件、キャッシュ、CLI の skills/list で60件の有効化を確認した。進行中の Cloud 会話には追加分が現れなかったので、照合済み本文の手順を手動で適用した。CLI のモデルを別途起動した実績や、ホストでのネイティブ選択の証拠とは区別する。
- [natural-japanese](https://github.com/coji/natural-japanese/tree/840bd400cbcb64c8b64d492a144da54fc05776c5/skills/natural-japanese) のガイドと調査レポートの基準を使う。利用者向け文書を作成し、スキルのディレクトリで `uv run scripts/lint.py --genre tech --json <文書>` と `uv run scripts/calques.py <文書>` を実行する。数値・操作は実物と照合する。
- [UI/UX Pro Max の README](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill/tree/0e3b53b6ee21e4c5e7c2b8a0a2daf55238f98eb2) を参照。専用ディレクトリで `npm install --ignore-scripts ui-ux-pro-max-cli@2.15.0`、`npx --no-install uipro init --ai codex --offline`。Git の cli/package.json（2.5.0）と npm 配布版は版が異なる。検索には npm 同梱の Python スクリプトを使う。検索条件は docs/DESIGN_SYSTEM.md に記す。
