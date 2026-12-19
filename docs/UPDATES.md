# Windows 版の更新と復旧

初期設定では更新の確認もダウンロードもしません。いつもの集計に GitHub CLI は不要です。更新を使う場合だけ、[GitHub CLI](https://cli.github.com/) をインストールし、非公開の `HirotakaOKA/TokTock` を読めるアカウントで github.com にログインしてください。

## 手元の ZIP で 0.1.0 から移る

0.1.1 では設定と DB の形式が変わりません。手元の ZIP で移るときは、GitHub に接続する必要はありません。

1. PowerShell で `Get-FileHash .\TokTock-0.1.1-Windows-x64.zip -Algorithm SHA256` を実行し、配布時の SHA-256 と照合します。一致しなければ開かないでください。
2. TokTock と、TokTock の MCP を使うアプリを終了します。旧版のフォルダーはそのまま残します。
3. 自分だけが書き込める別のフォルダーに ZIP を展開します。新しい `toktock.exe` の隣に、旧版の `config` と `data` をフォルダーごとコピーします。「DB 保存先」を変えている場合は、その保存先も同じ相対パスにコピーします。
4. 新しいフォルダーで `.\toktock.exe --version` が `0.1.1` を示すことを確認し、`.\toktock.exe` を実行します。表示順や収集先は `4`、読み取り状況は `d` で確認できます。
5. MCP やショートカットで旧版の実行ファイルを指定している場合は、新しい場所に変更します。

`--home` を指定している場合は、手順3で設定とデータをコピーする代わりに、その保存先を丸ごとバックアップします。新しい実行ファイルにも同じ `--home` を指定してください。旧版に戻すときは、新版を終了してから元の実行ファイルを起動します。

以下は、非公開リリースが利用できる場合の手順です。GitHub Releases でのファイル名は `TokTock-Windows-x64.zip` です。手元で版を区別できるよう、今回の配布名には `0.1.1` を含めました。

## 認証の準備

信頼できるフォルダーにある `gh.exe` を PATH に登録します。TokTock はカレントフォルダーや相対パスから `gh.exe` を探しません。まだログインしていない場合は次のコマンドを使います。

```powershell
gh auth login --hostname github.com --web
```

認証情報は GitHub CLI が管理します。[ログイン時の保存方法](https://cli.github.com/manual/gh_auth_login) を確認し、OS の資格情報ストアを利用してください。GitHub CLI はストアが使えないと平文ファイルに保存することがあります。

TokTock はトークンを求めたり、保存したり、コマンドの引数に入れたりしません。子プロセスには OS とユーザー設定の場所など、指定した環境変数だけを引き継ぎます。`GH_TOKEN`、`GITHUB_TOKEN`、ログの収集先、プロキシの環境変数は渡しません。環境変数だけで認証している場合や、プロキシが必要な環境では取得できないことがあります。[GitHub CLI の環境変数](https://cli.github.com/manual/gh_help_environment) も参照してください。

## 自動で取得する

`4` で設定を開き、`End` で「更新の自動取得」を選びます。`Space` で有効にし、`s` で保存します。設定ファイルでは次の項目です。

```toml
[update]
auto_download = true
```

通常の対話画面を起動したときと、そこで有効にしたときに確認します。起動したままなら以後24時間ごとに確認します。新しい安定版が見つかると検証して `updates/TokTock-Windows-x64.zip` に保存します。取得済みの ZIP が同じ版で、ハッシュと内容が一致すればそのファイルを使います。`d` で診断を開き、末尾の「更新」を確認してください。

この段階では実行ファイルは変わりません。適用は手動です。`scan`、`mcp`、`config`、`tui --once` は自動確認を開始しません。無効にすると次回から確認を止めます。開始済みの処理は終了まで続く場合があります。

## 手動で確認し、適用する

展開先で PowerShell を開きます。次の操作は自動取得がオフでも使えます。いずれも GitHub に接続します。

```powershell
.\toktock.exe update check
.\toktock.exe update fetch
```

`check` は版の確認だけです。新しい版があれば `fetch` で取得します。適用する前に、ほかの TokTock の画面と MCP 接続を閉じてください。設定や DB の移行に備え、展開フォルダー全体を別の場所にコピーします。保存先を変えている場合はそちらも保管します。

```powershell
.\toktock.exe update apply
.\toktock.exe --version
.\toktock.exe scan
.\toktock.exe doctor
```

`apply` は配布元の情報を再取得し、保存済みの ZIP がその時点の最新版と一致するか検査します。途中で最新版が変わった場合は `fetch` からやり直します。適用と復元には、展開した Windows x64 版の `toktock.exe` を `--home` なしで使ってください。

`apply` が入れ替えるのは実行ファイルだけです。設定、DB、元のログには触れません。次の `scan` で DB の形式を確認し、必要な場合はバックアップを作ってから移行します。付属文書やライセンスを更新するには、新しい ZIP も保管し、別フォルダーに展開してください。

## 配布物の検査

- [最新リリースの API](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) から、固定した配布元の公開済み安定版を選びます。タグは `v0.1.1` の形式に限り、下書き、プレリリース、現在と同じ版、古い版は適用しません。
- 配布元、リリース ID、タグ、ファイル名、URL、配布状態、サイズ、[アセットの SHA-256](https://docs.github.com/en/rest/releases/assets#get-a-release-asset) を照合します。一意に決まった ID で `gh api` から取得します。GitHub 側にダイジェストがない場合は中止します。
- 各通信は60秒まで、メタデータは2 MiB、ZIP は32 MiBまでです。ZIP の重複・重なり・リンク・暗号化・想定外の項目を拒みます。`manifest.json` の製品名、対象、版、実行ファイルの SHA-256 を照合し、Windows x64 コンソール用の PE 形式を確認します。
- 検証に失敗した内容は適用しません。更新処理が取得したプログラムを自動実行することもありません。配布権限や GitHub 自体が侵害された場合を見分ける独立したコード署名はありません。

手元の ZIP を調べる場合は、まず `Get-FileHash .\TokTock-Windows-x64.zip -Algorithm SHA256` の結果を信頼できる配布元が示した値と比較します。ZIP と同じ版の、すでに信頼できる実行ファイルがあれば、次のコマンドで内部の整合性もオフラインで検査できます。`$expected` には配布元から確認した64桁の値を設定します。

```powershell
.\toktock.exe update verify .\TokTock-Windows-x64.zip --sha256 $expected
```

## 元の版に戻す

```powershell
.\toktock.exe update rollback
.\toktock.exe --version
```

復元は通信しません。適用前の実行ファイルを `updates/backup-<SHA-256>.bin` に保管し、`updates/previous.sha256` に記録した値と照合します。**戻るのは1つ前の実行ファイルだけです。** 設定や DB は変わりません。

旧版で移行済みの DB を開けない場合は、更新前に保管したフォルダーのコピーで再開できます。DB のバックアップだけを使う場合は、[操作ガイドの復旧手順](../documentation.md#旧版で移行前の-db-を使う) に従ってください。

入れ替えに失敗した場合は元の実行ファイルへの復元を試みます。ただし、ファイルの移動と新しいファイルの配置の間に停電した場合などは、起動用の `toktock.exe` がないことがあります。更新前にコピーしたフォルダーから復旧するのが確実です。保管した実行ファイルを使う場合は、更新前の信頼できるハッシュと一致することを確認してください。確認できなければ実行せず、信頼できる ZIP を別の場所に展開してください。
