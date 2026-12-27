//! Modal overlays: prompts, confirmations, color/theme/export pickers,
//! settings, help, the context menu and node-move mode.

use crate::app::{
    App, ColorFocus, ColorPickerState, ConfirmKind, ContextMenuState, DescriptionState,
    ExportField, ExportState, HelpFocus, HelpState, Mode, MoveState, PromptKind, PromptState,
    SettingField, SettingsState, ThemePickerState,
};
use crate::commands::ColorSlot;
use crate::domain::{NamedColor, NodeColor, Rgb};
use crate::import::suggestions::Suggestions;
use crate::text::{display_width, truncate_to_width, wrap_text};
use crate::themes::{ColorPair, Theme, UiTheme};
use crate::ui::help;
use crate::ui::widgets::{
    button, centered, fill, label, panel, panel_style, put_text, record, single_line_input,
    text_area, Button, UiHit,
};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;
use std::path::PathBuf;

/// Render the active overlay. Returns the text cursor position, if any.
pub fn render(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    match &app.mode {
        Mode::Normal => None,
        Mode::Prompt(state) => prompt(app, frame, area, state, hits),
        Mode::Description(state) => description(app, frame, area, state, hits),
        Mode::Confirm(state) => confirm(app, frame, area, state, hits),
        Mode::ColorPicker(state) => color_picker(app, frame, area, state, hits),
        Mode::Export(state) => export(app, frame, area, state, hits),
        Mode::ThemePicker(state) => theme_picker(app, frame, area, state, hits),
        Mode::Settings(state) => settings(app, frame, area, state, hits),
        Mode::Help(state) => help_overlay(app, frame, area, state, hits),
        Mode::ContextMenu(state) => context_menu(app, frame, area, state, hits),
        Mode::MoveMove(state) => move_overlay(app, frame, area, state, hits),
    }
}

// ---------------------------------------------------------------------------
// Shared dialog pieces
// ---------------------------------------------------------------------------

fn buttons_row(
    frame: &mut Frame,
    row: Rect,
    confirm: &str,
    cancel: &str,
    theme: &UiTheme,
    hits: &mut Vec<(Rect, UiHit)>,
    confirm_enabled: bool,
) {
    if row.height == 0 || row.width == 0 {
        return;
    }
    let confirm_width = display_width(confirm) as u16 + 4;
    let cancel_width = display_width(cancel) as u16 + 4;
    let gap = 2;
    let total = confirm_width + cancel_width + gap;
    let start = row.x + row.width.saturating_sub(total) / 2;
    let confirm_rect = button(
        frame,
        Rect {
            x: start,
            y: row.y,
            width: confirm_width,
            height: 1,
        },
        confirm,
        theme,
        confirm_enabled,
    );
    record(hits, confirm_rect, UiHit::Button(Button::Confirm));
    let cancel_rect = button(
        frame,
        Rect {
            x: start + confirm_width + gap,
            y: row.y,
            width: cancel_width,
            height: 1,
        },
        cancel,
        theme,
        false,
    );
    record(hits, cancel_rect, UiHit::Button(Button::Cancel));
}

fn error_line(frame: &mut Frame, area: Rect, y: u16, text: &str, theme: &UiTheme) {
    if text.is_empty() || y < area.y || y >= area.y + area.height {
        return;
    }
    put_text(
        frame.buffer_mut(),
        area,
        area.x,
        y,
        &truncate_to_width(text, area.width as usize, true),
        Style::default().fg(theme.danger).bg(theme.surface),
    );
}

fn dialog_rect(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width.saturating_sub(2)).max(12);
    let height = height.min(area.height.saturating_sub(2)).max(3);
    Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    }
}

// ---------------------------------------------------------------------------
// Prompts
// ---------------------------------------------------------------------------

fn prompt(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &PromptState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    if let Some(files) = &state.suggestions {
        return import_prompt(frame, area, state, files, theme, hits);
    }
    let multiline = state.multiline();
    let height = if multiline { 17 } else { 9 };
    let rect = dialog_rect(area, 78, height);
    panel(frame, rect, state.title(), theme, true);
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(4),
        height: rect.height.saturating_sub(2),
    };
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let hint_lines = wrap_text(state.hint(), inner.width as usize, 2);
    for (index, line) in hint_lines.iter().enumerate() {
        if index as u16 >= inner.height {
            break;
        }
        put_text(
            frame.buffer_mut(),
            inner,
            inner.x,
            inner.y + index as u16,
            line,
            Style::default().fg(theme.muted).bg(theme.surface),
        );
    }
    let mut cursor = None;
    if multiline {
        let input_area = Rect {
            x: inner.x,
            y: inner.y + 3,
            width: inner.width,
            height: inner.height.saturating_sub(7),
        };
        if input_area.height > 0 {
            cursor = text_area(frame, input_area, &state.input, true, theme);
        }
        if let Some(extra) = prompt_extra(state) {
            let y = input_area.y + input_area.height;
            put_text(
                frame.buffer_mut(),
                inner,
                inner.x,
                y,
                &truncate_to_width(&extra, inner.width as usize, true),
                Style::default().fg(theme.muted).bg(theme.surface),
            );
        }
    } else {
        let input_area = Rect {
            x: inner.x,
            y: inner.y + 3,
            width: inner.width,
            height: 1,
        };
        cursor = single_line_input(frame, input_area, &state.input, true, theme, "Type here…");
        if let Some(extra) = prompt_extra(state) {
            let y = input_area.y + 2;
            put_text(
                frame.buffer_mut(),
                inner,
                inner.x,
                y,
                &truncate_to_width(&extra, inner.width as usize, true),
                Style::default().fg(theme.muted).bg(theme.surface),
            );
        }
    }
    if let Some(error) = &state.error {
        error_line(
            frame,
            inner,
            rect.y + rect.height.saturating_sub(4),
            error,
            theme,
        );
    }
    buttons_row(
        frame,
        Rect {
            x: inner.x,
            y: rect.y + rect.height.saturating_sub(2),
            width: inner.width,
            height: 1,
        },
        "OK",
        "Cancel",
        theme,
        hits,
        true,
    );
    cursor
}

fn import_prompt(
    frame: &mut Frame,
    area: Rect,
    state: &PromptState,
    files: &Suggestions,
    theme: &UiTheme,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let rect = centered(area, 84, 19);
    panel(frame, rect, state.title(), theme, true);
    let width = rect.width.saturating_sub(4);
    if rect.height < 3 || width == 0 {
        return None;
    }
    let row = |offset| Rect::new(rect.x + 2, rect.y + offset, width, 1);
    let cursor = single_line_input(frame, row(1), &state.input, true, theme, "");
    if rect.height < 6 {
        return cursor;
    }
    label(frame, row(2), state.hint(), theme);
    let limit = usize::from(rect.height.saturating_sub(6));
    let start = files
        .selected
        .unwrap_or(0)
        .saturating_add(1)
        .saturating_sub(limit);
    for index in start..(start + limit).min(files.len()) {
        let name = files.name(index)?;
        let line = row(3 + (index - start) as u16);
        let selected = files.selected == Some(index);
        let style = if selected {
            Style::default()
                .fg(theme.on_selection)
                .bg(theme.selection_bg)
        } else if name.ends_with('/') {
            Style::default().fg(theme.accent).bg(theme.surface)
        } else {
            panel_style(theme)
        };
        let marker = if selected { "›" } else { " " };
        let text = crate::text::pad_to_width(&format!("{marker} {name}"), width as usize);
        put_text(frame.buffer_mut(), line, line.x, line.y, &text, style);
        record(hits, line, UiHit::Row(index));
    }
    let status = row(rect.height - 3);
    if let Some(error) = state.error.as_ref().or(files.error.as_ref()) {
        error_line(frame, status, status.y, error, theme);
    } else if files.len() == 0 {
        label(frame, status, "No matching files or folders", theme);
    } else if limit > 0 {
        let count = format!(
            "{}–{} of {}",
            start + 1,
            (start + limit).min(files.len()),
            files.len()
        );
        label(frame, status, &count, theme);
    }
    buttons_row(
        frame,
        row(rect.height - 2),
        "Open",
        "Cancel",
        theme,
        hits,
        true,
    );
    cursor
}

fn prompt_extra(state: &PromptState) -> Option<String> {
    let length = state.input.text.chars().count();
    match state.kind {
        PromptKind::HomeSearch => Some(format!(
            "{} character(s) · filter updates as you type",
            length
        )),
        PromptKind::EditorSearch => Some(format!("{} character(s)", length)),
        PromptKind::ExpandDepth => Some(format!("Current: {}", state.input.text)),
        PromptKind::MapDescription | PromptKind::NodeTitle(_) => {
            Some(format!("{} characters", length))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Notes editor
// ---------------------------------------------------------------------------

fn description(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &DescriptionState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let width = (area.width * 9 / 10).clamp(40, 110);
    let height = (area.height * 9 / 10).clamp(10, 40);
    let rect = dialog_rect(area, width, height);
    panel(
        frame,
        rect,
        &format!(
            "Notes · {}",
            truncate_to_width(&state.title, rect.width.saturating_sub(14) as usize, true)
        ),
        theme,
        true,
    );
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(4),
        height: rect.height.saturating_sub(2),
    };
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let status = if state.input.multiline {
        "Ctrl+S save · Esc cancel · Tab preview"
    } else {
        "Ctrl+S save · Esc cancel · Ctrl+P edit"
    };
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        inner.y,
        status,
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    let body = Rect {
        x: inner.x,
        y: inner.y + 2,
        width: inner.width,
        height: inner.height.saturating_sub(5),
    };
    let mut cursor = None;
    if state.preview {
        draw_markdown_preview(frame, body, &state.input.text, theme);
    } else {
        cursor = text_area(frame, body, &state.input, true, theme);
    }
    let info = format!(
        "{} characters · {} lines{}",
        state.input.text.chars().count(),
        state.input.text.lines().count().max(1),
        if state.changed() { " · modified" } else { "" }
    );
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        body.y + body.height,
        &truncate_to_width(&info, inner.width as usize, true),
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    if state.discard_armed {
        put_text(
            frame.buffer_mut(),
            inner,
            inner.x,
            body.y + body.height + 1,
            "Unsaved changes: press Ctrl+S to save, Esc again to discard.",
            Style::default().fg(theme.warning).bg(theme.surface),
        );
    }
    buttons_row(
        frame,
        Rect {
            x: inner.x,
            y: rect.y + rect.height.saturating_sub(2),
            width: inner.width,
            height: 1,
        },
        "Save",
        "Cancel",
        theme,
        hits,
        true,
    );
    cursor
}

fn draw_markdown_preview(frame: &mut Frame, area: Rect, text: &str, theme: &UiTheme) {
    if area.height == 0 {
        return;
    }
    let mut lines: Vec<(String, Style)> = Vec::new();
    let width = area.width.max(1) as usize;
    for raw in text.lines() {
        let trimmed = raw.trim_end();
        if trimmed.trim_start().starts_with("```") {
            lines.push((
                "──────── code ────────".to_string(),
                Style::default().fg(theme.muted).bg(theme.surface_alt),
            ));
            continue;
        }
        let (line, style) = if let Some(heading) = trimmed.strip_prefix("# ") {
            (
                heading.to_uppercase(),
                Style::default()
                    .fg(theme.accent)
                    .bg(theme.surface_alt)
                    .add_modifier(Modifier::BOLD),
            )
        } else if let Some(heading) = trimmed.strip_prefix("## ") {
            (
                heading.to_string(),
                Style::default()
                    .fg(theme.accent)
                    .bg(theme.surface_alt)
                    .add_modifier(Modifier::BOLD),
            )
        } else if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            (
                format!("• {item}"),
                Style::default().fg(theme.foreground).bg(theme.surface_alt),
            )
        } else if let Some(quote) = trimmed.strip_prefix("> ") {
            (
                format!("│ {quote}"),
                Style::default().fg(theme.muted).bg(theme.surface_alt),
            )
        } else {
            (
                trimmed.to_string(),
                Style::default().fg(theme.foreground).bg(theme.surface_alt),
            )
        };
        for wrapped in wrap_text(&line, width, 1000) {
            lines.push((wrapped, style));
        }
    }
    for (index, (line, style)) in lines.iter().take(area.height as usize).enumerate() {
        put_text(
            frame.buffer_mut(),
            area,
            area.x,
            area.y + index as u16,
            &truncate_to_width(line, width, false),
            *style,
        );
    }
    if lines.len() > area.height as usize {
        let more = format!("… {} more line(s)", lines.len() - area.height as usize);
        put_text(
            frame.buffer_mut(),
            area,
            area.x,
            area.y + area.height - 1,
            &truncate_to_width(&more, width, true),
            Style::default().fg(theme.muted).bg(theme.surface_alt),
        );
    }
}

// ---------------------------------------------------------------------------
// Confirmation
// ---------------------------------------------------------------------------

fn confirm(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &crate::app::ConfirmState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let rect = dialog_rect(area, 68, 11);
    panel(frame, rect, "Please confirm", theme, true);
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(4),
        height: rect.height.saturating_sub(2),
    };
    let lines = wrap_text(&state.message, inner.width as usize, 4);
    for (index, line) in lines.iter().enumerate() {
        if index as u16 >= inner.height.saturating_sub(4) {
            break;
        }
        put_text(
            frame.buffer_mut(),
            inner,
            inner.x,
            inner.y + index as u16,
            line,
            Style::default().fg(theme.foreground).bg(theme.surface),
        );
    }
    let hint = if matches!(
        state.kind,
        ConfirmKind::DeleteMap(_) | ConfirmKind::DeleteNode(_)
    ) {
        "This action is destructive. Use u to undo node deletions."
    } else {
        "The existing file will be replaced."
    };
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        inner.y + inner.height.saturating_sub(3),
        &truncate_to_width(hint, inner.width as usize, true),
        Style::default().fg(theme.warning).bg(theme.surface),
    );
    let y = rect.y + rect.height.saturating_sub(2);
    let start = inner.x + inner.width.saturating_sub(22) / 2;
    let yes = button(
        frame,
        Rect {
            x: start,
            y,
            width: 10,
            height: 1,
        },
        "Yes",
        theme,
        state.yes,
    );
    record(hits, yes, UiHit::Button(Button::Confirm));
    let no = button(
        frame,
        Rect {
            x: start + 12,
            y,
            width: 10,
            height: 1,
        },
        "No",
        theme,
        !state.yes,
    );
    record(hits, no, UiHit::Button(Button::Cancel));
    None
}

// ---------------------------------------------------------------------------
// Color picker
// ---------------------------------------------------------------------------

fn color_picker(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &ColorPickerState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let rect = centered(area, 72, 20);
    let title = format!("Choose a color · {}", app.theme.name);
    panel(frame, rect, &title, theme, true);
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(4),
        height: rect.height.saturating_sub(2),
    };
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let target = match state.target {
        crate::app::ColorTarget::Node(_)
            if app.editor.as_ref().is_some_and(|e| !e.marked.is_empty()) =>
        {
            let count = app.editor.as_ref().map_or(0, |e| e.marked.len());
            if state.branch {
                format!("{count} marked · include descendants")
            } else {
                format!("{count} marked · nodes only")
            }
        }
        crate::app::ColorTarget::Node(id) => app
            .editor
            .as_ref()
            .and_then(|editor| editor.map.get(id))
            .map(|node| format!("Node: {}", truncate_to_width(&node.title, 38, true)))
            .unwrap_or_else(|| "Node".to_string()),
        crate::app::ColorTarget::Map(_) => "Mind map color".to_string(),
    };
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        inner.y,
        &truncate_to_width(&target, inner.width as usize, true),
        Style::default()
            .fg(theme.foreground)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    if matches!(state.target, crate::app::ColorTarget::Node(_)) {
        let mut x = inner.x;
        let padding = if inner.width >= 47 { " " } else { "" };
        let slots =
            ColorSlot::ALL.map(|slot| (slot, format!("{padding}{}{padding}", slot.label())));
        let mut visible = slots.as_slice();
        let mut needed = 0;
        for (slot, text) in &slots {
            needed += text.len() + 1;
            if *slot == state.slot {
                break;
            }
        }
        while needed > usize::from(inner.width) + 1 && visible.len() > 1 {
            needed -= visible[0].1.len() + 1;
            visible = &visible[1..];
        }
        for (slot, text) in visible {
            let slot = *slot;
            let width = display_width(text) as u16;
            if x + width > inner.x + inner.width {
                break;
            }
            let rect = Rect {
                x,
                y: inner.y + 1,
                width,
                height: 1,
            };
            let selected = state.slot == slot;
            let focused = selected && state.focus == ColorFocus::Slot;
            frame.render_widget(
                Paragraph::new(text.as_str()).style(if selected {
                    Style::default()
                        .fg(theme.on_selection)
                        .bg(theme.selection_bg)
                        .add_modifier(if focused {
                            Modifier::BOLD | Modifier::UNDERLINED
                        } else {
                            Modifier::BOLD
                        })
                } else {
                    Style::default().fg(theme.foreground).bg(theme.surface_alt)
                }),
                rect,
            );
            record(hits, rect, UiHit::ColorSlot(slot));
            x += width + 1;
        }
    } else {
        put_text(
            frame.buffer_mut(),
            inner,
            inner.x,
            inner.y + 1,
            "The color is shown on the map swatch and in exports.",
            Style::default().fg(theme.muted).bg(theme.surface),
        );
    }

    let cursor = if state.slot == ColorSlot::Recently {
        recent_color_list(frame, inner, state, theme, hits);
        None
    } else {
        color_swatches(app, frame, area, inner, state, hits)
    };
    if let Some(error) = &state.error {
        error_line(
            frame,
            inner,
            rect.y + rect.height.saturating_sub(4),
            error,
            theme,
        );
    }
    buttons_row(
        frame,
        Rect {
            x: inner.x,
            y: rect.y + rect.height.saturating_sub(2),
            width: inner.width,
            height: 1,
        },
        "Apply",
        "Cancel",
        theme,
        hits,
        state.slot != ColorSlot::Recently || !state.recent_colors.is_empty(),
    );
    cursor
}

fn recent_color_list(
    frame: &mut Frame,
    inner: Rect,
    state: &ColorPickerState,
    theme: &UiTheme,
    hits: &mut Vec<(Rect, UiHit)>,
) {
    let hint = if state.recent_colors.is_empty() {
        "Change a node's colors to save a combination."
    } else if state.focus == ColorFocus::Slot {
        "← → change slot · Tab choose a combination"
    } else {
        "↑ ↓ choose · Enter apply · Tab slots"
    };
    label(
        frame,
        Rect::new(inner.x, inner.y + 2, inner.width, 1),
        hint,
        theme,
    );
    if state.recent_colors.is_empty() {
        return;
    }
    let show_values = inner.width >= 41;
    let column_width = usize::from(inner.width.saturating_sub(10) / 4).max(8);
    if show_values {
        let header = format!(
            "          {:<column_width$}{:<column_width$}{:<column_width$}Line",
            "Text", "Fill", "Border"
        );
        label(
            frame,
            Rect::new(inner.x, inner.y + 3, inner.width, 1),
            &header,
            theme,
        );
    }
    let first_row = if show_values { 4 } else { 3 };
    let rows = usize::from(inner.height.saturating_sub(first_row + 3));
    let start = state.index.saturating_add(1).saturating_sub(rows);
    for (index, style) in state
        .recent_colors
        .iter()
        .enumerate()
        .skip(start)
        .take(rows)
    {
        let row = Rect::new(
            inner.x,
            inner.y + first_row + (index - start) as u16,
            inner.width,
            1,
        );
        let selected = index == state.index && state.focus == ColorFocus::Palette;
        let row_style = if selected {
            Style::default()
                .fg(theme.on_selection)
                .bg(theme.selection_bg)
        } else {
            panel_style(theme)
        };
        let text = style
            .foreground
            .map_or(theme.rgb.foreground, NodeColor::rgb);
        let fill = style
            .background
            .map_or_else(|| theme.rgb.pair_for(text).fill, NodeColor::rgb);
        let (ink, fill) = theme.node_pair(ColorPair { text, fill });
        let border = style.border.map_or(ink, |color| theme.node_color(color));
        let line = style
            .connection
            .map_or(ink, |color| theme.node_color(color));
        let mut spans = vec![
            Span::raw(if selected { "› " } else { "  " }),
            Span::styled("│", Style::default().fg(border).bg(fill)),
            Span::styled(" Aa ", Style::default().fg(ink).bg(fill)),
            Span::styled("│", Style::default().fg(border).bg(fill)),
            Span::styled("─ ", Style::default().fg(line).bg(theme.surface)),
        ];
        if show_values {
            for color in [
                style.foreground,
                style.background,
                style.border,
                style.connection,
            ] {
                let value = color.map_or_else(|| "Auto".to_string(), |color| color.rgb().hex());
                spans.push(Span::raw(format!("{value:<column_width$}")));
            }
        }
        frame.render_widget(Paragraph::new(Line::from(spans)).style(row_style), row);
        record(hits, row, UiHit::Row(index));
    }
}

fn color_swatches(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    state: &ColorPickerState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let hint = match state.focus {
        ColorFocus::Slot => "← → change slot · Tab choose colors",
        ColorFocus::Palette => "Arrows choose · Tab custom color · Enter apply",
        ColorFocus::Custom => "Type or paste a color · Enter apply and save",
    };
    label(
        frame,
        Rect::new(inner.x, inner.y + 2, inner.width, 1),
        hint,
        theme,
    );
    let columns = ColorPickerState::columns(area.width);
    let cell_width = inner.width / columns as u16;
    let rows = usize::from(inner.height.saturating_sub(7));
    let selected_index = if state.focus == ColorFocus::Custom {
        state.custom_index()
    } else {
        state.index
    };
    let selected_row = selected_index / columns;
    let first = selected_row.saturating_add(1).saturating_sub(rows) * columns;
    let last = (first + columns * rows).min(state.custom_index() + 1);
    for index in first..last {
        let row = ((index - first) / columns) as u16;
        let col = (index % columns) as u16;
        let cell = Rect {
            x: inner.x + col * cell_width,
            y: inner.y + 3 + row,
            width: cell_width.saturating_sub(1),
            height: 1,
        };
        let selected = index == selected_index && state.focus != ColorFocus::Slot;
        let (name, style) = if let Some(color) = state.color(index) {
            let name = if index < state.first_named() {
                state.suggestions[index - 1].0.clone()
            } else {
                color.label()
            };
            let pair = if state.slot == ColorSlot::Background {
                ColorPair {
                    text: app.theme.foreground,
                    fill: color.rgb(),
                }
            } else {
                app.theme.pair_for(color.rgb())
            };
            let (ink, fill) = theme.node_pair(pair);
            (name, Style::default().fg(ink).bg(fill))
        } else {
            let name = if index == ColorPickerState::DEFAULT_INDEX {
                "Default"
            } else {
                "Custom…"
            };
            (
                name.to_string(),
                Style::default().fg(theme.foreground).bg(theme.surface_alt),
            )
        };
        let marker = if selected { "›" } else { " " };
        let text = crate::text::pad_to_width(&format!("{marker} {name}"), cell.width as usize);
        let style = if selected {
            style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            style
        };
        put_text(frame.buffer_mut(), cell, cell.x, cell.y, &text, style);
        record(hits, cell, UiHit::Row(index));
    }

    let custom_y = inner.y + inner.height.saturating_sub(5);
    let preview_color = if state.focus == ColorFocus::Custom {
        NodeColor::parse(&state.custom.text)
    } else {
        state.color(state.index)
    };
    if let Some(color) = preview_color {
        let preview = if state.slot == ColorSlot::Pair {
            let pair = app.theme.pair_for(color.rgb());
            format!("Text {}   Fill {}", pair.text, pair.fill)
        } else {
            format!("{} {}", state.slot.label(), color.rgb())
        };
        label(
            frame,
            Rect::new(inner.x, custom_y.saturating_sub(1), inner.width, 1),
            &preview,
            theme,
        );
    }
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        custom_y,
        "Custom color (#rrggbb or name):",
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    let custom_area = Rect {
        x: inner.x,
        y: custom_y + 1,
        width: inner.width,
        height: 1,
    };
    let cursor = single_line_input(
        frame,
        custom_area,
        &state.custom,
        state.focus == ColorFocus::Custom,
        theme,
        "#rrggbb, blue, orange…",
    );
    record(hits, custom_area, UiHit::Row(state.custom_index()));
    cursor
}

// ---------------------------------------------------------------------------
// Export dialog
// ---------------------------------------------------------------------------

fn export(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &ExportState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let rect = dialog_rect(area, 84, 24);
    panel(frame, rect, state.title(), theme, true);
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(4),
        height: rect.height.saturating_sub(2),
    };
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let mut cursor = None;
    let row_height = 1;
    let mut y = inner.y;
    let fields = [
        ExportField::Format,
        ExportField::Path,
        ExportField::Scope,
        ExportField::ExpandAll,
        ExportField::Descriptions,
        ExportField::Title,
        ExportField::Dates,
        ExportField::FoldIndicators,
        ExportField::Background,
        ExportField::Theme,
        ExportField::Connections,
    ];
    for (index, field) in fields.iter().enumerate() {
        let focused = state.field == *field;
        let row = Rect {
            x: inner.x,
            y,
            width: inner.width,
            height: row_height,
        };
        if focused {
            fill(
                frame,
                row,
                Style::default().fg(theme.foreground).bg(theme.surface_alt),
            );
        }
        let marker = if focused { "›" } else { " " };
        put_text(
            frame.buffer_mut(),
            row,
            row.x,
            row.y,
            marker,
            Style::default().fg(theme.accent).bg(if focused {
                theme.surface_alt
            } else {
                theme.surface
            }),
        );
        let name = export_field_label(*field);
        put_text(
            frame.buffer_mut(),
            row,
            row.x + 2,
            row.y,
            name,
            Style::default()
                .fg(if focused {
                    theme.foreground
                } else {
                    theme.muted
                })
                .bg(if focused {
                    theme.surface_alt
                } else {
                    theme.surface
                }),
        );
        let value_x = row.x + 17;
        if *field == ExportField::Path {
            let path_area = Rect {
                x: value_x,
                y: row.y,
                width: row.width.saturating_sub(17),
                height: 1,
            };
            if path_area.width > 4 {
                cursor =
                    single_line_input(frame, path_area, &state.path, focused, theme, "output path");
            }
        } else {
            let value = export_value(state, *field);
            put_text(
                frame.buffer_mut(),
                row,
                value_x,
                row.y,
                &truncate_to_width(&value, row.width.saturating_sub(17) as usize, true),
                Style::default()
                    .fg(if focused {
                        theme.foreground
                    } else {
                        theme.accent
                    })
                    .bg(if focused {
                        theme.surface_alt
                    } else {
                        theme.surface
                    }),
            );
        }
        record(hits, row, UiHit::Row(index));
        y += 1;
    }
    let notes = wrap_text(
        crate::export::format_notes(state.format),
        inner.width as usize,
        2,
    );
    for (index, line) in notes.iter().enumerate() {
        put_text(
            frame.buffer_mut(),
            inner,
            inner.x,
            y + 1 + index as u16,
            line,
            Style::default().fg(theme.muted).bg(theme.surface),
        );
    }
    if let Some(error) = &state.error {
        error_line(
            frame,
            inner,
            rect.y + rect.height.saturating_sub(4),
            error,
            theme,
        );
    }
    buttons_row(
        frame,
        Rect {
            x: inner.x,
            y: rect.y + rect.height.saturating_sub(2),
            width: inner.width,
            height: 1,
        },
        "Export",
        "Cancel",
        theme,
        hits,
        true,
    );
    cursor
}

fn export_field_label(field: ExportField) -> &'static str {
    match field {
        ExportField::Format => "Format",
        ExportField::Path => "File",
        ExportField::Scope => "Scope",
        ExportField::ExpandAll => "Expand folded",
        ExportField::Descriptions => "Include notes",
        ExportField::Title => "Map title",
        ExportField::Dates => "Dates",
        ExportField::FoldIndicators => "Fold markers",
        ExportField::Background => "Background",
        ExportField::Theme => "Theme",
        ExportField::Connections => "Connections",
        ExportField::Export => "",
        ExportField::Cancel => "",
    }
}

fn export_value(state: &ExportState, field: ExportField) -> String {
    match field {
        ExportField::Format => state.format.label().to_string(),
        ExportField::Path => String::new(),
        ExportField::Scope => state.settings.scope.label().to_string(),
        ExportField::ExpandAll => yes_no(state.settings.expand_all),
        ExportField::Descriptions => yes_no(state.settings.include_descriptions),
        ExportField::Title => yes_no(state.settings.include_title),
        ExportField::Dates => yes_no(state.settings.include_dates),
        ExportField::FoldIndicators => yes_no(state.settings.include_fold_indicators),
        ExportField::Background => state.settings.background.label().to_string(),
        ExportField::Theme => state.settings.theme.label().to_string(),
        ExportField::Connections => state.settings.connections.label().to_string(),
        ExportField::Export => String::new(),
        ExportField::Cancel => String::new(),
    }
}

fn yes_no(value: bool) -> String {
    if value {
        "yes".to_string()
    } else {
        "no".to_string()
    }
}

// ---------------------------------------------------------------------------
// Theme picker
// ---------------------------------------------------------------------------

fn theme_picker(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &ThemePickerState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let height = (state.names.len() as u16 + 5).min(area.height.saturating_sub(2));
    let rect = dialog_rect(area, 52, height);
    panel(frame, rect, "Theme", theme, true);
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(4),
        height: rect.height.saturating_sub(2),
    };
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        inner.y,
        "Preview is applied immediately; Enter keeps it for this map.",
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    let list_height = inner.height.saturating_sub(4);
    for (index, name) in state
        .names
        .iter()
        .take(usize::from(list_height))
        .enumerate()
    {
        let row = Rect {
            x: inner.x,
            y: inner.y + 2 + index as u16,
            width: inner.width,
            height: 1,
        };
        let selected = index == state.index;
        let current = name.eq_ignore_ascii_case(&app.theme.name);
        fill(
            frame,
            row,
            if selected {
                Style::default()
                    .fg(theme.on_selection)
                    .bg(theme.selection_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.foreground).bg(theme.surface)
            },
        );
        let prefix = if selected {
            "›"
        } else if current {
            "●"
        } else {
            " "
        };
        let value = if name.eq_ignore_ascii_case("custom") {
            format!("{prefix} custom (config overrides)")
        } else {
            format!("{prefix} {}", Theme::display_name(name))
        };
        put_text(
            frame.buffer_mut(),
            row,
            row.x,
            row.y,
            &truncate_to_width(&value, row.width as usize, true),
            Style::default()
                .fg(if selected {
                    theme.on_selection
                } else {
                    theme.foreground
                })
                .bg(if selected {
                    theme.selection_bg
                } else {
                    theme.surface
                }),
        );
        record(hits, row, UiHit::Row(index));
    }
    let hint = "↑↓ preview · Enter apply · Esc cancel";
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        rect.y + rect.height.saturating_sub(2),
        hint,
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    None
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

fn settings(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &SettingsState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let rect = dialog_rect(area, 78, 23);
    panel(frame, rect, "Settings", theme, true);
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(4),
        height: rect.height.saturating_sub(2),
    };
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        inner.y,
        "←/→ or Enter changes values · Tab moves · Ctrl+S saves",
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    let mut y = inner.y + 2;
    for (index, field) in SettingField::ALL.iter().enumerate() {
        if *field == SettingField::Save || *field == SettingField::Cancel {
            continue;
        }
        if y >= rect.y + rect.height.saturating_sub(3) {
            break;
        }
        let focused = state.field == *field;
        let row = Rect {
            x: inner.x,
            y,
            width: inner.width,
            height: 1,
        };
        if focused {
            fill(
                frame,
                row,
                Style::default().fg(theme.foreground).bg(theme.surface_alt),
            );
        }
        let value = setting_value(state, *field);
        put_text(
            frame.buffer_mut(),
            row,
            row.x,
            row.y,
            &format!("{} {}", if focused { "›" } else { " " }, field.label()),
            Style::default()
                .fg(if focused {
                    theme.foreground
                } else {
                    theme.muted
                })
                .bg(if focused {
                    theme.surface_alt
                } else {
                    theme.surface
                }),
        );
        let value_width = display_width(&value) as u16;
        put_text(
            frame.buffer_mut(),
            row,
            row.x + row.width.saturating_sub(value_width + 1),
            row.y,
            &value,
            Style::default()
                .fg(if focused {
                    theme.foreground
                } else {
                    theme.accent
                })
                .bg(if focused {
                    theme.surface_alt
                } else {
                    theme.surface
                }),
        );
        record(hits, row, UiHit::Row(index));
        y += 1;
    }
    if let Some(error) = &state.error {
        error_line(
            frame,
            inner,
            rect.y + rect.height.saturating_sub(4),
            error,
            theme,
        );
    }
    buttons_row(
        frame,
        Rect {
            x: inner.x,
            y: rect.y + rect.height.saturating_sub(2),
            width: inner.width,
            height: 1,
        },
        "Save",
        "Cancel",
        theme,
        hits,
        true,
    );
    None
}

fn plural(value: impl std::fmt::Display, noun: &str) -> String {
    let value = value.to_string();
    if value == "1" {
        format!("{value} {noun}")
    } else {
        format!("{value} {noun}s")
    }
}

fn setting_value(state: &SettingsState, field: SettingField) -> String {
    let config = &state.config;
    match field {
        SettingField::Theme => config.theme.clone(),
        SettingField::Layout => config.layout.label().to_string(),
        SettingField::Mouse => yes_no(config.mouse),
        SettingField::Autosave => yes_no(config.autosave),
        SettingField::AutosaveDelay => format!("{} ms", config.autosave_delay_ms),
        SettingField::BackupRetention => plural(config.backup_retention, "backup"),
        SettingField::HistoryLimit => plural(config.history_limit, "step"),
        SettingField::HorizontalGap => plural(config.horizontal_gap, "cell"),
        SettingField::VerticalGap => plural(config.vertical_gap, "cell"),
        SettingField::NodeWidth => plural(config.node_max_width, "cell"),
        SettingField::Minimap => yes_no(config.show_minimap),
        SettingField::NotesPanel => yes_no(config.description_panel),
        SettingField::ColorMode => config.color_mode.label().to_string(),
        SettingField::Save | SettingField::Cancel => String::new(),
    }
}

// ---------------------------------------------------------------------------
// Help
// ---------------------------------------------------------------------------

fn help_overlay(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &HelpState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let rect = dialog_rect(
        area,
        area.width.saturating_sub(4).clamp(40, 104),
        area.height.saturating_sub(2).clamp(10, 36),
    );
    panel(frame, rect, "Help & shortcuts", theme, true);
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(4),
        height: rect.height.saturating_sub(2),
    };
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let query = state.query.text.trim().to_lowercase();
    let all = help::entries(app);
    let filtered: Vec<&help::HelpEntry> = all
        .iter()
        .filter(|entry| {
            query.is_empty()
                || entry.key.to_lowercase().contains(&query)
                || entry.description.to_lowercase().contains(&query)
                || entry.scope.to_lowercase().contains(&query)
        })
        .collect();
    let search_label = "Search: ";
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        inner.y,
        search_label,
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    let search_area = Rect {
        x: inner.x + display_width(search_label) as u16,
        y: inner.y,
        width: inner
            .width
            .saturating_sub(display_width(search_label) as u16),
        height: 1,
    };
    let cursor = single_line_input(
        frame,
        search_area,
        &state.query,
        state.focus == HelpFocus::Search,
        theme,
        "type to filter shortcuts and actions",
    );
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        inner.y + 1,
        &format!(
            "{} result(s) · {} shortcuts configured{}",
            filtered.len(),
            app.keymaps.editor.bindings.len(),
            if app.keymaps.warnings.is_empty() {
                String::new()
            } else {
                format!(" · {} config warning(s)", app.keymaps.warnings.len())
            }
        ),
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    let list_top = inner.y + 3;
    let list_height = inner.height.saturating_sub(6);
    if list_height == 0 {
        return cursor;
    }
    let selected = state.selected.min(filtered.len().saturating_sub(1));
    let mut start = state.scroll.min(filtered.len().saturating_sub(1));
    if selected < start {
        start = selected;
    }
    if selected >= start + list_height as usize {
        start = selected + 1 - list_height as usize;
    }
    for (offset, entry) in filtered
        .iter()
        .enumerate()
        .skip(start)
        .take(list_height as usize)
    {
        let row = Rect {
            x: inner.x,
            y: list_top + (offset - start) as u16,
            width: inner.width,
            height: 1,
        };
        let is_selected = offset == selected;
        let key_width = (inner.width / 3).clamp(12, 24);
        if is_selected {
            fill(
                frame,
                row,
                Style::default()
                    .fg(theme.on_selection)
                    .bg(theme.selection_bg),
            );
        }
        put_text(
            frame.buffer_mut(),
            row,
            row.x,
            row.y,
            &truncate_to_width(&entry.key, key_width as usize, true),
            Style::default()
                .fg(if is_selected {
                    theme.on_selection
                } else {
                    theme.accent
                })
                .bg(if is_selected {
                    theme.selection_bg
                } else {
                    theme.surface
                })
                .add_modifier(Modifier::BOLD),
        );
        let scope_width = 8u16;
        put_text(
            frame.buffer_mut(),
            row,
            row.x + key_width + 1,
            row.y,
            &truncate_to_width(
                &entry.description,
                row.width.saturating_sub(key_width + scope_width + 2) as usize,
                true,
            ),
            Style::default()
                .fg(if is_selected {
                    theme.on_selection
                } else {
                    theme.foreground
                })
                .bg(if is_selected {
                    theme.selection_bg
                } else {
                    theme.surface
                }),
        );
        put_text(
            frame.buffer_mut(),
            row,
            row.x + row.width.saturating_sub(scope_width),
            row.y,
            &truncate_to_width(entry.scope, scope_width as usize, true),
            Style::default()
                .fg(if is_selected {
                    theme.on_selection
                } else {
                    theme.muted
                })
                .bg(if is_selected {
                    theme.selection_bg
                } else {
                    theme.surface
                }),
        );
        record(hits, row, UiHit::Row(offset));
    }
    if filtered.is_empty() {
        put_text(
            frame.buffer_mut(),
            inner,
            inner.x,
            list_top,
            "No shortcuts match this filter.",
            Style::default().fg(theme.muted).bg(theme.surface),
        );
    }
    let footer = "Type to filter · Tab list · ↑↓ select · Esc close";
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        rect.y + rect.height.saturating_sub(2),
        &truncate_to_width(footer, inner.width as usize, true),
        Style::default().fg(theme.muted).bg(theme.surface),
    );
    cursor
}

// ---------------------------------------------------------------------------
// Context menu
// ---------------------------------------------------------------------------

fn context_menu(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &ContextMenuState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let width = state
        .items
        .iter()
        .map(|item| display_width(&item.label) + display_width(&item.hint) + 8)
        .max()
        .unwrap_or(24)
        .clamp(24, 64) as u16;
    let height = (state.items.len() as u16 + 2).min(area.height.saturating_sub(2));
    let (mut x, mut y) = state.position;
    if x == 0 && y == 0 {
        x = area.x + 4;
        y = area.y + 3;
    }
    if x + width > area.x + area.width {
        x = (area.x + area.width).saturating_sub(width + 1);
    }
    if y + height > area.y + area.height {
        y = (area.y + area.height).saturating_sub(height + 1);
    }
    let rect = Rect {
        x: x.max(area.x),
        y: y.max(area.y),
        width,
        height,
    };
    panel(frame, rect, "Actions", theme, true);
    let inner = Rect {
        x: rect.x + 1,
        y: rect.y + 1,
        width: rect.width.saturating_sub(2),
        height: rect.height.saturating_sub(2),
    };
    for (index, item) in state.items.iter().enumerate() {
        if index as u16 >= inner.height {
            break;
        }
        let row = Rect {
            x: inner.x,
            y: inner.y + index as u16,
            width: inner.width,
            height: 1,
        };
        let selected = index == state.selected;
        let bg = if selected {
            theme.selection_bg
        } else {
            theme.surface
        };
        let fg = if !item.enabled {
            theme.muted
        } else if selected {
            theme.on_selection
        } else {
            theme.foreground
        };
        fill(frame, row, Style::default().fg(fg).bg(bg));
        put_text(
            frame.buffer_mut(),
            row,
            row.x + 1,
            row.y,
            &truncate_to_width(&item.label, row.width.saturating_sub(14) as usize, true),
            Style::default().fg(fg).bg(bg),
        );
        if !item.hint.is_empty() {
            let key_width = display_width(&item.hint) as u16;
            put_text(
                frame.buffer_mut(),
                row,
                row.x + row.width.saturating_sub(key_width + 1),
                row.y,
                &item.hint,
                Style::default()
                    .fg(if selected {
                        theme.on_selection
                    } else {
                        theme.accent
                    })
                    .bg(bg),
            );
        }
        record(hits, row, UiHit::Row(index));
    }
    None
}

// ---------------------------------------------------------------------------
// Move mode
// ---------------------------------------------------------------------------

fn move_overlay(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    state: &MoveState,
    hits: &mut Vec<(Rect, UiHit)>,
) -> Option<(u16, u16)> {
    let theme = &app.ui_theme;
    let width = area.width.saturating_sub(4).clamp(30, 76);
    let height = 5;
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height + 5);
    let rect = Rect {
        x,
        y,
        width,
        height,
    };
    panel(frame, rect, "Move node", theme, true);
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(4),
        height: rect.height.saturating_sub(2),
    };
    let source = app
        .editor
        .as_ref()
        .and_then(|editor| editor.map.get(state.node))
        .map(|node| node.title.clone())
        .unwrap_or_else(|| "node".to_string());
    let destination = app
        .editor
        .as_ref()
        .and_then(|editor| editor.map.get(state.destination))
        .map(|node| node.title.clone())
        .unwrap_or_else(|| "target".to_string());
    put_text(
        frame.buffer_mut(),
        inner,
        inner.x,
        inner.y,
        &truncate_to_width(
            &format!(
                "'{}' → '{}' · arrows change target · click a node",
                truncate_to_width(&source, 22, true),
                truncate_to_width(&destination, 22, true)
            ),
            inner.width as usize,
            true,
        ),
        Style::default().fg(theme.foreground).bg(theme.surface),
    );
    let y = rect.y + rect.height.saturating_sub(2);
    let start = inner.x + inner.width.saturating_sub(20) / 2;
    let ok = button(
        frame,
        Rect {
            x: start,
            y,
            width: 9,
            height: 1,
        },
        "Move",
        theme,
        true,
    );
    record(hits, ok, UiHit::Button(Button::Confirm));
    let cancel = button(
        frame,
        Rect {
            x: start + 11,
            y,
            width: 9,
            height: 1,
        },
        "Cancel",
        theme,
        false,
    );
    record(hits, cancel, UiHit::Button(Button::Cancel));
    None
}

// Keep these imports available for future, format-agnostic export helpers.
#[allow(dead_code)]
fn _paths(path: PathBuf) -> (PathBuf, Rgb, NodeColor) {
    let _ = panel_style;
    let _ = label;
    let _ = centered;
    let _ = Color::Reset;
    (path, Rgb::new(0, 0, 0), NodeColor::Named(NamedColor::Cyan))
}
