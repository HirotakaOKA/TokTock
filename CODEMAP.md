# Code map — TokTock launch and navigation

_Base: `7ad92cfab8c6316208b3a357b2c1f415c2576af8` · scope: startup, shared dashboard navigation and storage routing._

```mermaid
flowchart TD
    Args["CLI arguments"] --> Main["main.rs: resolve portable home and dispatch"]
    Main -->|"Windows without a command, or desktop"| Desktop["Win32 desktop window"]
    Main -->|"tui, or no command on other platforms"| TUI["Terminal dashboard or text snapshot"]
    Main -->|"scan, summary, quota, mcp, update, …"| Commands["Explicit commands"]
    Desktop --> Runtime["Shared dashboard runtime"]
    TUI -->|"interactive"| Runtime
    Runtime --> Views["Ratatui views, tab order and shared input"]
    Runtime --> Data["Local collector and SQLite"]
    Runtime -->|"when enabled"| Codex["Codex App Server"]
```

| Area | Entry point and responsibility |
| --- | --- |
| Startup | [src/main.rs](src/main.rs) parses commands. [src/config.rs](src/config.rs) resolves the home from `--home` or the executable's folder before dispatch. |
| Desktop and TUI | [src/tui/desktop.rs](src/tui/desktop.rs) handles Win32 window messages. [src/tui/mod.rs](src/tui/mod.rs) handles terminal input and runs the shared workers. Noninteractive `tui` prints one snapshot. |
| Navigation | [src/tui/state.rs](src/tui/state.rs) owns the screen order and input. [src/tui/render/navigation.rs](src/tui/render/navigation.rs) renders the same order and registers click targets. Settings keeps its own field navigation. |
| Data and services | [Architecture notes](docs/ARCHITECTURE.md) cover both frontends' SQLite, quota reads, and the separate MCP server. |
