# P07 Native Windows window

Base main `cbd9873ad06cbc6195550005203df45a50b19d38`. Work branch `feature/native-desktop`.

| Item | Acceptance |
| --- | --- |
| P07/W01 | A standalone native window runs the existing Ratatui view, animation, commands, and storage. Existing terminal, CLI and MCP tests pass. |
| P07/W02 | Standard, compact and overlay profiles retain their geometry and opacity. Focus and hit testing are independent. A safe hotkey restores input before click-through can be enabled. |
| P07/W03 | A native Windows runner starts the downloaded package without a console and exercises input, resize, mode restore, and hotkeys. Compare startup and resource measurements with the terminal. Document physical desktop coverage separately. |

Use Windows APIs exposed by the already locked MIT/Apache-2.0 `windows-sys 0.61.2` and the existing MIT `ratatui 0.30.2`. Keep the platform frontend separate from the shared Rust runtime. Win32 layered windows offer alpha compositing, no-activate and hit-test behavior and registered hotkeys without a web runtime or graphics adapter requirement. Reconsider an egui/winit renderer for another platform. The first implementation uses the existing executable and an explicit `desktop` command to keep Windows console and stdio behavior compatible.
