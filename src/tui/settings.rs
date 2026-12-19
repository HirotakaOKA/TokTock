use super::palette::Palette;
use crate::config::{Config, METRICS, Source, Ui};
use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Frame, layout::Rect, style::Style};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub enum Action {
    None,
    Cancel,
    Save(Box<Config>),
    Quit,
}

pub struct Settings {
    draft: Config,
    focus: usize,
    edit: Option<Edit>,
    error: Option<String>,
}

struct Edit {
    input: Input,
    text: String,
    cursor: usize,
}

enum Input {
    Zone,
    Refresh,
    Collapse,
    Limit,
    Folder(fn(&mut Config) -> &mut Source, usize),
    Database,
}

enum Control {
    Text(Input),
    Switch(fn(&mut Config) -> &mut bool, &'static str),
    Choice(fn(&mut Ui) -> &mut String, &'static [&'static str]),
    Metric(&'static str),
}

struct Row(&'static str, String, Control);

fn rows(cfg: &Config) -> Vec<Row> {
    use Control::{Choice, Metric, Switch, Text};
    use Input::*;
    let ui = &cfg.ui;
    macro_rules! switch {
        ($name:literal, $($field:ident).+, $hint:literal) => {
            Row(
                $name,
                if cfg.$($field).+ { "オン" } else { "オフ" }.into(),
                Switch(|c| &mut c.$($field).+, $hint),
            )
        };
    }
    macro_rules! choice {
        ($name:literal, $field:ident, $set:ident) => {
            Row(
                $name,
                label(&ui.$field).into(),
                Choice(|u| &mut u.$field, Ui::$set),
            )
        };
    }
    let mut items = vec![
        Row("タイムゾーン", cfg.general.timezone.to_string(), Text(Zone)),
        Row(
            "更新間隔 (秒)",
            cfg.general.refresh_interval_seconds.to_string(),
            Text(Refresh),
        ),
        switch!(
            "Codex 収集",
            collectors.codex.enabled,
            "Codex CLI のログを収集"
        ),
        switch!(
            "Claude Code 収集",
            collectors.claude_code.enabled,
            "Claude Code のログを収集"
        ),
    ];
    for (name, source, access) in [
        (
            "Codex 収集先",
            &cfg.collectors.codex,
            (|c: &mut Config| &mut c.collectors.codex) as fn(&mut Config) -> &mut Source,
        ),
        (
            "Claude 収集先",
            &cfg.collectors.claude_code,
            |c: &mut Config| &mut c.collectors.claude_code,
        ),
    ] {
        for (i, path) in source.paths.iter().enumerate() {
            items.push(Row(
                name,
                path.to_string_lossy().into_owned(),
                Text(Folder(access, i)),
            ));
        }
        if source.paths.len() < 32 {
            let add = if source.paths.is_empty() {
                "自動 / + 追加"
            } else {
                "+ 追加"
            };
            items.push(Row(
                name,
                add.into(),
                Text(Folder(access, source.paths.len())),
            ));
        }
    }
    items.extend([
        choice!("起動画面", start_view, VIEWS),
        switch!(
            "ホバーで展開",
            ui.hover_expand,
            "マウスを重ねると詳細を表示"
        ),
        Row(
            "折り畳み (秒)",
            ui.compact_after_seconds.to_string(),
            Text(Collapse),
        ),
    ]);
    for id in METRICS {
        let order = ui.show_metrics.iter().position(|item| item == id);
        let value = order.map_or_else(|| "非表示".into(), |i| format!("表示 {}", i + 1));
        items.push(Row(
            match id {
                "today" => "今日",
                "week" => "今週",
                "month" => "今月",
                _ => "構成比",
            },
            value,
            Metric(id),
        ));
    }
    items.extend([
        Row("モデル表示件数", ui.max_models.to_string(), Text(Limit)),
        choice!("構成比の分類", share_by, SHARES),
        choice!("対象", provider, PROVIDERS),
        choice!("集計期間", range, RANGES),
        Row(
            "推移の間隔",
            match ui.granularity.as_str() {
                "week" => "週",
                "month" => "月",
                g => label(g),
            }
            .into(),
            Choice(|u| &mut u.granularity, Ui::GRAINS),
        ),
        choice!("表示単位", units, UNITS),
        choice!("テーマ", theme, THEMES),
        choice!("枠線", border, BORDERS),
        choice!("色数", color, COLORS),
        Row(
            "DB 保存先",
            cfg.storage.path.to_string_lossy().into_owned(),
            Text(Database),
        ),
        switch!("診断ログ", storage.diagnostic_log, "診断ログを保存"),
        switch!(
            "MCP モデル名非表示",
            mcp.hide_models,
            "MCP の応答からモデル名を除く"
        ),
        switch!("更新の自動取得", update.auto_download, "ghでGitHubに接続"),
    ]);
    items
}

fn label(value: &str) -> &str {
    match value {
        "dark" => "ダーク",
        "light" => "ライト",
        "mono" => "モノクロ",
        "compact" => "コンパクト",
        "summary" => "概要",
        "trend" => "推移",
        "models" => "モデル一覧",
        "diagnostics" => "診断",
        "provider" => "プロバイダー",
        "model" => "モデル",
        "agent" => "親子",
        "project" => "プロジェクト",
        "all" => "すべて",
        "codex" => "Codex",
        "claude_code" => "Claude Code",
        "24h" => "24時間",
        "7d" => "7日",
        "30d" => "30日",
        "12w" => "12週",
        "12m" => "12か月",
        "today" => "今日",
        "week" => "今週",
        "month" => "今月",
        "day" => "日",
        "hour" => "時間",
        "auto" => "自動",
        "exact" => "実数",
        "k" => "千 (K)",
        "m" => "百万 (M)",
        "rounded" => "角丸",
        "plain" => "直角",
        "ascii" => "ASCII",
        "truecolor" => "フルカラー",
        _ => value,
    }
}

impl Input {
    fn apply(&self, cfg: &mut Config, value: &str) -> Result<()> {
        match self {
            Self::Zone => {
                cfg.general.timezone = value
                    .trim()
                    .parse()
                    .map_err(|_| anyhow::anyhow!("不明なタイムゾーンです。例 Asia/Tokyo"))?
            }
            Self::Refresh => {
                cfg.general.refresh_interval_seconds = value.trim().parse().unwrap_or(0)
            }
            Self::Collapse => cfg.ui.compact_after_seconds = value.trim().parse().unwrap_or(0),
            Self::Limit => cfg.ui.max_models = value.trim().parse().unwrap_or(0),
            Self::Database => cfg.storage.path = value.into(),
            Self::Folder(access, index) => {
                let paths = &mut access(cfg).paths;
                if *index == paths.len() {
                    if !value.is_empty() {
                        paths.push(value.into());
                    }
                } else if value.is_empty() {
                    paths.remove(*index);
                } else {
                    paths[*index] = value.into();
                }
            }
        }
        cfg.validate()
    }
}

impl Edit {
    fn key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers == KeyModifiers::CONTROL;
        let previous = self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.cursor
            + self.text[self.cursor..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match key.code {
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Left => self.cursor = previous,
            KeyCode::Right => self.cursor = next,
            KeyCode::Backspace => {
                self.text.drain(previous..self.cursor);
                self.cursor = previous;
            }
            KeyCode::Delete => {
                self.text.drain(self.cursor..next);
            }
            KeyCode::Char('u') if ctrl => {
                self.text.clear();
                self.cursor = 0;
            }
            KeyCode::Char(c) if !ctrl && !c.is_control() => {
                self.text.insert(self.cursor, c);
                self.cursor += c.len_utf8();
            }
            _ => {}
        }
    }
}

impl Settings {
    pub fn new(cfg: &Config) -> Self {
        Self {
            draft: cfg.clone(),
            focus: 0,
            edit: None,
            error: None,
        }
    }

    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    pub fn key(&mut self, key: KeyEvent) -> Action {
        use KeyCode::*;
        self.error = None;
        let save = matches!(key.code, Char('s' | 'S')) && key.modifiers == KeyModifiers::CONTROL;
        let nav = match key.code {
            BackTab | Up => -1,
            Tab if key.modifiers.contains(KeyModifiers::SHIFT) => -1,
            Tab | Down => 1,
            _ => 0,
        };
        if let Some(edit) = &mut self.edit {
            if key.code == Esc {
                self.edit = None;
                return Action::None;
            }
            if !save && nav == 0 && key.code != Enter {
                edit.key(key);
                return Action::None;
            }
            let mut candidate = self.draft.clone();
            if let Err(e) = edit.input.apply(&mut candidate, &edit.text) {
                self.error = Some(e.to_string());
                return Action::None;
            }
            self.draft = candidate;
            self.edit = None;
            if key.code == Enter {
                return Action::None;
            }
        }
        if save || key.code == Char('s') {
            return Action::Save(Box::new(self.draft.clone()));
        }
        let mut items = rows(&self.draft);
        match key.code {
            Esc => return Action::Cancel,
            Char('q') => return Action::Quit,
            Home => self.focus = 0,
            End => self.focus = items.len() - 1,
            _ if nav != 0 => {
                self.focus = (self.focus as isize + nav).rem_euclid(items.len() as isize) as usize
            }
            Enter | Char(' ') | Left | Right => {
                let Row(_, mut value, control) = items.swap_remove(self.focus);
                let direction = if key.code == Left { -1 } else { 1 };
                match control {
                    Control::Text(input) => {
                        if matches!(key.code, Left | Right) {
                            return Action::None;
                        }
                        if let Input::Folder(access, index) = input
                            && index == access(&mut self.draft).paths.len()
                        {
                            value.clear();
                        }
                        self.edit = Some(Edit {
                            input,
                            cursor: value.len(),
                            text: value,
                        });
                    }
                    Control::Switch(access, _) => {
                        let flag = access(&mut self.draft);
                        *flag = match key.code {
                            Left => false,
                            Right => true,
                            _ => !*flag,
                        };
                    }
                    Control::Choice(access, choices) => {
                        let item = access(&mut self.draft.ui);
                        let pos = choices.iter().position(|v| v == item).unwrap();
                        let next = (pos as isize + direction).rem_euclid(choices.len() as isize);
                        *item = choices[next as usize].into();
                    }
                    Control::Metric(id) => {
                        let shown = &mut self.draft.ui.show_metrics;
                        if let Some(i) = shown.iter().position(|v| v == id) {
                            if matches!(key.code, Left | Right) {
                                let dest = i.saturating_add_signed(direction).min(shown.len() - 1);
                                shown.swap(i, dest);
                            } else if id != "model_share"
                                && shown.iter().filter(|s| *s != "model_share").count() == 1
                            {
                                self.error = Some("期間を1つ以上表示してください。".into());
                            } else {
                                shown.remove(i);
                            }
                        } else if matches!(key.code, Enter | Char(' ')) {
                            shown.push(id.into());
                        }
                    }
                }
            }
            _ => {}
        }
        Action::None
    }
}

impl Row {
    fn hint(&self, narrow: bool) -> &'static str {
        match self.2 {
            Control::Text(Input::Zone) if narrow => "例 Asia/Tokyo",
            Control::Text(Input::Zone) => "IANA 名を入力  例 Asia/Tokyo",
            Control::Text(Input::Refresh) => "2～3600秒",
            Control::Text(Input::Collapse) => "1～3600秒",
            Control::Text(Input::Limit) => "1～50件",
            Control::Text(Input::Database) if narrow => "DB 相対 *.sqlite3",
            Control::Text(Input::Database) => "相対パス  例 data/usage.sqlite3",
            Control::Text(Input::Folder(..)) if narrow => "絶対パス 空で削除",
            Control::Text(Input::Folder(..)) => "絶対パスを入力  空欄で削除  全削除で自動検出",
            Control::Metric(_) if narrow => "Enter切替 左右順",
            Control::Metric(_) => "Enter 表示切替  左右 順序変更",
            Control::Switch(_, hint) if narrow && hint.width() > 20 => "Enter で切替",
            Control::Switch(_, hint) => hint,
            Control::Choice(..) if narrow => "左右で選択",
            Control::Choice(..) => "左右で選択  Enter で次の値",
        }
    }
}

fn help(editing: bool, width: u16) -> &'static str {
    let options = if editing {
        [
            "Enter 確定  Esc 取消  Ctrl+U 消去  Ctrl+S 保存",
            "Enter 確定 Esc 取消 Ctrl+U 消去",
            "Enter 確定 Esc 取消",
            "Enter確定 Esc取消",
            "Enter確定",
        ]
    } else {
        [
            "上下/Tab 移動  Enter 編集  s 保存  Esc 戻る  q 終了",
            "Tab 移動 Enter 編集 s 保存 Esc 戻る",
            "Enter 編集 s 保存 Esc 戻る",
            "Tab移動 Enter編集 s保存",
            "Enter編集 s保存",
        ]
    };
    options
        .into_iter()
        .find(|s| s.width() <= usize::from(width))
        .unwrap_or("Enter")
}

fn write(frame: &mut Frame, rect: Rect, text: &str, style: Style) {
    if rect.is_empty() {
        return;
    }
    let width = usize::from(rect.width);
    let clipped = text.width() > width;
    frame
        .buffer_mut()
        .set_stringn(rect.x, rect.y, text, width - usize::from(clipped), style);
    if clipped {
        frame
            .buffer_mut()
            .set_string(rect.right() - 1, rect.y, ">", style);
    }
}

fn wrap_error(text: &str, width: u16) -> Vec<&str> {
    let mut lines = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (i, c) in text.char_indices() {
        let cells = c.width().unwrap_or(0);
        if used + cells > usize::from(width) && i > start {
            lines.push(&text[start..i]);
            start = i;
            used = 0;
        }
        used += cells;
    }
    lines.push(&text[start..]);
    lines
}

impl Edit {
    fn draw(&self, frame: &mut Frame, rect: Rect, p: Palette) {
        if rect.is_empty() {
            return;
        }
        let mut start = self.cursor;
        let reserve = if self.cursor == self.text.len() { 1 } else { 3 };
        let mut used = 0;
        let width = usize::from(rect.width);
        for (i, c) in self.text[..self.cursor].char_indices().rev() {
            let next = used + c.width().unwrap_or(0);
            if next + usize::from(i > 0) + reserve > width {
                break;
            }
            used = next;
            start = i;
        }
        let mut field = rect;
        if start > 0 && width > 1 {
            frame.buffer_mut().set_string(rect.x, rect.y, "<", p.accent);
            field.x += 1;
            field.width -= 1;
        }
        write(frame, field, &self.text[start..], p.base);
        let offset = self.text[start..self.cursor]
            .width()
            .min(usize::from(field.width) - 1);
        frame.set_cursor_position((field.x + offset as u16, field.y));
    }
}

impl Settings {
    pub fn draw(&self, frame: &mut Frame, area: Rect, p: Palette) {
        let area = area.intersection(frame.area());
        if area.is_empty() {
            return;
        }
        let items = rows(&self.draft);
        let focus = self.focus;
        let row = &items[focus];
        let line = |y| Rect::new(area.x, y, area.width, 1);
        let narrow = area.width < 36;
        let stacked = narrow && area.height >= 2;
        let mut footer = area.bottom();
        let min_rows = if stacked { 2 } else { 1 };
        let hint = self.error.as_ref().map(|e| format!("! {e}"));
        if area.height > min_rows + 1 || (area.height > min_rows && hint.is_none()) {
            footer -= 1;
            write(
                frame,
                line(footer),
                help(self.editing(), area.width),
                p.muted,
            );
        }
        if footer > area.y + min_rows {
            if let Some(error) = &hint {
                let available = footer - area.y - min_rows;
                let lines = wrap_error(error, area.width);
                if lines.len() > usize::from(available) {
                    footer -= 1;
                    let message = match row.2 {
                        Control::Text(Input::Folder(..)) => "収集元は絶対パス",
                        Control::Metric(_) => "期間を1つ以上表示",
                        _ => row.hint(true),
                    };
                    write(frame, line(footer), &format!("! {message}"), p.error);
                } else {
                    for part in lines.iter().rev() {
                        footer -= 1;
                        write(frame, line(footer), part, p.error);
                    }
                }
            } else {
                footer -= 1;
                let hint = row.hint(row.hint(false).width() > usize::from(area.width));
                let index = format!("{}/{}  {}", focus + 1, items.len(), hint);
                let message = if index.width() <= usize::from(area.width) {
                    &index
                } else {
                    hint
                };
                write(frame, line(footer), message, p.secondary);
            }
        }
        let height = usize::from(footer - area.y);
        let count = (height / usize::from(min_rows)).min(items.len());
        let first = focus.saturating_sub(count / 2).min(items.len() - count);
        for (i, Row(name, value, _)) in items.iter().enumerate().skip(first).take(count) {
            let y = area.y + (i - first) as u16 * min_rows;
            let selected = i == focus;
            let mut label = line(y);
            let mut field = line(y);
            let split = if narrow { area.width / 2 } else { 22 };
            if stacked {
                field.y += 1;
                if area.width >= 24 {
                    field.x += 2;
                    field.width -= 2;
                }
            } else {
                label.width = split;
                field.x += split;
                field.width -= split;
            }
            let marker = if selected { ">" } else { " " };
            let style = if selected { p.selected } else { p.base };
            write(frame, label, &format!("{marker} {name}"), style);
            if selected && let Some(edit) = &self.edit {
                edit.draw(frame, field, p);
            } else {
                write(
                    frame,
                    field,
                    value,
                    if selected { p.accent } else { p.secondary },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyCode::*;
    use ratatui::{
        Terminal,
        backend::{Backend, TestBackend},
    };

    fn key(editor: &mut Settings, code: KeyCode) -> Action {
        editor.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn ctrl(editor: &mut Settings, ch: char) -> Action {
        editor.key(KeyEvent::new(Char(ch), KeyModifiers::CONTROL))
    }

    fn type_value(editor: &mut Settings, text: &str) {
        assert!(editor.editing());
        ctrl(editor, 'u');
        for c in text.chars() {
            assert!(matches!(key(editor, Char(c)), Action::None));
        }
    }

    fn render(editor: &Settings, width: u16, height: u16) -> String {
        let ui = Ui {
            theme: "mono".into(),
            border: "ascii".into(),
            ..Ui::default()
        };
        let mut term = Terminal::new(TestBackend::new(width + 2, height + 2)).unwrap();
        let area = Rect::new(1, 1, width, height);
        term.draw(|f| editor.draw(f, area, Palette::new(&ui)))
            .unwrap();
        if editor.editing() && !area.is_empty() {
            let pos = term.backend_mut().get_cursor_position().unwrap();
            assert!(area.contains(pos), "cursor {pos:?} outside {area:?}");
        }
        let buffer = term.backend().buffer();
        let mut text = String::new();
        for y in 0..height + 2 {
            let mut x = 0;
            while x < width + 2 {
                let symbol = buffer[(x, y)].symbol();
                if area.contains((x, y).into()) {
                    text.push_str(symbol);
                } else {
                    assert_eq!(symbol, " ");
                }
                x += symbol.width().max(1) as u16;
            }
            if y > 0 && y <= height {
                text.push('\n');
            }
        }
        text
    }

    fn focus(editor: &mut Settings, label: &str) {
        for _ in 0..100 {
            if render(editor, 58, 3).starts_with(&format!("> {label} ")) {
                return;
            }
            key(editor, Tab);
        }
        panic!("項目を表示できません {label}");
    }

    fn save(editor: &mut Settings) -> Box<Config> {
        let Action::Save(cfg) = key(editor, Char('s')) else {
            panic!("保存できません")
        };
        cfg.validate().unwrap();
        cfg
    }

    #[test]
    fn invalid_edits_stay_open_and_cancel_does_not_save() {
        let original = Config::default();
        let mut editor = Settings::new(&original);
        key(&mut editor, Enter);
        type_value(&mut editor, "qs");
        assert!(matches!(ctrl(&mut editor, 's'), Action::None));
        let invalid = render(&editor, 48, 4);
        assert!(invalid.contains("! 不明") && invalid.contains("qs"));
        assert!(matches!(key(&mut editor, Esc), Action::None));
        assert!(!editor.editing());
        assert_eq!(*save(&mut editor), original);
        key(&mut editor, Enter);
        type_value(&mut editor, "UTC");
        key(&mut editor, Tab);
        key(&mut editor, Enter);
        type_value(&mut editor, "1");
        key(&mut editor, Enter);
        assert!(render(&editor, 60, 4).contains("2～3600"));
        type_value(&mut editor, "60");
        let Action::Save(cfg) = ctrl(&mut editor, 's') else {
            panic!()
        };
        assert_eq!(cfg.general.timezone, "UTC".parse().unwrap());
        assert_eq!(cfg.general.refresh_interval_seconds, 60);
        assert_eq!(original, Config::default());
        assert!(matches!(key(&mut editor, Esc), Action::Cancel));
        assert!(matches!(key(&mut editor, Char('q')), Action::Quit));
    }

    #[test]
    fn switch_and_choice_edits_cover_the_settings_screen() {
        let mut editor = Settings::new(&Config::default());
        key(&mut editor, BackTab);
        assert!(render(&editor, 48, 3).contains("更新の自動取得"));
        assert!(!save(&mut editor).update.auto_download);
        key(&mut editor, Right);
        key(&mut editor, Right);
        assert!(save(&mut editor).update.auto_download);
        key(&mut editor, Left);
        for name in [
            "Codex 収集",
            "Claude Code 収集",
            "起動画面",
            "ホバーで展開",
            "構成比の分類",
            "対象",
            "集計期間",
            "推移の間隔",
            "表示単位",
            "テーマ",
            "枠線",
            "色数",
            "診断ログ",
            "MCP モデル名非表示",
        ] {
            focus(&mut editor, name);
            key(&mut editor, Enter);
        }
        for (name, value) in [("折り畳み (秒)", "23"), ("モデル表示件数", "16")] {
            focus(&mut editor, name);
            key(&mut editor, Enter);
            type_value(&mut editor, value);
            key(&mut editor, Enter);
        }
        let cfg = save(&mut editor);
        assert!(!cfg.collectors.codex.enabled && !cfg.collectors.claude_code.enabled);
        assert!(cfg.storage.diagnostic_log && cfg.mcp.hide_models && !cfg.update.auto_download);
        assert_eq!(
            cfg.ui,
            Ui {
                start_view: "summary".into(),
                hover_expand: false,
                compact_after_seconds: 23,
                max_models: 16,
                share_by: "provider".into(),
                provider: "codex".into(),
                range: "30d".into(),
                granularity: "hour".into(),
                units: "exact".into(),
                theme: "light".into(),
                border: "plain".into(),
                color: "truecolor".into(),
                ..Ui::default()
            }
        );
    }

    #[test]
    fn rearrange_metrics_and_keep_one_period_visible() {
        let mut editor = Settings::new(&Config::default());
        focus(&mut editor, "今日");
        key(&mut editor, Right);
        assert_eq!(
            save(&mut editor).ui.show_metrics,
            ["week", "today", "month", "model_share"]
        );
        for name in ["今日", "今週", "今月"] {
            focus(&mut editor, name);
            key(&mut editor, Enter);
        }
        assert!(render(&editor, 44, 3).contains("! 期間"));
        assert_eq!(save(&mut editor).ui.show_metrics, ["month", "model_share"]);
        key(&mut editor, BackTab);
        key(&mut editor, Enter);
        key(&mut editor, Left);
        assert_eq!(
            save(&mut editor).ui.show_metrics,
            ["month", "week", "model_share"]
        );
    }

    #[test]
    fn folder_rows_preserve_separators_unicode_and_the_other_source() {
        let mut editor = Settings::new(&Config::default());
        let base = if cfg!(windows) {
            r"C:\TokTock-test"
        } else {
            "/TokTock-test"
        };
        let one = format!("{base}/qs;資料");
        let two = format!("{base}/二 番目");
        focus(&mut editor, "Codex 収集先");
        key(&mut editor, Enter);
        type_value(&mut editor, "relative");
        key(&mut editor, Enter);
        assert!(render(&editor, 48, 3).contains("! 収集元"));
        for width in [18, 23] {
            let screen = render(&editor, width, 5);
            assert!(screen.contains("> Codex 収集先"));
            assert!(screen.contains("! 収集元は絶対パス"));
        }
        assert!(render(&editor, 37, 7).contains("指定してください。"));
        type_value(&mut editor, &one);
        key(&mut editor, Enter);
        key(&mut editor, Down);
        key(&mut editor, Enter);
        type_value(&mut editor, &two);
        key(&mut editor, Enter);
        let cfg = save(&mut editor);
        assert_eq!(cfg.collectors.codex.paths.len(), 2);
        assert_eq!(cfg.collectors.codex.paths[0].to_str(), Some(one.as_str()));
        key(&mut editor, Up);
        key(&mut editor, Enter);
        type_value(&mut editor, "");
        key(&mut editor, Enter);
        focus(&mut editor, "Claude 収集先");
        key(&mut editor, Enter);
        type_value(&mut editor, &one);
        key(&mut editor, Enter);
        let cfg = save(&mut editor);
        assert_eq!(cfg.collectors.codex.paths.len(), 1);
        assert_eq!(cfg.collectors.codex.paths[0].to_str(), Some(two.as_str()));
        assert_eq!(
            cfg.collectors.claude_code.paths[0].to_str(),
            Some(one.as_str())
        );
    }

    #[test]
    fn narrow_editor_scrolls_to_caret_without_overwriting_parent() {
        let mut editor = Settings::new(&Config::default());
        focus(&mut editor, "DB 保存先");
        key(&mut editor, Enter);
        type_value(&mut editor, "logs/q.sqlite3");
        key(&mut editor, Enter);
        assert!(render(&editor, 24, 3).contains("! DB"));
        type_value(&mut editor, "記録/日本語フォルダ/qs.sqlite3");
        for w in [0, 1, 2, 6, 17, 22, 35, 36, 37, 52, 80] {
            for h in 0..=6 {
                render(&editor, w, h);
            }
        }
        let tail = render(&editor, 19, 5);
        assert!(tail.contains("qs.sqlite3"));
        key(&mut editor, Home);
        assert!(render(&editor, 19, 5).contains("記録/日本語"));
        key(&mut editor, Right);
        key(&mut editor, Delete);
        key(&mut editor, Backspace);
        key(&mut editor, Char('新'));
        key(&mut editor, Enter);
        assert_eq!(
            save(&mut editor).storage.path.to_str(),
            Some("新/日本語フォルダ/qs.sqlite3")
        );
    }
}
