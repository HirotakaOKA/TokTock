# TokTock

<!-- github-preview:start -->
![TokTock の Overview。期間別のトークン数、利用推移、モデル別内訳を表示](docs/images/toktock-overview.png)

*合成ログを読み込んだ Overview。画面は Linux のターミナル版です。*
<!-- github-preview:end -->

TokTock は、Codex CLI と Claude Code のローカルログからトークン使用量を集計します。今日・今週・今月の合計、モデル別の内訳、利用の推移を確認できます。Codex の公式利用枠とアカウント使用量は、設定から個別に有効にできます。

## Windows で始める

Windows x64 向けポータブル版です。管理者権限や別途ランタイムのインストールは不要です。

1. [GitHub Releases](https://github.com/HirotakaOKA/TokTock/releases) から、配布版の `TokTock-Windows-x64.zip` と同名の `.sha256` を取得します。
2. ダウンロード先で `Get-FileHash .\TokTock-Windows-x64.zip -Algorithm SHA256` を実行し、配布側のチェックサムと一致することを確認します。
3. ZIP を自分で書き込めるローカルフォルダーに展開し、`toktock.exe` を開きます。

Windows では、引数なしで独立ウィンドウが開きます。PowerShell からも同じように起動できます。既存のショートカットに指定した `desktop` 引数も使えます。

```powershell
.\toktock.exe             # 独立ウィンドウ
.\toktock.exe tui         # ターミナル版
.\toktock.exe tui --once  # 一度だけ集計し、テキスト出力
```

初回起動時に exe の隣に `config` と `data` を作り、ユーザープロファイル内の `.codex\sessions` と `.claude\projects` を走査します。以降は変更分を取り込みます。以前の版から移行する場合は、[設定と DB を引き継ぐ手順](docs/UPDATES.md#upgrade-from-an-offline-zip)を参照してください。

## 画面と操作

| タブ | キー | 見られるもの・できること |
| --- | --- | --- |
| **Overview** | `1` | 今日・今週・今月の合計、選択期間の利用推移とモデル別の内訳 |
| **Breakdown** | `3` | モデル・プロバイダー・エージェント・プロジェクト別の内訳 |
| **Trend** | `2` | 時系列の利用量と、取得を有効にした場合の Codex アカウント使用量 |
| **Demand** | `5` | Codex 利用枠の消費ペース、残量と予測 |
| **Activity** | `6` | ローカルログの日別ヒートマップ |
| **Settings** | `4` | ログの参照先、タイムゾーン、色、モーション、オンライン取得 |
| **Diagnostics** | `d` | 収集状況、読み取りエラー、利用枠の取得状態 |
| **Help** | `?` | ショートカット一覧 |

タブはクリックでも開けます。`Tab`／`Shift+Tab` は表示画面の切り替え、Settings を開くと項目間の移動に使います。**Overview・Trend・Breakdown** のローカル集計では左右キーで期間を変更できます。Settings は `s` で保存し、`Esc` で戻ります。

独立ウィンドウには **Standard**（`F7`）、**Compact**（`F8`）、**Overlay**（`F9`）があります。表示位置、サイズ、フォント、透過を調整できます。[独立ウィンドウの操作](docs/documentation.md#open-a-standalone-window-on-windows)

## Codex の利用枠とアカウント使用量

公式の Codex CLI または Windows の Codex アプリで、ChatGPT アカウントにログインします。Settings の **Codex limits** で週間・5時間枠、**Codex account usage** でアカウント使用量を有効にできます。どちらも初期状態はオフです。手動で更新するには `l`（小文字の L）を押します。枠が取得できなかった場合は `UNKNOWN`、確認済みの古い値には `STALE` が表示されます。[利用枠の設定と診断](docs/documentation.md#check-codex-limits)

## 集計とデータの扱い

- ローカルログの集計はオフラインで動きます。トークン数は利用枠や請求額と別の値です。
- SQLite に使用量、日時、モデル名などを保存します。会話本文やツール出力は保存しません。設定には入力したパスが含まれることがあるため、フォルダーとバックアップは非公開の場所に保管してください。
- `.\toktock.exe mcp` で読み取り専用 MCP サーバーを起動できます。接続先のクライアントが集計結果を外部に送る場合があります。[MCP の仕様](docs/MCP_CONTRACT.md)
- 自動ダウンロードは初期状態でオフです。更新を有効にすると、GitHub CLI を使って配布版を確認し、照合済み ZIP を手動インストール用に保存します。[更新手順](docs/UPDATES.md)

## 配布と検証

公開版の ZIP と SHA-256 は [GitHub Releases](https://github.com/HirotakaOKA/TokTock/releases) に掲載します。Windows CI では展開後の起動、CLI、MCP、合成ログでの収集を検証します。[ビルドと受入テスト](docs/ACCEPTANCE.md) · [公開手順](docs/UPDATES.md#publish-a-windows-release)

## 関連資料

- [利用ガイド](docs/documentation.md) — キー操作、表示設定、バックアップ
- [ログ形式](docs/LOG_FORMAT_RESEARCH.md) — Codex のカウンター、Claude Code の重複、キャッシュ
- [表示の設計](docs/DESIGN_SYSTEM.md) · [データと集計の設計](docs/ARCHITECTURE.md) · [性能測定](docs/PERFORMANCE.md)
