//! Local fixture executable. Only the two expected GitHub CLI requests are accepted.
use std::{
    env, fs,
    io::{self, Write},
    process::ExitCode,
};

fn main() -> io::Result<ExitCode> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (header, endpoint, file) = match args.get(6).map(String::as_str) {
        Some("Accept: application/vnd.github+json") => (
            "Accept: application/vnd.github+json",
            "repos/HirotakaOKA/TokTock/releases/latest",
            "latest.json",
        ),
        Some("Accept: application/octet-stream") => (
            "Accept: application/octet-stream",
            "repos/HirotakaOKA/TokTock/releases/assets/987",
            "asset.zip",
        ),
        _ => return Ok(ExitCode::FAILURE),
    };
    if args
        != [
            "api",
            "--hostname",
            "github.com",
            "--method",
            "GET",
            "-H",
            header,
            endpoint,
        ]
        || env::var("GH_PROMPT_DISABLED").as_deref() != Ok("1")
        || [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
            "GH_DEBUG",
        ]
        .iter()
        .any(|key| env::var_os(key).is_some())
    {
        return Ok(ExitCode::FAILURE);
    }
    let folder = env::current_exe()?.parent().unwrap().to_path_buf();
    fs::write(folder.join(format!("{file}.requested")), b"ok")?;
    if folder.join("offline").exists() {
        eprintln!("synthetic-stderr-must-be-suppressed");
        return Ok(ExitCode::FAILURE);
    }
    io::stdout().write_all(&fs::read(folder.join(file))?)?;
    Ok(ExitCode::SUCCESS)
}
