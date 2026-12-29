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
    about = "Track Codex CLI and Claude Code token usage"
)]
struct Cli {
    #[arg(
        long,
        global = true,
        help = "Folder for settings and data. Defaults to the folder containing TokTock"
    )]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    #[command(about = "Open the terminal dashboard")]
    Tui {
        #[arg(long, help = "Print a single dashboard snapshot as plain text")]
        once: bool,
    },
    #[cfg(windows)]
    #[command(about = "Open the standalone desktop window (Windows default)")]
    Desktop,
    #[command(about = "Edit settings in this terminal")]
    Config,
    #[command(about = "Start a read-only MCP server over stdio for usage queries")]
    Mcp,
    #[command(about = "Update TokTock for Windows x64 from private GitHub releases")]
    Update {
        #[command(subcommand)]
        action: update::Action,
    },
    #[command(about = "Show cached Codex limits as JSON after checking the signed-in workspace")]
    Quota {
        #[arg(long, help = "Refresh the Codex account readings enabled in Settings")]
        refresh: bool,
    },
    #[command(about = "Sync usage from local logs")]
    Scan {
        #[arg(long, help = "Recheck all lines, including previously scanned ones")]
        verify: bool,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Check settings, log folders and database health")]
    Doctor {
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Build a new database and keep the original")]
    Rebuild,
    #[command(
        about = "Show totals for today, this week and this month, plus weekly shares, as JSON"
    )]
    Summary {
        #[arg(long)]
        provider: Option<Provider>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        session_key: Option<String>,
        #[arg(long, value_parser = toktock::clock::timestamp, help = "Reference time in RFC 3339 format with a UTC offset")]
        at: Option<Timestamp>,
        #[arg(long)]
        timezone: Option<toktock::clock::Zone>,
    },
    #[command(about = "List usage and session keys for MCP queries as JSON")]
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
    #[cfg(windows)]
    let default = Action::Desktop;
    #[cfg(not(windows))]
    let default = Action::Tui { once: false };
    match cli.command.unwrap_or(default) {
        Action::Tui { once } => tui::run(home, false, once)?,
        #[cfg(windows)]
        Action::Desktop => tui::desktop(home)?,
        Action::Config => tui::run(home, true, false)?,
        Action::Mcp => toktock::mcp::serve(home)?,
        Action::Update { action } => println!("{}", update::run(&home, action)?),
        Action::Quota { refresh } => {
            let cfg = home.read()?.quota;
            let view = toktock::quota::query(&home, cfg, refresh);
            println!("{}", view.json(cfg, Timestamp::now()));
        }
        Action::Scan { verify, json } => {
            let cfg = home.init()?;
            let s = scan::scan(&home, &cfg, verify)?;
            if json {
                println!("{}", serde_json::to_string(&s)?)
            } else {
                println!(
                    "Files {}   Updated {}   Events {}   Tokens {} (undated {})",
                    s.files, s.stats.updated_files, s.events, s.total_tokens, s.undated_tokens
                );
                if s.warnings() > 0 || s.files == 0 {
                    println!("Run toktock doctor to check log collection.")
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
                    if report.is_some() {
                        "ok"
                    } else {
                        "not initialized"
                    },
                    cfg.general.timezone
                );
                println!(
                    "Log folders {found}/{}   Interactive terminal {}",
                    roots.len(),
                    if tty { "yes" } else { "no" }
                );
                if let Some(r) = report {
                    println!(
                        "Codex files {}   Claude Code files {}   Events {}   Last scan {}",
                        r.codex_files,
                        r.claude_files,
                        r.events,
                        r.last_scan_utc
                            .map_or_else(|| "never".into(), |v| v.to_string())
                    );
                    println!(
                        "Undated events {} ({} tokens)   Unknown model {}   Pending files {}",
                        r.undated_events, r.undated_tokens, r.unknown_model_events, r.pending_files
                    );
                    if r.turn_model_events > 0 {
                        println!(
                            "Events using the model from the turn {}",
                            r.turn_model_events
                        );
                    }
                    if r.stats.retained_files != 0 {
                        println!(
                            "Missing files {}   Totals include their last known usage.",
                            r.stats.retained_files
                        );
                    }
                    println!(
                        "Read errors {}   Invalid JSON {}   Unsupported {}   Missing usage {}   Invalid usage {}",
                        r.stats.errors(),
                        r.issues.invalid_json,
                        r.issues.unsupported,
                        r.issues.missing_usage,
                        r.issues.invalid_usage
                    );
                    println!(
                        "Duplicates excluded {}   Ambiguous records {}   Gaps {}   Run toktock doctor --json for details.",
                        r.duplicate_records, r.ambiguous_records, r.issues.gaps
                    );
                    if r.stale(Timestamp::now(), cfg.general.refresh_interval_seconds) {
                        println!("Usage data is stale. Run toktock scan.")
                    }
                } else {
                    println!("Run toktock scan to create the database.")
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
