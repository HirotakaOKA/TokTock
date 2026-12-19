use anyhow::Result;
use clap::{Parser, Subcommand};
use jiff::Timestamp;
use serde_json::json;
use std::{
    io::{self, IsTerminal},
    path::PathBuf,
    process::ExitCode,
};
use toktock::{
    aggregate::Filter,
    config::{self, Home},
    db,
    domain::Provider,
    report, scan, tui, update,
};

#[derive(Parser)]
#[command(
    name = "toktock",
    version,
    about = "Codex CLI と Claude Code のトークン使用量を端末に表示します。"
)]
struct Cli {
    /// 設定と DB の保存先。省略時は実行ファイルのあるフォルダー
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// 端末に使用量を表示（既定）
    Tui {
        /// 1回だけ集計し、画面をテキストで出力
        #[arg(long)]
        once: bool,
    },
    /// 同じ端末で設定を編集
    Config,
    /// 使用量を照会する読み取り専用 stdio MCP サーバー
    Mcp,
    /// 非公開 GitHub Releases から Windows x64 版を更新
    Update {
        #[command(subcommand)]
        action: update::Action,
    },
    /// ローカルのログから使用量を同期
    Scan {
        /// 読み込み済みの行も含めて再検査
        #[arg(long)]
        verify: bool,
        #[arg(long)]
        json: bool,
    },
    /// 設定、収集元、DB の状態を確認
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// 新しい DB に再構築し、元の DB はそのまま保存
    Rebuild,
    /// 今日・今週・今月と今週の構成比を JSON で表示
    Summary {
        #[arg(long)]
        provider: Option<Provider>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        session_key: Option<String>,
        /// 集計の基準日時（タイムゾーン付き RFC 3339）
        #[arg(long, value_parser = toktock::clock::timestamp)]
        at: Option<Timestamp>,
        #[arg(long)]
        timezone: Option<toktock::clock::Zone>,
    },
    /// MCP 照会用のセッションキーと使用量を JSON で表示
    Sessions {
        #[arg(long)]
        provider: Option<Provider>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let home = Home::detect(cli.home)?;
    match cli.command.unwrap_or(Action::Tui { once: false }) {
        Action::Tui { once } => tui::run(home, false, once)?,
        Action::Config => tui::run(home, true, false)?,
        Action::Mcp => toktock::mcp::serve(home)?,
        Action::Update { action } => println!("{}", update::run(&home, action)?),
        Action::Scan { verify, json } => {
            let cfg = home.init()?;
            let s = scan::scan(&home, &cfg, verify)?;
            if json {
                println!("{}", serde_json::to_string(&s)?)
            } else {
                println!(
                    "{} ファイル / 更新 {} / {} 応答 / 合計 {} トークン（時刻不明 {}）",
                    s.files, s.stats.updated_files, s.events, s.total_tokens, s.undated_tokens
                );
                if s.warnings() > 0 || s.files == 0 {
                    println!("収集状態を確認してください。toktock doctor")
                }
            }
        }
        Action::Doctor { json } => {
            let cfg = home.read()?;
            let path = home.database(&cfg)?;
            let roots = config::roots(&cfg);
            let found = roots.iter().filter(|(_, path)| path.is_dir()).count();
            let report = if path.try_exists()? {
                let mut reader = db::reader(&path)?;
                let tx = reader.transaction()?;
                db::integrity(&tx)?;
                Some(scan::status(&tx)?)
            } else {
                None
            };
            let state = if report.is_some() {
                "ok"
            } else {
                "not_initialized"
            };
            let tty = io::stdout().is_terminal() && io::stdin().is_terminal();
            if json {
                println!(
                    "{}",
                    json!({"database":state,"sqlite":rusqlite::version(),"collection":report,"timezone":cfg.general.timezone,
                    "configured_folders":roots.len(),"found_folders":found,"interactive":tty})
                );
            } else {
                println!(
                    "TokTock {}   SQLite {}   DB {}   {}",
                    env!("CARGO_PKG_VERSION"),
                    rusqlite::version(),
                    state,
                    cfg.general.timezone
                );
                println!(
                    "収集元 {found}/{}   対話端末 {}",
                    roots.len(),
                    if tty { "あり" } else { "なし" }
                );
                if let Some(r) = report {
                    println!(
                        "Codex {} / Claude Code {} ファイル   {} 応答   前回の収集 {}",
                        r.codex_files,
                        r.claude_files,
                        r.events,
                        r.last_scan_utc
                            .map_or_else(|| "未収集".into(), |v| v.to_string())
                    );
                    println!(
                        "時刻不明 {} 件 ({} トークン)   モデル不明 {} 件   保留 {} ファイル",
                        r.undated_events, r.undated_tokens, r.unknown_model_events, r.pending_files
                    );
                    if r.turn_model_events > 0 {
                        println!(
                            "ターンの指定をモデル名に使った応答 {} 件",
                            r.turn_model_events
                        );
                    }
                    if r.stats.retained_files != 0 {
                        println!(
                            "今回見つからなかった {} ファイルは前回の記録を集計しています。",
                            r.stats.retained_files
                        );
                    }
                    println!(
                        "読み取りエラー {}   JSON 破損 {}   未対応 {}   usage 欠落 {} / 異常 {}",
                        r.stats.errors(),
                        r.issues.invalid_json,
                        r.issues.unsupported,
                        r.issues.missing_usage,
                        r.issues.invalid_usage
                    );
                    println!(
                        "重複除外 {}   判定保留 {}   差分漏れ {}   詳細は toktock doctor --json",
                        r.duplicate_records, r.ambiguous_records, r.issues.gaps
                    );
                    if r.stale(Timestamp::now(), cfg.general.refresh_interval_seconds) {
                        println!("更新が遅れています。toktock scan を実行してください。")
                    }
                } else {
                    println!("DB を作成するには toktock scan を実行してください。")
                }
            }
        }
        Action::Rebuild => {
            let s = scan::rebuild(&home, &home.init()?)?;
            println!("{}", serde_json::to_string(&s)?);
        }
        Action::Summary {
            provider,
            model,
            session_key,
            at,
            timezone,
        } => {
            let mut cfg = home.read()?;
            if let Some(tz) = timezone {
                cfg.general.timezone = tz
            }
            let mut reader = db::reader(&home.database(&cfg)?)?;
            let tx = reader.transaction()?;
            let summary = report::summary(
                &tx,
                &cfg,
                at.unwrap_or_else(Timestamp::now),
                &Filter {
                    provider,
                    model,
                    session_key,
                },
            )?;
            println!("{}", serde_json::to_string(&summary)?);
        }
        Action::Sessions { provider, limit } => {
            let reader = db::reader(&home.database(&home.read()?)?)?;
            println!(
                "{}",
                serde_json::to_string(&report::sessions(&reader, None, provider, limit)?)?
            );
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("TokTock  {}", error);
            ExitCode::FAILURE
        }
    }
}
