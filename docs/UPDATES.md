# Update or restore TokTock on Windows x64

TokTock 0.4.0 reads the 0.3.0 settings, token index and Codex limits database without a schema change. It also reads the 0.1.2 settings and token index. Limits still start off for new installations. An existing `animate_logo = false` keeps both logos still. You can upgrade with a local ZIP and stay offline.

TokTock checks for updates only if you opt in or run an online update command. You can use the dashboard without GitHub CLI.

## Upgrade from an offline ZIP

1. Open PowerShell in the download folder. Run `Get-FileHash .\TokTock-Windows-x64.zip -Algorithm SHA256`.
2. Compare the hash with the first value in the trusted `.sha256` file for this ZIP. **If the values differ, leave the ZIP closed.**
3. Quit TokTock and close any clients that use its MCP server. Stop any scans. Keep the old folder intact.
4. Extract the ZIP into a new local folder that only you can write to. Open the new `TokTock-Windows-x64` folder.
5. Copy the old `config` and `data` folders beside the new `toktock.exe`. If you chose a different database path, also copy that folder to the same relative location.
6. In the new folder, run `.\toktock.exe --version`. Check for `0.4.0`, then run `.\toktock.exe`.
7. Press `4` to check the display order and log folders. Press `Esc`, then `d` to check the latest scan. Compare the totals with your previous installation.
8. Update shortcuts and [MCP client registrations](MCP_CONTRACT.md) that point to the old executable.

If you use `--home`, replace step 5 with a backup of the entire custom home. Pass the same `--home` path to the new executable, including scans and MCP. Keep the backup separate.

You can follow the same steps for 0.1.0 and 0.1.1. To switch back, quit the new copy and open the old one. If both copies use the same settings, follow the [configuration rollback instructions](#restore-the-previous-version) first.

## Set up GitHub CLI for release downloads

Use this option when you have read access to releases in `HirotakaOKA/TokTock`. The updater accepts only `TokTock-Windows-x64.zip`. The offline ZIP includes the version in its name.

1. Install [GitHub CLI](https://cli.github.com/) in a trusted local folder. Add its absolute path to `PATH`. TokTock skips relative entries and the current working directory when it looks for `gh.exe`.
2. Check that the operating system's credential store is available. [GitHub CLI can fall back to a plain text file](https://cli.github.com/manual/gh_auth_login) if the store is unavailable.
3. If you need to sign in, run `gh auth login --hostname github.com --web`. Use an account with access to the repository.

GitHub CLI manages your credentials. TokTock never requests a token, saves one, or puts one on a command line. It passes only selected system and user environment settings to `gh`. It excludes `GH_TOKEN`, `GITHUB_TOKEN`, log folder overrides, and proxy variables. Downloads can fail if you rely on those variables for authentication or network access. See the [GitHub CLI environment reference](https://cli.github.com/manual/gh_help_environment).

## Download updates automatically

1. In the dashboard, press `4` to open **Settings**.
2. Press `End` to select the automatic update download option. Press `Space` to turn it on, then `s` to save.
3. Press `d` to open **Diagnostics**. Scroll to the update status near the bottom.

You can also set `auto_download` in the existing `[update]` section of `config/config.toml`.

```toml
[update]
auto_download = true
```

The interactive dashboard checks when it starts, when you enable downloads there, and every 24 hours while it stays open. The `scan`, `mcp`, `config`, and `tui --once` commands never start automatic checks. Disabling downloads stops future checks. A request already in progress can finish.

TokTock verifies each newer stable release before it stages the ZIP in `updates/TokTock-Windows-x64.zip`. It reuses a staged ZIP if the version, hash, and contents still match. **You decide when to install it.** The download leaves the running executable in place.

## Check and install a release manually

The `check`, `fetch`, and `apply` commands contact GitHub even when automatic downloads are off. Use the extracted Windows x64 `toktock.exe` without `--home` for installation and rollback. If your data lives elsewhere, run `fetch` without `--home` too. That stages the ZIP next to the installation.

1. Open PowerShell in the application folder. Run `.\toktock.exe update check` to check for a newer version.
2. If a newer release is available, run `.\toktock.exe update fetch` to download and verify it.
3. Close other copies of TokTock, scans, and MCP connections. Back up the entire application folder and any custom home.
4. Run `.\toktock.exe update apply`. TokTock checks the staged ZIP against fresh release metadata. If the release has changed, repeat `fetch` before you retry.
5. Run `.\toktock.exe --version` to confirm the new version.
6. Run `.\toktock.exe scan`, then `.\toktock.exe doctor`. For a custom home, use your usual `--home` with both commands.

The installer replaces only `toktock.exe`. It leaves your configuration, database, and source logs alone. The next scan checks the database format and backs up supported older databases before migration. To get the new guides and license notices, keep the verified ZIP and extract it into a separate folder.

## Check what the updater verifies

- TokTock queries the [latest release endpoint](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) for the fixed repository. It accepts published stable tags such as `v0.2.1`. It skips drafts, prereleases, and versions at or below the installed version.
- It checks the release ID, tag, repository URLs, asset name, unique asset ID, upload state, size, and [asset SHA-256 digest](https://docs.github.com/en/rest/releases/assets#get-a-release-asset). A missing digest stops the update. It downloads the asset by ID with `gh api`.
- Each request has a 60-second timeout. The size limits are 2 MiB for metadata and 32 MiB for the ZIP. TokTock rejects duplicate, overlapping, encrypted, linked, and unexpected entries.
- It checks the product, target, version, and executable SHA-256 in `manifest.json`. It also checks for a Windows x64 console executable in PE format.

TokTock never installs a failed download or launches the downloaded program automatically. The checks rely on GitHub and the release publisher. No independent code signature protects against a compromise of either one.

To inspect a local release ZIP, compare `Get-FileHash .\TokTock-Windows-x64.zip -Algorithm SHA256` with the publisher's trusted digest first. Use the actual filename for a versioned ZIP. If you already have a trusted executable of the **same version** as the ZIP, you can also verify the contents offline. Set `$expected` to the trusted 64-digit hexadecimal digest before you run this command.

```powershell
.\toktock.exe update verify .\TokTock-Windows-x64.zip --sha256 $expected
```

## Restore the previous version

Quit the dashboard, scans, and MCP clients. Make a separate backup of the current home before you restore anything.

For 0.3.0, restore the 0.3.0 configuration backup. Version 0.4.0 can save settings for Overview, token formatting and Demand that older builds cannot read.

For a build that predates the logo timing settings, remove `animate_unfocused`, `period_ms`, `duration_ms`, and `jitter_percent` from `[ui.logo_animation]` in the configuration copy for that build.

**For 0.2.0 and earlier**, use the configuration you backed up before the upgrade. If you need to keep more recent edits, remove `[ui.logo_animation]` and both its subtables, including their entries, from the older copy of the configuration. Version 0.2.1 omits these tables when saving the default motion options. Version 0.2.0 understands `animate_logo = false` under `[ui]`.

**Version 0.1.2 and earlier reject the `[quota]` section.** Restore your earlier configuration or remove that section and its entries from a backup copy for the older version. Leave `data/codex-quota.sqlite` in place. Versions 0.2.0 and 0.2.1 omit the section when every quota setting has its default value.

When rolling back to a build that predates Codex account usage, remove `account_usage` from the `[quota]` section in the configuration copy for that build. Keep `data/codex-account-usage.sqlite` for builds that support it.

For 0.1.1 or 0.1.0, also remove any `animate_logo` entry under `[ui]`. Version 0.1.2 and later omit the entry when animation is on, the default.

For an installation made with `update apply`, run the following commands in the application folder without `--home`.

```powershell
.\toktock.exe update rollback
.\toktock.exe --version
```

Rollback works offline. It checks `updates/backup-<SHA-256>.bin` against `updates/previous.sha256` and restores only the previous executable. Your settings and database stay in place. If the older executable cannot open a migrated database, use your backup of the complete folder or [restore the earlier database](documentation.md#restore-a-database-after-a-migration).

If installation fails, TokTock tries to put the original executable back. A power failure between file moves can leave `toktock.exe` missing. Recover the saved folder you copied before the update. If you recover an executable separately, verify it against a trusted hash from before the update. If you cannot verify it, leave it untouched and extract a trusted ZIP into a new folder.


## Publish a Windows release

1. Enable branch protection for `main`. Land the release version on `main` and check out that branch with a clean working tree. Use a maintainer's GitHub CLI login with Actions read and repository contents write access.
2. Check that the **Windows portable** workflow passed on that exact `main` commit. The workflow builds and tests the native x64 executable and records the tested ZIP and checksum as an Actions artifact. A pull request can test the same package path.
3. Create the canonical stable tag `vMAJOR.MINOR.PATCH` for that commit and push the tag. Its version must match `Cargo.toml`. Treat release tags as immutable.
4. Run `python packaging/windows/publish.py RUN_ID` with the successful **main** workflow run ID. The command checks the tag target, branch protection, run and package. It verifies the files uploaded to a draft before making it a release. The workflow itself uses read-only permissions.
   If the CLI cannot download the Actions archive, download that run’s original artifact ZIP through GitHub and pass `--artifact-zip PATH`. The publisher still checks it against the selected run’s digest, size and manifest.
5. If a check fails after creating a draft, inspect that draft and the run before retrying. Leave any failed draft unpublished. Preserve existing tags and releases.

6. For a public repository, open the public release and re-download the ZIP and checksum without GitHub credentials. Compare the published bytes with the tested artifact, check the extracted Windows x64 executable's version, and record the public release URL. A draft or Actions artifact does not complete a distribution request.
