//! Home screen: a searchable, sortable list of independent mind maps.

use crate::app::App;
use crate::input::Action;
use crate::storage::MapEntry;
use crate::text::{display_width, truncate_to_width};
use crate::ui::widgets::{fill, put_text, record, UiHit};
use chrono::{DateTime, Local, Utc};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::Frame;

#[derive(Debug, Clone, Copy)]
pub struct HomeLayout {
    pub header: Rect,
    pub toolbar: Rect,
    pub columns: Rect,
    pub list: Rect,
    pub status: Rect,
    pub footer: Rect,
}

impl HomeLayout {
    pub fn new(area: Rect) -> Self {
        if area.height < 6 || area.width < 20 {
            return Self {
                header: area,
                toolbar: Rect::default(),
                columns: Rect::default(),
                list: Rect::default(),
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
        let columns = Rect {
            x: area.x,
            y: area.y + 4,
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
        let list_y = columns.y + 1;
        let list_height = status.y.saturating_sub(list_y);
        Self {
            header,
            toolbar,
            columns,
            list: Rect {
                x: area.x,
                y: list_y,
                width: area.width,
                height: list_height,
            },
            status,
            footer,
        }
    }
}

fn format_date(value: DateTime<Utc>) -> String {
    value
        .with_timezone(&Local)
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

fn toolbar_actions(app: &App) -> Vec<(Action, &'static str, String)> {
    let keymap = &app.keymaps.home;
    vec![
        (Action::NewMap, "New", keymap.label_for(Action::NewMap)),
        (Action::Open, "Open", keymap.label_for(Action::Open)),
        (
            Action::RenameMap,
            "Rename",
            keymap.label_for(Action::RenameMap),
        ),
        (
            Action::EditMapDescription,
            "Notes",
            keymap.label_for(Action::EditMapDescription),
        ),
        (
            Action::Duplicate,
            "Duplicate",
            keymap.label_for(Action::Duplicate),
        ),
        (Action::Color, "Color", keymap.label_for(Action::Color)),
        (Action::Export, "Export", keymap.label_for(Action::Export)),
        (Action::Import, "Import", keymap.label_for(Action::Import)),
        (Action::Delete, "Delete", keymap.label_for(Action::Delete)),
        (Action::Sort, "Sort", keymap.label_for(Action::Sort)),
        (
            Action::Settings,
            "Settings",
            keymap.label_for(Action::Settings),
        ),
        (Action::Help, "Help", keymap.label_for(Action::Help)),
        (Action::QuitApp, "Quit", keymap.label_for(Action::QuitApp)),
    ]
}

fn draw_header(app: &App, frame: &mut Frame, area: Rect) {
    let theme = &app.ui_theme;
    let title = "◆ mindmap";
    put_text(
        frame.buffer_mut(),
        area,
        area.x + 1,
        area.y,
        title,
        Style::default()
            .fg(theme.accent)
            .bg(theme.background)
            .add_modifier(Modifier::BOLD),
    );
    let subtitle = "  spatial mind maps for the terminal";
    put_text(
        frame.buffer_mut(),
        area,
        area.x + 11,
        area.y,
        subtitle,
        Style::default().fg(theme.muted).bg(theme.background),
    );
    let count = format!(
        "{} map{}",
        app.home.order.len(),
        if app.home.order.len() == 1 { "" } else { "s" }
    );
    let x = area.x + area.width.saturating_sub(display_width(&count) as u16 + 2);
    put_text(
        frame.buffer_mut(),
        area,
        x,
        area.y,
        &count,
        Style::default().fg(theme.foreground).bg(theme.background),
    );
    let filter = if app.home.query.trim().is_empty() {
        format!("All maps · sorted by {}", app.home.sort.label())
    } else {
        format!(
            "Filter: {} · {} match{}",
            truncate_to_width(&app.home.query, 40, true),
            app.home.order.len(),
            if app.home.order.len() == 1 { "" } else { "es" }
        )
    };
    put_text(
        frame.buffer_mut(),
        area,
        area.x + 1,
        area.y + 1,
        &truncate_to_width(&filter, area.width.saturating_sub(2) as usize, true),
        Style::default()
            .fg(if app.home.query.is_empty() {
                theme.muted
            } else {
                theme.selection
            })
            .bg(theme.background),
    );
}

fn draw_toolbar(app: &App, frame: &mut Frame, area: Rect, hits: &mut Vec<(Rect, UiHit)>) {
    let theme = &app.ui_theme;
    fill(
        frame,
        area,
        Style::default().fg(theme.foreground).bg(theme.surface),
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
        let style = if matches!(action, Action::NewMap | Action::Open) {
            Style::default()
                .fg(theme.on_selection)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.foreground).bg(theme.surface_alt)
        };
        frame.render_widget(ratatui::widgets::Paragraph::new(text).style(style), rect);
        record(hits, rect, UiHit::Action(action));
        x += width + 1;
    }
}

#[derive(Debug, Clone, Copy)]
struct Columns {
    marker: u16,
    name: u16,
    nodes: u16,
    updated: u16,
    created: u16,
    description: u16,
}

impl Columns {
    fn for_width(width: u16) -> Self {
        let marker = 2;
        let description = 2;
        let nodes = if width >= 70 { 8 } else { 0 };
        let updated = if width >= 52 { 17 } else { 0 };
        let created = if width >= 100 { 17 } else { 0 };
        let fixed = marker + description + nodes + updated + created;
        let name = width.saturating_sub(fixed + 3).max(12);
        Self {
            marker,
            name,
            nodes,
            updated,
            created,
            description,
        }
    }
}

fn draw_columns(app: &App, frame: &mut Frame, area: Rect) {
    let theme = &app.ui_theme;
    let cols = Columns::for_width(area.width);
    fill(
        frame,
        area,
        Style::default()
            .fg(theme.muted)
            .bg(theme.background)
            .add_modifier(Modifier::BOLD),
    );
    let buf = frame.buffer_mut();
    let mut x = area.x + 1;
    put_text(
        buf,
        area,
        x,
        area.y,
        "#",
        Style::default().fg(theme.muted).bg(theme.background),
    );
    x += cols.marker;
    put_text(
        buf,
        area,
        x,
        area.y,
        "NAME",
        Style::default().fg(theme.muted).bg(theme.background),
    );
    x += cols.name;
    if cols.nodes > 0 {
        let label = "NODES";
        put_text(
            buf,
            area,
            x + cols.nodes.saturating_sub(label.len() as u16 + 1),
            area.y,
            label,
            Style::default().fg(theme.muted).bg(theme.background),
        );
        x += cols.nodes;
    }
    if cols.updated > 0 {
        put_text(
            buf,
            area,
            x,
            area.y,
            "MODIFIED",
            Style::default().fg(theme.muted).bg(theme.background),
        );
        x += cols.updated;
    }
    if cols.created > 0 {
        put_text(
            buf,
            area,
            x,
            area.y,
            "CREATED",
            Style::default().fg(theme.muted).bg(theme.background),
        );
    }
}

fn draw_row(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    position: usize,
    entry: &MapEntry,
    hits: &mut Vec<(Rect, UiHit)>,
) {
    let theme = &app.ui_theme;
    let selected = position == app.home.selected;
    let cols = Columns::for_width(area.width);
    let bg = if selected {
        theme.selection_bg
    } else if position % 2 == 0 {
        theme.background
    } else {
        theme.surface
    };
    let fg = if selected {
        theme.on_selection
    } else {
        theme.foreground
    };
    fill(frame, area, Style::default().fg(fg).bg(bg));
    let buf = frame.buffer_mut();
    let base = Style::default().fg(fg).bg(bg);
    let mut x = area.x + 1;
    let marker = if selected { "›" } else { " " };
    put_text(
        buf,
        area,
        x,
        area.y,
        marker,
        Style::default()
            .fg(if selected {
                theme.selection
            } else {
                theme.muted
            })
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    );
    x += cols.marker;
    match entry {
        MapEntry::Valid(summary) => {
            let swatch = theme.node_color(summary.color);
            put_text(
                buf,
                area,
                x,
                area.y,
                "■",
                Style::default().fg(swatch).bg(bg),
            );
            let name_x = x + 2;
            let name_width = cols.name.saturating_sub(2);
            let name = truncate_to_width(&summary.name, usize::from(name_width), true);
            put_text(
                buf,
                area,
                name_x,
                area.y,
                &name,
                base.add_modifier(if selected {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            );
            if let Some(description) = summary
                .description
                .as_deref()
                .filter(|description| !description.trim().is_empty())
            {
                let used = display_width(&name);
                let available = usize::from(name_width).saturating_sub(used + 2);
                if available > 8 {
                    let note = format!("  {}", truncate_to_width(description, available, true));
                    put_text(
                        buf,
                        area,
                        name_x + used as u16,
                        area.y,
                        &note,
                        Style::default()
                            .fg(if selected { fg } else { theme.muted })
                            .bg(bg),
                    );
                }
            }
            x += cols.name;
            if cols.nodes > 0 {
                let label = format!("{}", summary.node_count);
                put_text(
                    buf,
                    area,
                    x + cols.nodes.saturating_sub(label.len() as u16 + 1),
                    area.y,
                    &label,
                    Style::default()
                        .fg(if selected { fg } else { theme.accent })
                        .bg(bg),
                );
                x += cols.nodes;
            }
            if cols.updated > 0 {
                let value = format_date(summary.updated_at);
                put_text(
                    buf,
                    area,
                    x,
                    area.y,
                    &value,
                    Style::default()
                        .fg(if selected { fg } else { theme.muted })
                        .bg(bg),
                );
                x += cols.updated;
            }
            if cols.created > 0 {
                let value = format_date(summary.created_at);
                put_text(
                    buf,
                    area,
                    x,
                    area.y,
                    &value,
                    Style::default()
                        .fg(if selected { fg } else { theme.muted })
                        .bg(bg),
                );
            }
            let indicator = if summary.description.is_some() {
                "✎"
            } else {
                " "
            };
            let ix = area.x + area.width.saturating_sub(cols.description + 1);
            put_text(
                buf,
                area,
                ix,
                area.y,
                indicator,
                Style::default().fg(theme.accent).bg(bg),
            );
        }
        MapEntry::Broken(broken) => {
            put_text(
                buf,
                area,
                x,
                area.y,
                "⚠",
                Style::default()
                    .fg(theme.danger)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            );
            let name = entry.display_name();
            put_text(
                buf,
                area,
                x + 2,
                area.y,
                &truncate_to_width(&name, usize::from(cols.name.saturating_sub(2)), true),
                Style::default().fg(theme.danger).bg(bg),
            );
            if cols.updated > 0 {
                let path = format!(
                    "unreadable · {}",
                    truncate_to_width(
                        &broken.error,
                        usize::from(cols.updated.saturating_sub(12)),
                        true
                    )
                );
                put_text(
                    buf,
                    area,
                    area.x + cols.marker + cols.name + cols.nodes,
                    area.y,
                    &path,
                    Style::default().fg(theme.warning).bg(bg),
                );
            }
        }
    }
    record(hits, area, UiHit::HomeRow(position));
}

fn draw_empty(app: &App, frame: &mut Frame, area: Rect, hits: &mut Vec<(Rect, UiHit)>) {
    let theme = &app.ui_theme;
    let panel = crate::ui::widgets::centered(area, 64, 9);
    crate::ui::widgets::panel(frame, panel, "Start mapping", theme, false);
    let inner = Rect {
        x: panel.x + 2,
        y: panel.y + 1,
        width: panel.width.saturating_sub(4),
        height: panel.height.saturating_sub(2),
    };
    let lines = if app.home.query.trim().is_empty() {
        vec![
            "No mind maps yet.".to_string(),
            String::new(),
            "Press n (or click New) to create your first map.".to_string(),
            "Tab adds a child node, Enter adds a sibling.".to_string(),
        ]
    } else {
        vec![
            format!("No maps match '{}'.", app.home.query.trim()),
            String::new(),
            "Press / to change the filter, or Esc to clear it.".to_string(),
        ]
    };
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
            Style::default()
                .fg(if index == 0 {
                    theme.foreground
                } else {
                    theme.muted
                })
                .bg(theme.surface),
        );
    }
    if app.home.query.trim().is_empty() && panel.height >= 8 && panel.width >= 20 {
        let button = crate::ui::widgets::button(
            frame,
            Rect {
                x: inner.x + (inner.width.saturating_sub(14)) / 2,
                y: panel.y + panel.height.saturating_sub(2),
                width: 14,
                height: 1,
            },
            "Create map",
            theme,
            true,
        );
        record(hits, button, UiHit::Action(Action::NewMap));
    }
}

fn draw_status(app: &App, frame: &mut Frame, area: Rect) {
    let theme = &app.ui_theme;
    fill(
        frame,
        area,
        Style::default().fg(theme.foreground).bg(theme.surface_alt),
    );
    let text = if let Some(error) = &app.home.error {
        format!("Error: {error}")
    } else if let Some(notice) = &app.notice {
        notice.text.clone()
    } else if let Some(entry) = app.home.selected_entry() {
        match entry {
            MapEntry::Valid(summary) => format!(
                "{} · {} nodes · {} · modified {}",
                summary.name,
                summary.node_count,
                summary.layout.label(),
                format_date(summary.updated_at)
            ),
            MapEntry::Broken(broken) => format!("Unreadable: {}", broken.path.display()),
        }
    } else {
        "No selection".to_string()
    };
    let color = if app.home.error.is_some() {
        theme.danger
    } else if let Some(notice) = &app.notice {
        match notice.level {
            crate::app::NoticeLevel::Info => theme.accent,
            crate::app::NoticeLevel::Warning => theme.warning,
            crate::app::NoticeLevel::Error => theme.danger,
        }
    } else {
        theme.muted
    };
    put_text(
        frame.buffer_mut(),
        area,
        area.x + 1,
        area.y,
        &truncate_to_width(&text, area.width.saturating_sub(2) as usize, true),
        Style::default().fg(color).bg(theme.surface_alt),
    );
}

fn draw_footer(app: &App, frame: &mut Frame, area: Rect) {
    let theme = &app.ui_theme;
    let keymap = &app.keymaps.home;
    let hint = format!(
        "{} move · {} open · {} new · {} rename · {} notes · {} duplicate · {} delete · {} search · {} sort · {} import · {} export · {} settings · {} help",
        keymap.label_for(Action::Up),
        keymap.label_for(Action::Open),
        keymap.label_for(Action::NewMap),
        keymap.label_for(Action::RenameMap),
        keymap.label_for(Action::EditMapDescription),
        keymap.label_for(Action::Duplicate),
        keymap.label_for(Action::Delete),
        keymap.label_for(Action::Search),
        keymap.label_for(Action::Sort),
        keymap.label_for(Action::Import),
        keymap.label_for(Action::Export),
        keymap.label_for(Action::Settings),
        keymap.label_for(Action::Help),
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

/// Render the home screen.
pub fn render(app: &App, frame: &mut Frame, area: Rect, hits: &mut Vec<(Rect, UiHit)>) {
    let layout = HomeLayout::new(area);
    let theme = &app.ui_theme;
    fill(
        frame,
        area,
        Style::default().fg(theme.foreground).bg(theme.background),
    );
    if layout.header.width == 0 {
        return;
    }
    // Terminals can be resized very small. Render the header alone instead of
    // trying to fit panels and rows outside the buffer.
    if area.width < 24 || area.height < 8 {
        draw_header(
            app,
            frame,
            Rect {
                height: area.height.min(2),
                ..area
            },
        );
        return;
    }
    draw_header(app, frame, layout.header);
    draw_toolbar(app, frame, layout.toolbar, hits);
    draw_columns(app, frame, layout.columns);
    let mut y = layout.list.y;
    let entries: Vec<&MapEntry> = app.home.visible_entries().collect();
    if entries.is_empty() {
        draw_empty(app, frame, layout.list, hits);
    } else {
        let height = layout.list.height as usize;
        let start = if height == 0 {
            0
        } else if app.home.selected >= height {
            app.home.selected + 1 - height
        } else {
            0
        };
        for (position, entry) in entries.iter().enumerate().skip(start) {
            if y >= layout.list.y + layout.list.height {
                break;
            }
            let row = Rect {
                x: layout.list.x,
                y,
                width: layout.list.width,
                height: 1,
            };
            draw_row(app, frame, row, position, entry, hits);
            y += 1;
        }
        if app.home.order.len() > layout.list.height as usize {
            let indicator = format!("{}/{}", app.home.selected + 1, app.home.order.len());
            put_text(
                frame.buffer_mut(),
                layout.status,
                layout.status.x
                    + layout
                        .status
                        .width
                        .saturating_sub(display_width(&indicator) as u16 + 1),
                layout.status.y,
                &indicator,
                Style::default().fg(theme.muted).bg(theme.surface_alt),
            );
        }
    }
    draw_status(app, frame, layout.status);
    draw_footer(app, frame, layout.footer);
}
