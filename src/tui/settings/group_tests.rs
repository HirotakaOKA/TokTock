use super::{Palette, Settings, rows};
use crate::config::Config;
use crossterm::event::{
    KeyCode,
    KeyCode::{BackTab, Enter, Esc, Tab},
    KeyEvent, KeyModifiers,
};
use ratatui::{Terminal, backend::TestBackend};

fn key(editor: &mut Settings, code: KeyCode) {
    editor.key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn focus(editor: &mut Settings, label: &str) {
    for _ in 0..100 {
        if rows(&editor.draft)[editor.focus].0 == label {
            return;
        }
        key(editor, Tab);
    }
    panic!("Cannot find {label}");
}

fn render(editor: &Settings, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let palette = Palette::new(&editor.draft.ui);
    terminal
        .draw(|f| editor.draw(f, f.area(), palette))
        .unwrap();
    crate::tui::plain(terminal.backend().buffer())
}

#[test]
fn settings_group_follows_focus_and_keeps_existing_key_controls() {
    let mut editor = Settings::new(&Config::default());
    for (field, section) in [
        ("Time zone", "General"),
        ("Color depth", "Visual"),
        ("Quota refresh (s)", "Advanced"),
        ("Auto-download", "Other"),
    ] {
        focus(&mut editor, field);
        for width in [33, 82] {
            assert!(render(&editor, width, 10).contains(&format!("[{section}]")));
        }
    }
    key(&mut editor, Tab);
    assert!(render(&editor, 82, 10).contains("[General]"));
    assert!(render(&editor, 82, 10).contains("> Time zone"));
    key(&mut editor, Enter);
    assert!(editor.editing());
    key(&mut editor, Esc);
    assert!(!editor.editing());
    key(&mut editor, BackTab);
    assert!(render(&editor, 82, 10).contains("[Other]"));
}
