//! Terminal rendering.
//!
//! Rendering is read-only with respect to the domain model. Interactive
//! elements record [`widgets::UiHit`] rectangles so the application can route
//! mouse events without duplicating layout calculations.

pub mod canvas;
pub mod dialogs;
pub mod editor;
pub mod help;
pub mod home;
pub mod widgets;

use crate::app::{App, Mode, Screen};
use ratatui::Frame;

/// Render the whole application and return the text cursor position, if any.
pub fn render(app: &mut App, frame: &mut Frame) -> Option<(u16, u16)> {
    let area = frame.area();
    app.last_area = area;
    // Some terminal multiplexers and redirected pseudo-terminals report a
    // zero-sized window. Writing any cell would panic inside Ratatui, so wait
    // for the next resize event instead.
    if area.width == 0 || area.height == 0 {
        app.ui_hits.clear();
        return None;
    }
    // The canvas size affects layout caching, so make it current before the
    // application recomputes the spatial layout.
    if app.screen == Screen::Editor {
        if let Some(editor) = &app.editor {
            let layout = editor::EditorLayout::new(area, editor.description_panel);
            if let Some(editor) = app.editor.as_mut() {
                editor
                    .viewport
                    .set_size(layout.canvas.width, layout.canvas.height);
            }
        }
    }
    app.prepare_render();

    let mut hits = Vec::new();
    let mut cursor = None;
    let mut editor_areas = None;
    match app.screen {
        Screen::Home => {
            home::render(app, frame, area, &mut hits);
        }
        Screen::Editor => {
            if let Some(editor) = &app.editor {
                let layout = editor::EditorLayout::new(area, editor.description_panel);
                cursor = editor::render(app, frame, &layout, &mut hits);
                editor_areas = Some((
                    layout.canvas,
                    layout.description.unwrap_or_default(),
                    canvas::minimap_rect(layout.canvas, editor.show_minimap).unwrap_or_default(),
                ));
            }
        }
    }

    let dialog_cursor = dialogs::render(app, frame, area, &mut hits);
    if dialog_cursor.is_some() {
        cursor = dialog_cursor;
    }
    app.ui_hits = hits;

    if let (Some(editor), Some((canvas, description, minimap))) =
        (app.editor.as_mut(), editor_areas)
    {
        editor.canvas_area = canvas;
        editor.description_area = description;
        editor.minimap_area = minimap;
    }

    if matches!(app.mode, Mode::Normal) {
        cursor
    } else {
        dialog_cursor.or(cursor)
    }
}
