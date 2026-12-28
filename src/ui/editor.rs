//! Editor chrome (header, toolbar, canvas, notes panel and footer).

use crate::app::{App, Mode, NodeDropTarget, NoticeLevel};
use crate::domain::BranchSide;
use crate::input::Action;
use crate::text::{display_width, truncate_to_width, wrap_text};
use crate::ui::canvas;
use crate::ui::widgets::{fill, put_text, record, UiHit};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::Frame;

/// Regions of the editor screen.
#[derive(Debug, Clone, Copy)]
pub struct EditorLayout {
    pub header: Rect,
    pub toolbar: Rect,
    pub canvas: Rect,
    pub description: Option<Rect>,
    pub status: Rect,
    pub footer: Rect,
}

impl EditorLayout {
    pub fn new(area: Rect, description_panel: bool) -> Self {
        if area.height < 5 || area.width < 20 {
            return Self {
                header: area,
                toolbar: Rect::default(),
                canvas: Rect::default(),
                description: None,
                status: Rect::default(),
                footer: Rect::default(),
            };
        }
        let header = Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: 2,
        };
        let toolbar = Rect {
            x: area.x,
            y: area.y + 2,
            width: area.width,
            height: 1,
        };
        let footer = Rect {
            x: area.x,
            y: area.y + area.height - 1,
            width: area.width,
            height: 1,
        };
        let status = Rect {
            x: area.x,
            y: area.y + area.height - 2,
            width: area.width,
            height: 1,
        };
        let body_y = toolbar.y + 1;
        let body_height = status.y.saturating_sub(body_y);
        let description_width = if description_panel && area.width >= 84 {
            (area.width * 2 / 5).clamp(28, 54)
        } else {
            0
        };
        let canvas_width = area.width.saturating_sub(description_width);
        let canvas = Rect {
            x: area.x,
            y: body_y,
            width: canvas_width,
            height: body_height,
        };
        let description = if description_width > 0 {
            Some(Rect {
                x: area.x + canvas_width,
                y: body_y,
                width: description_width,
                height: body_height,
            })
        } else {
            None
        };
        Self {
            header,
            toolbar,
            canvas,
            description,
            status,
            footer,
        }
    }
}

fn mode_badge(mode: &Mode) -> (&'static str, ratatui::style::Color) {
    match mode {
        Mode::Normal => ("NORMAL", Color::Green),
        Mode::Prompt(_) => ("INPUT", Color::Yellow),
        Mode::Description(_) => ("NOTES", Color::Cyan),
        Mode::Confirm(_) => ("CONFIRM", Color::Red),
        Mode::ColorPicker(_) => ("COLOR", Color::Magenta),
        Mode::Export(_) => ("EXPORT", Color::Cyan),
        Mode::ThemePicker(_) => ("THEME", Color::Magenta),
        Mode::Settings(_) => ("SETTINGS", Color::Cyan),
        Mode::Help(_) => ("HELP", Color::Yellow),
        Mode::ContextMenu(_) => ("MENU", Color::Yellow),
        Mode::MoveMove(_) => ("MOVE", Color::Red),
    }
}

fn draw_header(app: &App, frame: &mut Frame, area: Rect) {
    let theme = &app.ui_theme;
    fill(
        frame,
        area,
        Style::default().fg(theme.foreground).bg(theme.surface),
    );
    let Some(editor) = &app.editor else {
        return;
    };
    let zoom = editor.viewport.zoom_label();
    let meta = if area.width > 60 {
        format!(
            "{} visible / {} nodes · {} · {zoom}",
            editor.layout.order.len(),
            editor.map.node_count(),
            editor.map.layout.label()
        )
    } else {
        zoom
    };
    let reserved = display_width(&meta) as u16 + 2;
    let title_width = area.width.saturating_sub(reserved + 4).min(48);
    let title = format!(
        "◆ {}",
        truncate_to_width(&editor.map.name, usize::from(title_width), true)
    );
    put_text(
        frame.buffer_mut(),
        area,
        area.x + 1,
        area.y,
        &title,
        Style::default()
            .fg(theme.accent)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    put_text(
        frame.buffer_mut(),
        area,
        area.x + area.width.saturating_sub(reserved),
        area.y,
        &meta,
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    let subtitle = if editor.dirty {
        "● modified · autosave pending"
    } else {
        "saved"
    };
    put_text(
        frame.buffer_mut(),
        area,
        area.x + 1,
        area.y + 1,
        subtitle,
        Style::default()
            .fg(if editor.dirty {
                theme.warning
            } else {
                theme.success
            })
            .bg(theme.surface),
    );
    let path = editor.selected_path();
    let path_x = area.x + 2 + display_width(subtitle) as u16;
    let available = area.width.saturating_sub(path_x.saturating_sub(area.x) + 1) as usize;
    let path = format!(
        "  {}",
        truncate_to_width(&path, available.saturating_sub(2), true)
    );
    put_text(
        frame.buffer_mut(),
        area,
        path_x,
        area.y + 1,
        &path,
        Style::default().fg(theme.muted).bg(theme.surface),
    );
}

fn toolbar_actions(app: &App) -> Vec<(Action, String, String)> {
    let keymap = &app.keymaps.editor;
    let mut items = vec![
        (
            Action::AddChild,
            "Child".to_string(),
            keymap.label_for(Action::AddChild),
        ),
        (
            Action::AddSibling,
            "Sibling".to_string(),
            keymap.label_for(Action::AddSibling),
        ),
        (
            Action::EditTitle,
            "Title".to_string(),
            keymap.label_for(Action::EditTitle),
        ),
        (
            Action::EditDescription,
            "Notes".to_string(),
            keymap.label_for(Action::EditDescription),
        ),
        (
            Action::ToggleFold,
            "Fold".to_string(),
            keymap.label_for(Action::ToggleFold),
        ),
        (
            Action::Color,
            "Color".to_string(),
            keymap.label_for(Action::Color),
        ),
        (
            Action::Search,
            "Search".to_string(),
            keymap.label_for(Action::Search),
        ),
        (
            Action::Export,
            "Export".to_string(),
            keymap.label_for(Action::Export),
        ),
        (
            Action::Theme,
            "Theme".to_string(),
            keymap.label_for(Action::Theme),
        ),
        (
            Action::Help,
            "Help".to_string(),
            keymap.label_for(Action::Help),
        ),
    ];
    if let Some(editor) = &app.editor {
        if editor.description_panel {
            items.insert(
                4,
                (
                    Action::ToggleDescriptionPanel,
                    "Hide notes".to_string(),
                    keymap.label_for(Action::ToggleDescriptionPanel),
                ),
            );
        }
    }
    items
}

fn draw_toolbar(app: &App, frame: &mut Frame, area: Rect, hits: &mut Vec<(Rect, UiHit)>) {
    let theme = &app.ui_theme;
    fill(
        frame,
        area,
        Style::default().fg(theme.foreground).bg(theme.background),
    );
    let mut x = area.x + 1;
    let right = area.x + area.width;
    for (action, label, key) in toolbar_actions(app) {
        let text = if key.is_empty() {
            format!(" {label} ")
        } else {
            format!(" {label} {key} ")
        };
        let width = display_width(&text) as u16;
        if x + width > right {
            break;
        }
        let rect = Rect {
            x,
            y: area.y,
            width,
            height: 1,
        };
        frame.render_widget(
            ratatui::widgets::Paragraph::new(text).style(
                Style::default()
                    .fg(theme.foreground)
                    .bg(theme.surface_alt)
                    .add_modifier(Modifier::BOLD),
            ),
            rect,
        );
        record(hits, rect, UiHit::Action(action));
        x += width + 1;
    }
}

fn draw_notes_panel(app: &App, frame: &mut Frame, area: Rect, hits: &mut Vec<(Rect, UiHit)>) {
    let Some(editor) = &app.editor else {
        return;
    };
    let theme = &app.ui_theme;
    let Some(node) = editor.map.get(editor.selected) else {
        return;
    };
    frame.render_widget(ratatui::widgets::Clear, area);
    frame.render_widget(
        ratatui::widgets::Block::default()
            .borders(ratatui::widgets::Borders::ALL)
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(Style::default().fg(theme.border))
            .style(Style::default().bg(theme.surface_alt))
            .title(format!(
                " Notes · {} ",
                truncate_to_width(&node.title, area.width.saturating_sub(12) as usize, true)
            )),
        area,
    );
    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let text = node.description_text().unwrap_or("");
    if text.trim().is_empty() {
        let lines = [
            "No notes yet.",
            "",
            "Press n to add a multiline description, or double-click",
            "the ✎ marker on a node.",
        ];
        for (index, line) in lines.iter().enumerate() {
            if index >= inner.height as usize {
                break;
            }
            put_text(
                frame.buffer_mut(),
                inner,
                inner.x,
                inner.y + index as u16,
                line,
                Style::default().fg(theme.muted).bg(theme.surface_alt),
            );
        }
    } else {
        let width = inner.width as usize;
        let lines = wrap_text(text, width, 10_000);
        let reserve = u16::from(inner.height >= 2);
        let text_height = inner.height.saturating_sub(reserve) as usize;
        let max_scroll = lines.len().saturating_sub(text_height.max(1));
        let scroll = editor.description_scroll.min(max_scroll);
        for (index, line) in lines.iter().skip(scroll).take(text_height).enumerate() {
            put_text(
                frame.buffer_mut(),
                inner,
                inner.x,
                inner.y + index as u16,
                line,
                Style::default().fg(theme.foreground).bg(theme.surface_alt),
            );
        }
        if reserve > 0 {
            let info = if lines.len() > text_height {
                format!("e edit · PgUp/PgDn scroll · {}/{}", scroll + 1, lines.len())
            } else {
                "e edit · Shift+N hide".to_string()
            };
            put_text(
                frame.buffer_mut(),
                inner,
                inner.x,
                inner.y + inner.height - 1,
                &truncate_to_width(&info, inner.width as usize, true),
                Style::default().fg(theme.muted).bg(theme.surface_alt),
            );
        }
    }
    record(hits, area, UiHit::DescriptionPanel);
}

fn draw_status(app: &App, frame: &mut Frame, area: Rect) {
    let theme = &app.ui_theme;
    fill(
        frame,
        area,
        Style::default().fg(theme.foreground).bg(theme.surface_alt),
    );
    let Some(editor) = &app.editor else {
        return;
    };
    let (mode, mode_color) = mode_badge(&app.mode);
    put_text(
        frame.buffer_mut(),
        area,
        area.x + 1,
        area.y,
        mode,
        Style::default()
            .fg(mode_color)
            .bg(theme.surface_alt)
            .add_modifier(Modifier::BOLD),
    );
    let mut x = area.x + 2 + mode.len() as u16;
    if let Some(NodeDropTarget::Branch(side)) = app.node_drag.and_then(|drag| drag.target) {
        let text = match side {
            BranchSide::Left => "  ← Drop to move branch left",
            BranchSide::Right => "  Drop to move branch right →",
        };
        put_text(
            frame.buffer_mut(),
            area,
            x,
            area.y,
            text,
            Style::default().fg(theme.success).bg(theme.surface_alt),
        );
        return;
    }
    if let Some(notice) = &app.notice {
        let color = match notice.level {
            NoticeLevel::Info => theme.accent,
            NoticeLevel::Warning => theme.warning,
            NoticeLevel::Error => theme.danger,
        };
        let text = format!(
            "  {}",
            truncate_to_width(&notice.text, area.width.saturating_sub(x) as usize, true)
        );
        put_text(
            frame.buffer_mut(),
            area,
            x,
            area.y,
            &text,
            Style::default().fg(color).bg(theme.surface_alt),
        );
        return;
    }
    let mut pieces: Vec<String> = Vec::new();
    if !editor.marked.is_empty() {
        pieces.push(format!("{} marked", editor.marked.len()));
    }
    if !editor.search_query.is_empty() {
        let hit = editor
            .search_hits
            .get(editor.search_index)
            .map(|_| {
                format!(
                    " ({}/{})",
                    editor.search_index + 1,
                    editor.search_hits.len()
                )
            })
            .unwrap_or_else(|| " (0)".to_string());
        pieces.push(format!("/{}{}", editor.search_query, hit));
    }
    if let Some(label) = editor.history.undo_label() {
        pieces.push(format!("undo: {label}"));
    }
    if editor.history.redo_len() > 0 {
        pieces.push(format!("redo ×{}", editor.history.redo_len()));
    }
    if editor.map.collapsed(editor.map.root_id) {
        pieces.push("root folded".into());
    }
    if let Some(warning) = &editor.read_warning {
        pieces.push(warning.clone());
    }
    let text = pieces.join("  ·  ");
    if !text.is_empty() {
        put_text(
            frame.buffer_mut(),
            area,
            x,
            area.y,
            &truncate_to_width(
                &text,
                area.width.saturating_sub(x.saturating_sub(area.x) + 1) as usize,
                true,
            ),
            Style::default().fg(theme.muted).bg(theme.surface_alt),
        );
        x = area.x + 1;
    }
    let right = format!(
        "depth {} / {} visible",
        editor.map.depth(editor.selected),
        editor.layout.order.len()
    );
    let right_x = area.x + area.width.saturating_sub(display_width(&right) as u16 + 1);
    if right_x > x {
        put_text(
            frame.buffer_mut(),
            area,
            right_x,
            area.y,
            &right,
            Style::default().fg(theme.muted).bg(theme.surface_alt),
        );
    }
}

fn draw_footer(app: &App, frame: &mut Frame, area: Rect) {
    let theme = &app.ui_theme;
    fill(
        frame,
        area,
        Style::default().fg(theme.muted).bg(theme.background),
    );
    let keymap = &app.keymaps.editor;
    let hint = format!(
        "{} child · {} sibling · {} edit · {} notes · {} mark · {} delete · {} fold · {} color · {} undo · {} search · {} help · {} home",
        keymap.label_for(Action::AddChild),
        keymap.label_for(Action::AddSibling),
        keymap.label_for(Action::EditTitle),
        keymap.label_for(Action::EditDescription),
        keymap.label_for(Action::ToggleMark),
        keymap.label_for(Action::Delete),
        keymap.label_for(Action::ToggleFold),
        keymap.label_for(Action::Color),
        keymap.label_for(Action::Undo),
        keymap.label_for(Action::Search),
        keymap.label_for(Action::Help),
        keymap.label_for(Action::Home),
    );
    put_text(
        frame.buffer_mut(),
        area,
        area.x + 1,
        area.y,
        &truncate_to_width(&hint, area.width.saturating_sub(2) as usize, true),
        Style::default().fg(theme.muted).bg(theme.background),
    );
}

/// Render the editor screen.
pub fn render(
    app: &App,
    frame: &mut Frame,
    layout: &EditorLayout,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let Some(editor) = &app.editor else {
        return None;
    };
    if layout.header.width == 0 || layout.canvas.height == 0 {
        return None;
    }
    draw_header(app, frame, layout.header);
    draw_toolbar(app, frame, layout.toolbar, hits);
    let minimap = canvas::minimap_rect(layout.canvas, editor);
    canvas::render(app, editor, frame, layout.canvas, minimap, hits);
    if let Some(area) = layout.description {
        draw_notes_panel(app, frame, area, hits);
    }
    draw_status(app, frame, layout.status);
    draw_footer(app, frame, layout.footer);
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_splits_canvas_and_notes() {
        let area = Rect::new(0, 0, 120, 40);
        let layout = EditorLayout::new(area, true);
        assert!(layout.canvas.height > 0);
        assert!(layout.description.is_some());
        assert_eq!(
            layout.canvas.width + layout.description.unwrap().width,
            area.width
        );
    }

    #[test]
    fn narrow_layout_hides_notes() {
        let layout = EditorLayout::new(Rect::new(0, 0, 60, 20), true);
        assert!(layout.description.is_none());
    }
}
