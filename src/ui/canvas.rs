//! Terminal canvas: spatial node drawing, connections, hit regions and minimap.

use crate::app::{App, EditorState, Mode};
use crate::domain::{MindMap, NodeColor};
use crate::layout::{
    CellRect, LayoutNode, MeasureContext, MeasuredNode, NodeIndicator, NodeSizer, Viewport,
};
use crate::text::{display_width, truncate_to_width, wrap_text};
use crate::themes::UiTheme;
use crate::ui::widgets::{put_text, put_text_at, record, UiHit};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::Frame;
use std::borrow::Cow;
use std::collections::HashSet;
use uuid::Uuid;

/// Base node measurement before viewport scaling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetailLevel {
    Compact,
    #[default]
    Normal,
    Detailed,
}

impl DetailLevel {
    pub fn increase(self) -> Self {
        match self {
            DetailLevel::Compact => DetailLevel::Normal,
            DetailLevel::Normal => DetailLevel::Detailed,
            DetailLevel::Detailed => DetailLevel::Detailed,
        }
    }

    pub fn decrease(self) -> Self {
        match self {
            DetailLevel::Compact => DetailLevel::Compact,
            DetailLevel::Normal => DetailLevel::Compact,
            DetailLevel::Detailed => DetailLevel::Normal,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DetailLevel::Compact => "compact",
            DetailLevel::Normal => "normal",
            DetailLevel::Detailed => "detailed",
        }
    }
}

/// Cell-based node measurement shared by the layout engine and renderer.
#[derive(Debug, Clone)]
pub struct TerminalSizer {
    max_width: u32,
    horizontal_gap: u32,
    vertical_gap: u32,
    compact: bool,
}

impl TerminalSizer {
    pub fn from_config(config: &crate::config::Config, detail: DetailLevel) -> Self {
        let (max_width, horizontal_gap, vertical_gap) = match detail {
            DetailLevel::Compact => (
                config.node_max_width.clamp(10, 24),
                config.horizontal_gap.saturating_sub(2).max(2),
                config.vertical_gap,
            ),
            DetailLevel::Normal => (
                config.node_max_width.max(12),
                config.horizontal_gap,
                config.vertical_gap,
            ),
            DetailLevel::Detailed => (
                config.node_max_width.saturating_add(12).clamp(16, 80),
                config.horizontal_gap.saturating_add(2).min(30),
                config.vertical_gap.saturating_add(1).min(8),
            ),
        };
        Self {
            max_width,
            horizontal_gap,
            vertical_gap,
            compact: detail == DetailLevel::Compact,
        }
    }

    fn title_limit(&self) -> u32 {
        self.max_width.saturating_sub(4).max(4)
    }
}

impl NodeSizer for TerminalSizer {
    fn measure(&self, node: &crate::domain::Node, context: MeasureContext) -> MeasuredNode {
        let inner = usize::try_from(self.title_limit()).unwrap_or(4);
        let max_lines = if self.compact { 1 } else { 4 };
        let mut title_lines = wrap_text(&node.title, inner, max_lines);
        if title_lines.is_empty() {
            title_lines.push(String::new());
        }
        let text_width = title_lines
            .iter()
            .map(|line| display_width(line))
            .max()
            .unwrap_or(1);
        let fold_width = node
            .fold_label(context.hidden_count)
            .map(|label| display_width(&label))
            .unwrap_or(0);
        let meta_width = fold_width + usize::from(node.has_description()) * 2 + 1;
        let width = (text_width + 4)
            .max(meta_width + 4)
            .max(10)
            .min(usize::try_from(self.max_width).unwrap_or(34));
        let height = title_lines.len() + 3;
        MeasuredNode {
            width: width as u32,
            height: height as u32,
            title_lines,
        }
    }

    fn horizontal_gap(&self) -> u32 {
        self.horizontal_gap
    }

    fn vertical_gap(&self) -> u32 {
        self.vertical_gap
    }

    fn margin(&self) -> u32 {
        2
    }
}

/// A resolved palette for one node.
struct NodePalette {
    border: Color,
    text: Color,
    fill: Color,
    swatch: Color,
    connection: Color,
}

fn branch_index(map: &MindMap, id: Uuid) -> usize {
    let top = map.top_level_ancestor(id);
    map.children(map.root_id)
        .ok()
        .and_then(|children| children.iter().position(|child| *child == top))
        .unwrap_or(0)
}

fn node_palette(
    map: &MindMap,
    theme: &UiTheme,
    node: &LayoutNode,
    selected: bool,
    has_hit: bool,
) -> NodePalette {
    let Some(source) = map.get(node.id) else {
        return NodePalette {
            border: theme.border,
            text: theme.foreground,
            fill: theme.surface,
            swatch: theme.accent,
            connection: theme.connection,
        };
    };
    let branch = branch_index(map, node.id);
    let branch_color = theme.branch_color(branch);
    let is_root = node.id == map.root_id;
    let explicit_fg = source.style.foreground;
    let inherited = map.effective_foreground(node.id);
    let text = inherited
        .map(|color| theme.node_color(color))
        .unwrap_or(if is_root { theme.root } else { branch_color });
    let connection = map
        .effective_connection_color(node.id)
        .map(|color| theme.node_color(color))
        .unwrap_or_else(|| {
            if source.style.foreground.is_some() || inherited.is_some() {
                text
            } else if is_root {
                theme.connection
            } else {
                branch_color
            }
        });
    let explicit_border = source.style.border.map(|color| theme.node_color(color));
    let border = if selected {
        theme.focus_colors().0
    } else if has_hit {
        theme.warning
    } else {
        explicit_border.unwrap_or(if is_root { theme.root } else { branch_color })
    };
    let fill = source
        .style
        .background
        .map(|color| theme.node_color(color))
        .unwrap_or_else(|| {
            if is_root {
                theme.surface_alt
            } else {
                theme.surface
            }
        });
    let swatch = explicit_fg
        .or(inherited)
        .map(|color| theme.node_color(color))
        .unwrap_or(if is_root { theme.root } else { branch_color });
    NodePalette {
        border,
        text,
        fill,
        swatch,
        connection,
    }
}

fn box_chars(double: bool) -> (char, char, char, char, char, char) {
    if double {
        ('╔', '╗', '╚', '╝', '═', '║')
    } else {
        ('╭', '╮', '╰', '╯', '─', '│')
    }
}

/// Draw one node box, clipped to the canvas.
fn draw_node(
    buf: &mut Buffer,
    canvas: Rect,
    viewport: &Viewport,
    theme: &UiTheme,
    node: &LayoutNode,
    palette: &NodePalette,
    selected: bool,
) {
    if !viewport.content_rect().intersects(&node.rect) {
        return;
    }
    let screen_x = node.rect.x - viewport.x + i32::from(canvas.x);
    let screen_y = node.rect.y - viewport.y + i32::from(canvas.y);
    let w = node.rect.w as i32;
    let h = node.rect.h as i32;
    if w <= 0 || h <= 0 {
        return;
    }
    let left = screen_x.max(i32::from(canvas.x));
    let right = (screen_x + w).min(i32::from(canvas.x + canvas.width));
    let top = screen_y.max(i32::from(canvas.y));
    let bottom = (screen_y + h).min(i32::from(canvas.y + canvas.height));
    if left >= right || top >= bottom {
        return;
    }

    let fill_style = Style::default().fg(palette.text).bg(palette.fill);
    for y in top..bottom {
        for x in left..right {
            if let Some(cell) = buf.cell_mut((x as u16, y as u16)) {
                cell.set_symbol(" ").set_style(fill_style);
            }
        }
    }

    let (tl, tr, bl, br, hz, vt) = box_chars(node.depth == 0);
    let mut border_style = Style::default().fg(palette.border).bg(palette.fill);
    if selected {
        border_style = border_style
            .bg(theme.focus_colors().1)
            .add_modifier(Modifier::BOLD);
    }
    let mut set = |x: i32, y: i32, ch: char| {
        if x >= left && x < right && y >= top && y < bottom {
            if let Some(cell) = buf.cell_mut((x as u16, y as u16)) {
                cell.set_symbol(&ch.to_string()).set_style(border_style);
            }
        }
    };
    for x in left..right {
        if top == screen_y {
            set(x, top, hz);
        }
        if bottom - 1 == screen_y + h - 1 {
            set(x, bottom - 1, hz);
        }
    }
    for y in top..bottom {
        if left == screen_x {
            set(left, y, vt);
        }
        if right - 1 == screen_x + w - 1 {
            set(right - 1, y, vt);
        }
    }
    if top == screen_y && left == screen_x {
        set(screen_x, screen_y, tl);
    }
    if top == screen_y && right - 1 == screen_x + w - 1 {
        set(right - 1, screen_y, tr);
    }
    if bottom - 1 == screen_y + h - 1 && left == screen_x {
        set(screen_x, bottom - 1, bl);
    }
    if bottom - 1 == screen_y + h - 1 && right - 1 == screen_x + w - 1 {
        set(right - 1, bottom - 1, br);
    }

    // The title gutter is part of every box, so moving focus never shifts layout.
    if selected {
        let x = screen_x + 1;
        let y = screen_y + 1;
        if x >= left && x < right && y >= top && y < bottom {
            let (ink, background) = theme.focus_colors();
            buf[(x as u16, y as u16)].set_symbol("▶").set_style(
                Style::default()
                    .fg(ink)
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
            );
        }
    }

    let inner_left = screen_x + 2;
    let inner_width = (w - 4).max(1) as usize;
    let title_style = Style::default()
        .fg(palette.text)
        .bg(palette.fill)
        .add_modifier(if selected || node.depth == 0 {
            Modifier::BOLD
        } else {
            Modifier::empty()
        });
    for (index, line) in node.title_lines.iter().enumerate() {
        let y = screen_y + 1 + index as i32;
        if y < top || y >= bottom {
            continue;
        }
        let clipped = truncate_to_width(line, inner_width, true);
        put_text_at(buf, canvas, inner_left, y as u16, &clipped, title_style);
    }

    let regions = node.regions();
    let draw_indicator = |buf: &mut Buffer, rect: CellRect, text: &str, style: Style| {
        let x = rect.x - viewport.x + i32::from(canvas.x);
        let y = rect.y - viewport.y + i32::from(canvas.y);
        if y >= i32::from(canvas.y)
            && y < i32::from(canvas.y + canvas.height)
            && x >= i32::from(canvas.x)
            && x < i32::from(canvas.x + canvas.width)
        {
            put_text(buf, canvas, x as u16, y as u16, text, style);
        }
    };
    if let Some(fold) = regions.fold {
        let text = node.fold_text.clone().unwrap_or_default();
        let style = Style::default()
            .fg(if node.collapsed {
                theme.warning
            } else {
                palette.text
            })
            .bg(palette.fill);
        draw_indicator(buf, fold, &text, style);
    }
    if let Some(desc) = regions.desc {
        draw_indicator(
            buf,
            desc,
            "✎",
            Style::default().fg(palette.text).bg(palette.fill),
        );
    }
    if let Some(color) = regions.color {
        draw_indicator(
            buf,
            color,
            "■",
            Style::default().fg(palette.swatch).bg(palette.fill),
        );
    }
}

fn line_char(mask: u8) -> char {
    const UP: u8 = 1;
    const DOWN: u8 = 2;
    const LEFT: u8 = 4;
    const RIGHT: u8 = 8;
    match mask {
        m if m == RIGHT | LEFT => '─',
        m if m == DOWN | UP => '│',
        m if m == DOWN | RIGHT => '┌',
        m if m == DOWN | LEFT => '┐',
        m if m == UP | RIGHT => '└',
        m if m == UP | LEFT => '┘',
        m if m == LEFT | RIGHT | DOWN => '┬',
        m if m == LEFT | RIGHT | UP => '┴',
        m if m == DOWN | UP | RIGHT => '├',
        m if m == DOWN | UP | LEFT => '┤',
        m if m == LEFT | RIGHT | DOWN | UP => '┼',
        LEFT | RIGHT => '─',
        UP | DOWN => '│',
        0 => '·',
        _ => '─',
    }
}

/// Draw a polyline connection with proper corner glyphs.
fn draw_connection(
    buf: &mut Buffer,
    canvas: Rect,
    viewport: &Viewport,
    points: &[(i32, i32)],
    style: Style,
) {
    if points.len() < 2 {
        return;
    }
    let mut plot = |x: i32, y: i32, mask: u8| {
        let Some((sx, sy)) = viewport.scaled_to_screen(x, y) else {
            return;
        };
        let px = canvas.x + sx;
        let py = canvas.y + sy;
        if px < canvas.x
            || py < canvas.y
            || px >= canvas.x + canvas.width
            || py >= canvas.y + canvas.height
        {
            return;
        }
        if let Some(cell) = buf.cell_mut((px, py)) {
            cell.set_symbol(&line_char(mask).to_string())
                .set_style(style);
        }
    };
    let projected;
    let points = if viewport.scale() == 1.0 {
        points
    } else {
        projected = points
            .iter()
            .map(|&(x, y)| viewport.project(x, y))
            .collect::<Vec<_>>();
        &projected
    };
    for pair in points.windows(2) {
        let (x1, y1) = pair[0];
        let (x2, y2) = pair[1];
        if y1 == y2 {
            let step = if x2 >= x1 { 1 } else { -1 };
            let mut x = x1;
            while x != x2 {
                plot(x, y1, 4 | 8);
                x += step;
            }
            plot(x2, y2, 4 | 8);
        } else if x1 == x2 {
            let step = if y2 >= y1 { 1 } else { -1 };
            let mut y = y1;
            while y != y2 {
                plot(x1, y, 1 | 2);
                y += step;
            }
            plot(x2, y2, 1 | 2);
        } else {
            plot(x1, y1, 0);
            plot(x2, y2, 0);
        }
    }
    // Redraw vertices with joined masks so elbows and T-junctions look right.
    for (index, point) in points.iter().enumerate() {
        let prev = if index > 0 {
            Some(points[index - 1])
        } else {
            None
        };
        let next = points.get(index + 1).copied();
        let mut mask = 0u8;
        if let Some(prev) = prev {
            if prev.0 < point.0 {
                mask |= 4;
            } else if prev.0 > point.0 {
                mask |= 8;
            }
            if prev.1 < point.1 {
                mask |= 1;
            } else if prev.1 > point.1 {
                mask |= 2;
            }
        }
        if let Some(next) = next {
            if next.0 < point.0 {
                mask |= 4;
            } else if next.0 > point.0 {
                mask |= 8;
            }
            if next.1 < point.1 {
                mask |= 1;
            } else if next.1 > point.1 {
                mask |= 2;
            }
        }
        if mask != 0 {
            plot(point.0, point.1, mask);
        }
    }
}

fn node_color_for(theme: &UiTheme, map: &MindMap, id: Uuid, fallback: Option<NodeColor>) -> Color {
    fallback
        .or_else(|| map.effective_foreground(id))
        .map(|color| theme.node_color(color))
        .unwrap_or_else(|| theme.branch_color(branch_index(map, id)))
}

fn draw_minimap(
    app: &App,
    editor: &EditorState,
    frame: &mut Frame,
    canvas: Rect,
    area: Rect,
    hits: &mut Vec<(Rect, UiHit)>,
) {
    let theme = &app.ui_theme;
    if editor.layout.bounds.w == 0 || editor.layout.bounds.h == 0 {
        return;
    }
    let bounds = editor.viewport.project_rect(&editor.layout.bounds);
    frame.render_widget(
        ratatui::widgets::Block::default()
            .borders(ratatui::widgets::Borders::ALL)
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(Style::default().fg(theme.border))
            .style(Style::default().bg(theme.surface))
            .title(" Map "),
        area,
    );
    let inner = Rect {
        x: area.x.saturating_add(1),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let buf = frame.buffer_mut();
    let scale_x = f32::from(inner.width) / bounds.w.max(1) as f32;
    let scale_y = f32::from(inner.height) / bounds.h.max(1) as f32;
    let map_point = |x: i32, y: i32| -> (u16, u16) {
        let px = (x - bounds.x) as f32 * scale_x;
        let py = (y - bounds.y) as f32 * scale_y;
        (
            inner.x + (px as u16).min(inner.width.saturating_sub(1)),
            inner.y + (py as u16).min(inner.height.saturating_sub(1)),
        )
    };
    for id in &editor.layout.order {
        let Some(node) = editor.layout.get(*id) else {
            continue;
        };
        let (cx, cy) = editor
            .viewport
            .project(node.rect.center_x(), node.rect.center_y());
        let (x, y) = map_point(cx, cy);
        let selected = *id == editor.selected;
        let color = node_color_for(theme, &editor.map, *id, None);
        let style = Style::default()
            .fg(if selected {
                theme.focus_colors().0
            } else {
                color
            })
            .add_modifier(if selected {
                Modifier::BOLD
            } else {
                Modifier::empty()
            });
        let symbol = if selected { "◆" } else { "•" };
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_symbol(symbol).set_style(style);
        }
    }
    // Viewport outline.
    if let Some(view) = editor.viewport.content_rect().intersection(&bounds) {
        let (x1, y1) = map_point(view.x, view.y);
        let (x2, y2) = map_point(view.right(), view.bottom());
        let style = Style::default().fg(theme.muted);
        for x in x1..=x2 {
            for y in [y1, y2] {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    if cell.symbol() == " " {
                        cell.set_symbol("·").set_style(style);
                    }
                }
            }
        }
    }
    let _ = canvas;
    let _ = editor.minimap_area;
    record(hits, inner, UiHit::Minimap);
}

/// Render the canvas. Returns the rectangle used for the minimap, if any.
pub fn render(
    app: &App,
    editor: &EditorState,
    frame: &mut Frame,
    canvas: Rect,
    minimap: Option<Rect>,
    hits: &mut Vec<(Rect, UiHit)>,
) {
    let theme = &app.ui_theme;
    frame.render_widget(
        ratatui::widgets::Block::default().style(Style::default().bg(theme.background)),
        canvas,
    );
    if canvas.width == 0 || canvas.height == 0 {
        return;
    }
    record(hits, canvas, UiHit::Canvas);
    let buf = frame.buffer_mut();
    let search_ids: HashSet<Uuid> = editor.search_hits.iter().map(|hit| hit.id).collect();
    let drag = app.node_drag.filter(|drag| drag.active);
    let move_state = match &app.mode {
        Mode::MoveMove(state) => Some(*state),
        _ => None,
    };

    for connection in &editor.layout.connections {
        let palette_node = editor.layout.get(connection.child);
        let Some(palette_node) = palette_node else {
            continue;
        };
        let palette = node_palette(
            &editor.map,
            theme,
            palette_node,
            false,
            search_ids.contains(&connection.child),
        );
        draw_connection(
            buf,
            canvas,
            &editor.viewport,
            &connection.points,
            Style::default().fg(palette.connection),
        );
    }

    // At very small scales several nodes can occupy one cell. Draw the focus
    // last so the visible marker and the mouse target agree.
    let order = editor
        .layout
        .order
        .iter()
        .copied()
        .filter(|id| *id != editor.selected)
        .chain(std::iter::once(editor.selected));
    for id in order {
        let Some(node) = editor.layout.get(id) else {
            continue;
        };
        let rect = editor.viewport.project_rect(&node.rect);
        let Some(visible) = editor.viewport.clip_scaled(&rect) else {
            continue;
        };
        let screen = Rect::new(
            canvas.x + visible.x as u16,
            canvas.y + visible.y as u16,
            visible.w as u16,
            visible.h as u16,
        );
        let selected = id == editor.selected;
        let mut has_hit = search_ids.contains(&id);
        let drag_target = drag.and_then(|drag| drag.target);
        let mut drag_invalid = false;
        if let Some(target) = drag_target {
            if target == id {
                let source = drag.map(|drag| drag.node);
                let invalid = source
                    .map(|source| source == id || editor.map.is_descendant_of(id, source))
                    .unwrap_or(false);
                drag_invalid = invalid;
                has_hit = true;
            }
        }
        if let Some(state) = move_state {
            if state.destination == id {
                has_hit = true;
                drag_invalid = state.destination == state.node
                    || editor.map.is_descendant_of(state.destination, state.node);
            }
        }
        let palette = node_palette(&editor.map, theme, node, selected, has_hit);
        let palette = if drag_invalid {
            NodePalette {
                border: theme.danger,
                ..palette
            }
        } else if drag_target == Some(id) {
            NodePalette {
                border: theme.success,
                ..palette
            }
        } else {
            palette
        };
        record(hits, screen, UiHit::Node(id, None));
        let marked = editor.marked.contains(&id);
        if editor.viewport.scale() < 1.0 {
            draw_overview_node(buf, screen, node, &palette, theme, selected, marked);
            continue;
        }
        let node = if editor.viewport.scale() > 1.0 {
            let mut enlarged = node.clone();
            enlarged.rect = rect;
            if let Some(source) = editor.map.get(id) {
                enlarged.title_lines =
                    wrap_text(&source.title, (rect.w - 4) as usize, (rect.h - 3) as usize);
            }
            Cow::Owned(enlarged)
        } else {
            Cow::Borrowed(node)
        };
        draw_node(
            buf,
            canvas,
            &editor.viewport,
            theme,
            &node,
            &palette,
            selected,
        );

        if marked {
            if let Some((x, y)) = editor
                .viewport
                .scaled_to_screen(node.rect.x + 2, node.rect.y)
            {
                let cell = (canvas.x + x, canvas.y + y);
                if canvas.contains(cell.into()) {
                    let (ink, bg) = theme.focus_colors();
                    buf[cell]
                        .set_symbol("✓")
                        .set_style(Style::default().fg(ink).bg(bg));
                }
            }
        }

        // Record hit regions in screen coordinates.
        let regions = node.regions();
        for (region, indicator) in [
            (regions.fold, NodeIndicator::Fold),
            (regions.desc, NodeIndicator::Description),
            (regions.color, NodeIndicator::Color),
        ] {
            if let Some(rect) = region.and_then(|r| editor.viewport.clip_scaled(&r)) {
                let screen = Rect::new(
                    canvas.x + rect.x as u16,
                    canvas.y + rect.y as u16,
                    rect.w as u16,
                    rect.h as u16,
                );
                record(hits, screen, UiHit::Node(id, Some(indicator)));
            }
        }
    }

    if let (Some(move_state), Some(source)) = (move_state, editor.layout.get(editor.selected)) {
        let target = editor.layout.get(move_state.destination);
        if let Some(target) = target {
            let label = format!(
                "Move '{}' → '{}'   Enter confirm · Esc cancel",
                truncate_to_width(&source.title_lines.join(" "), 24, true),
                truncate_to_width(&target.title_lines.join(" "), 24, true),
            );
            let width = (display_width(&label) as u16 + 2).min(canvas.width).max(10);
            let banner = Rect {
                x: canvas.x + canvas.width.saturating_sub(width) / 2,
                y: canvas.y + canvas.height.saturating_sub(1),
                width,
                height: 1,
            };
            frame.render_widget(
                ratatui::widgets::Paragraph::new(truncate_to_width(
                    &label,
                    usize::from(width),
                    true,
                ))
                .style(
                    Style::default()
                        .fg(theme.on_selection)
                        .bg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                banner,
            );
            record(hits, banner, UiHit::Action(crate::input::Action::MoveNode));
        }
    }

    if let Some(area) = minimap {
        draw_minimap(app, editor, frame, canvas, area, hits);
    }
}

/// Use a single line when a node is too small for a box and its indicators.
fn draw_overview_node(
    buf: &mut Buffer,
    screen: Rect,
    node: &LayoutNode,
    palette: &NodePalette,
    theme: &UiTheme,
    selected: bool,
    marked: bool,
) {
    let marker = if selected {
        "▶"
    } else if marked {
        "✓"
    } else if node.collapsed {
        "+"
    } else if node.depth == 0 {
        "◆"
    } else {
        "•"
    };
    let style = if selected {
        let (ink, background) = theme.focus_colors();
        Style::default()
            .fg(ink)
            .bg(background)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(palette.border).bg(palette.fill)
    };
    let y = screen.y + screen.height / 2;
    if screen.width < 4 {
        put_text(buf, screen, screen.x + screen.width / 2, y, marker, style);
        return;
    }
    let title = truncate_to_width(&node.title_lines[0], usize::from(screen.width - 2), true);
    put_text(
        buf,
        screen,
        screen.x,
        y,
        &format!("{marker} {title}"),
        style,
    );
}

/// Compute the minimap rectangle inside the canvas.
pub fn minimap_rect(canvas: Rect, editor: &EditorState) -> Option<Rect> {
    if !editor.show_minimap || editor.viewport.fitted() || canvas.width < 44 || canvas.height < 14 {
        return None;
    }
    let width = (canvas.width / 4).clamp(18, 30);
    let height = (canvas.height / 3).clamp(7, 12);
    Some(Rect {
        x: canvas.x + canvas.width - width - 1,
        y: canvas.y + canvas.height - height - 1,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_levels_are_bounded() {
        assert_eq!(DetailLevel::Compact.decrease(), DetailLevel::Compact);
        assert_eq!(DetailLevel::Detailed.increase(), DetailLevel::Detailed);
    }

    #[test]
    fn sizer_respects_long_titles() {
        let config = crate::config::Config::default();
        let sizer = TerminalSizer::from_config(&config, DetailLevel::Normal);
        let node = crate::domain::Node::new("A very long title that needs wrapping in a small box");
        let measured = sizer.measure(
            &node,
            MeasureContext {
                visible_children: 0,
                hidden_count: 0,
            },
        );
        assert!(measured.width <= config.node_max_width.max(12));
        assert!(!measured.title_lines.is_empty());
        assert_eq!(measured.height as usize, measured.title_lines.len() + 3);
    }

    #[test]
    fn focus_ink_survives_custom_borders_fills_and_theme_overrides() {
        use crate::domain::Rgb;
        use crate::themes::{ColorCapability, Theme};
        let mut map = MindMap::new("Root");
        let id = map.add_child_direct(map.root_id, "Test").unwrap();
        let style = &mut map.nodes.get_mut(&id).unwrap().style;
        style.border = Some(NodeColor::Rgb { r: 255, g: 0, b: 0 });
        style.background = Some(NodeColor::Rgb {
            r: 255,
            g: 255,
            b: 255,
        });
        let sizer =
            TerminalSizer::from_config(&crate::config::Config::default(), DetailLevel::Normal);
        let layout = crate::layout::compute_layout(&map, map.layout, &sizer);
        let node = layout.get(id).unwrap();
        let area = Rect::new(0, 0, 50, 12);
        let mut viewport = Viewport::new(50, 12);
        viewport.show_from(&node.rect);
        for name in [
            "light",
            "dark",
            "nord",
            "gruvbox",
            "catppuccin",
            "dracula",
            "terminal",
        ] {
            for mode in [
                ColorCapability::TrueColor,
                ColorCapability::Ansi256,
                ColorCapability::Ansi16,
            ] {
                let mut theme = Theme::builtin(name).unwrap();
                theme.selection = Rgb::new(120, 1, 39);
                let theme = UiTheme::new(theme, mode);
                let expected = theme.rgb(if name == "light" {
                    Rgb::new(0, 0, 0)
                } else {
                    Rgb::new(255, 255, 255)
                });
                let mut buf = Buffer::empty(area);
                let active = node_palette(&map, &theme, node, true, true);
                draw_node(&mut buf, area, &viewport, &theme, node, &active, true);
                assert_eq!(buf[(1, 1)].symbol(), "▶");
                assert_eq!(buf[(1, 1)].fg, expected);
                assert_ne!(buf[(1, 1)].bg, expected);
                assert_eq!(buf[(0, 0)].fg, expected);
                assert_eq!(buf[(2, 1)].symbol(), "T");
                let inactive = node_palette(&map, &theme, node, false, false);
                draw_node(&mut buf, area, &viewport, &theme, node, &inactive, false);
                assert_eq!(buf[(1, 1)].symbol(), " ");
                assert_eq!(buf[(0, 0)].fg, theme.rgb(Rgb::new(255, 0, 0)));
            }
        }
        let custom = crate::config::CustomThemeConfig {
            background: Some("#ffffff".into()),
            ..Default::default()
        };
        let (theme, _) = Theme::resolve("custom", Some(&custom));
        assert!(!theme.dark);
    }

    #[test]
    fn line_masks_map_to_glyphs() {
        assert_eq!(line_char(4 | 8), '─');
        assert_eq!(line_char(1 | 2), '│');
        assert_eq!(line_char(2 | 8), '┌');
    }
}
