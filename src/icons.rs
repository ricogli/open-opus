use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Ui, Vec2};

/// Crisp yellow Directory Opus-style folder icon (pure vector, zero emoji/font dependency).
pub fn draw_folder_icon(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 12.0), egui::Sense::hover());
    let p = ui.painter();
    let tab = Rect::from_min_max(
        Pos2::new(rect.left() + 0.5, rect.top() + 0.5),
        Pos2::new(rect.left() + 6.0, rect.top() + 3.5),
    );
    let body = Rect::from_min_max(
        Pos2::new(rect.left() + 0.5, rect.top() + 2.5),
        Pos2::new(rect.right() - 0.5, rect.bottom() - 0.5),
    );
    let tab_col = Color32::from_rgb(
        color.r().saturating_sub(28),
        color.g().saturating_sub(28),
        color.b().saturating_sub(20),
    );
    p.rect_filled(tab, 1.0, tab_col);
    p.rect_filled(body, 1.5, color);
    p.rect_stroke(
        body,
        1.5,
        Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 90)),
        egui::StrokeKind::Inside,
    );
}

/// Crisp file document icon tinted by extension color.
pub fn draw_file_icon(ui: &mut Ui, accent: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 12.0), egui::Sense::hover());
    let p = ui.painter();
    let page = Rect::from_min_max(
        Pos2::new(rect.left() + 2.0, rect.top() + 0.5),
        Pos2::new(rect.right() - 2.0, rect.bottom() - 0.5),
    );
    p.rect_filled(page, 1.0, Color32::from_rgb(235, 240, 246));
    p.rect_stroke(page, 1.0, Stroke::new(0.8_f32, accent), egui::StrokeKind::Inside);
    let bar = Rect::from_min_max(
        Pos2::new(page.left() + 1.5, page.top() + 2.0),
        Pos2::new(page.right() - 1.5, page.top() + 4.5),
    );
    p.rect_filled(bar, 0.5, accent);
    let line_col = Color32::from_rgb(130, 145, 165);
    p.line_segment(
        [Pos2::new(page.left() + 2.0, page.top() + 6.8), Pos2::new(page.right() - 2.0, page.top() + 6.8)],
        Stroke::new(1.0_f32, line_col),
    );
    p.line_segment(
        [Pos2::new(page.left() + 2.0, page.top() + 8.8), Pos2::new(page.right() - 3.5, page.top() + 8.8)],
        Stroke::new(1.0_f32, line_col),
    );
}

/// Crisp mini archive (ZIP) icon.
pub fn draw_zip_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 12.0), egui::Sense::hover());
    let p = ui.painter();
    let body = Rect::from_min_max(
        Pos2::new(rect.left() + 1.5, rect.top() + 1.0),
        Pos2::new(rect.right() - 1.5, rect.bottom() - 0.5),
    );
    p.rect_filled(body, 1.5, Color32::from_rgb(208, 134, 48));
    p.rect_stroke(body, 1.5, Stroke::new(0.8_f32, Color32::from_rgb(255, 224, 150)), egui::StrokeKind::Inside);
    let cx = body.center().x;
    for y in [3.0, 5.5, 8.0] {
        p.rect_filled(
            Rect::from_center_size(Pos2::new(cx, rect.top() + y), Vec2::new(2.2, 1.4)),
            0.3,
            Color32::from_rgb(255, 245, 200),
        );
    }
}

/// Crisp mini drive icon.
pub fn draw_drive_icon(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 12.0), egui::Sense::hover());
    let p = ui.painter();
    let body = Rect::from_min_max(
        Pos2::new(rect.left() + 1.0, rect.top() + 2.0),
        Pos2::new(rect.right() - 1.0, rect.bottom() - 1.5),
    );
    p.rect_filled(body, 1.5, Color32::from_rgb(72, 88, 108));
    p.rect_stroke(body, 1.5, Stroke::new(0.8_f32, color), egui::StrokeKind::Inside);
    let led = Rect::from_min_size(Pos2::new(body.right() - 3.5, body.bottom() - 3.0), Vec2::new(2.0, 1.6));
    p.rect_filled(led, 0.5, Color32::from_rgb(0x68, 0xf0, 0x40));
}

/// Crisp small chevron (expanded or collapsed) for tree view.
pub fn draw_chevron(ui: &mut Ui, expanded: bool, color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::click());
    let c = rect.center();
    let pts = if expanded {
        vec![
            Pos2::new(c.x - 3.5, c.y - 2.0),
            Pos2::new(c.x + 3.5, c.y - 2.0),
            Pos2::new(c.x, c.y + 3.0),
        ]
    } else {
        vec![
            Pos2::new(c.x - 2.0, c.y - 3.5),
            Pos2::new(c.x + 3.0, c.y),
            Pos2::new(c.x - 2.0, c.y + 3.5),
        ]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    resp
}

#[derive(Debug, Clone, Copy)]
pub enum ToolIcon {
    Copy,
    Move,
    NewFolder,
    Rename,
    BatchRename,
    Delete,
    Zip,
    Info,
    Sync,
    FlatView,
    CalcSize,
    Refresh,
}

/// Paints a crisp 13x13 vector toolbar icon inside `rect`.
pub fn paint_tool_icon(p: &egui::Painter, rect: Rect, icon: ToolIcon) {
    let c = rect.center();
    let white = Color32::WHITE;
    let blue = Color32::from_rgb(0x64, 0xc4, 0xff);
    let yellow = Color32::from_rgb(0xf6, 0xc9, 0x45);
    let green = Color32::from_rgb(0x68, 0xf0, 0x40);
    let red = Color32::from_rgb(0xff, 0x5c, 0x5c);

    match icon {
        ToolIcon::Copy => {
            let r1 = Rect::from_min_size(Pos2::new(c.x - 5.0, c.y - 5.0), Vec2::new(6.5, 7.5));
            let r2 = Rect::from_min_size(Pos2::new(c.x - 1.5, c.y - 2.5), Vec2::new(6.5, 7.5));
            p.rect_filled(r1, 1.0, Color32::from_rgb(160, 200, 240));
            p.rect_filled(r2, 1.0, white);
            p.rect_stroke(r2, 1.0, Stroke::new(1.0_f32, blue), egui::StrokeKind::Inside);
        }
        ToolIcon::Move => {
            p.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 4.0, c.y)], Stroke::new(2.0_f32, yellow));
            p.add(egui::Shape::convex_polygon(
                vec![Pos2::new(c.x + 1.5, c.y - 3.8), Pos2::new(c.x + 5.8, c.y), Pos2::new(c.x + 1.5, c.y + 3.8)],
                yellow,
                Stroke::NONE,
            ));
        }
        ToolIcon::NewFolder => {
            let body = Rect::from_min_size(Pos2::new(c.x - 5.5, c.y - 3.0), Vec2::new(11.0, 7.5));
            let tab = Rect::from_min_size(Pos2::new(c.x - 5.5, c.y - 5.0), Vec2::new(5.0, 2.5));
            p.rect_filled(tab, 0.8, Color32::from_rgb(220, 172, 48));
            p.rect_filled(body, 1.2, yellow);
            p.line_segment([Pos2::new(c.x + 1.5, c.y + 0.8), Pos2::new(c.x + 4.8, c.y + 0.8)], Stroke::new(1.8_f32, green));
            p.line_segment([Pos2::new(c.x + 3.1, c.y - 0.8), Pos2::new(c.x + 3.1, c.y + 2.4)], Stroke::new(1.8_f32, green));
        }
        ToolIcon::Rename => {
            let r = Rect::from_min_size(Pos2::new(c.x - 5.5, c.y - 3.0), Vec2::new(11.0, 6.0));
            p.rect_stroke(r, 1.0, Stroke::new(1.2_f32, blue), egui::StrokeKind::Inside);
            p.line_segment([Pos2::new(c.x - 3.0, c.y - 1.5), Pos2::new(c.x - 3.0, c.y + 1.5)], Stroke::new(1.4_f32, white));
        }
        ToolIcon::BatchRename => {
            for dy in [-3.5, 0.0, 3.5] {
                p.line_segment(
                    [Pos2::new(c.x - 5.0, c.y + dy), Pos2::new(c.x + 5.0, c.y + dy)],
                    Stroke::new(1.5_f32, if dy == 0.0 { yellow } else { blue }),
                );
            }
        }
        ToolIcon::Delete => {
            let d = 4.2_f32;
            p.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], Stroke::new(2.0_f32, red));
            p.line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)], Stroke::new(2.0_f32, red));
        }
        ToolIcon::Zip => {
            let r = Rect::from_center_size(c, Vec2::new(9.5, 10.5));
            p.rect_filled(r, 1.2, Color32::from_rgb(208, 134, 48));
            for dy in [-3.0, 0.0, 3.0] {
                p.rect_filled(Rect::from_center_size(Pos2::new(c.x, c.y + dy), Vec2::new(2.2, 1.4)), 0.3, white);
            }
        }
        ToolIcon::Info => {
            p.circle_filled(c, 5.4, Color32::from_rgb(0x18, 0x86, 0xe8));
            p.circle_filled(Pos2::new(c.x, c.y - 2.6), 1.0, white);
            p.line_segment([Pos2::new(c.x, c.y - 0.5), Pos2::new(c.x, c.y + 3.4)], Stroke::new(1.8_f32, white));
        }
        ToolIcon::Sync => {
            p.line_segment([Pos2::new(c.x - 4.5, c.y - 2.0), Pos2::new(c.x + 3.5, c.y - 2.0)], Stroke::new(1.6_f32, green));
            p.add(egui::Shape::convex_polygon(
                vec![Pos2::new(c.x + 2.5, c.y - 4.5), Pos2::new(c.x + 5.5, c.y - 2.0), Pos2::new(c.x + 2.5, c.y + 0.5)],
                green,
                Stroke::NONE,
            ));
            p.line_segment([Pos2::new(c.x + 4.5, c.y + 2.2), Pos2::new(c.x - 3.5, c.y + 2.2)], Stroke::new(1.6_f32, yellow));
            p.add(egui::Shape::convex_polygon(
                vec![Pos2::new(c.x - 2.5, c.y - 0.3), Pos2::new(c.x - 5.5, c.y + 2.2), Pos2::new(c.x - 2.5, c.y + 4.7)],
                yellow,
                Stroke::NONE,
            ));
        }
        ToolIcon::FlatView => {
            for dy in [-3.5, -0.8, 1.9, 4.3] {
                p.line_segment(
                    [Pos2::new(c.x - 5.0, c.y + dy), Pos2::new(c.x + 5.0, c.y + dy)],
                    Stroke::new(1.3_f32, blue),
                );
            }
        }
        ToolIcon::CalcSize => {
            p.rect_filled(Rect::from_min_size(Pos2::new(c.x - 5.0, c.y + 0.5), Vec2::new(2.6, 4.5)), 0.5, green);
            p.rect_filled(Rect::from_min_size(Pos2::new(c.x - 1.3, c.y - 2.5), Vec2::new(2.6, 7.5)), 0.5, yellow);
            p.rect_filled(Rect::from_min_size(Pos2::new(c.x + 2.4, c.y - 5.0), Vec2::new(2.6, 10.0)), 0.5, blue);
        }
        ToolIcon::Refresh => {
            p.circle_stroke(c, 4.4, Stroke::new(1.6_f32, blue));
            p.add(egui::Shape::convex_polygon(
                vec![Pos2::new(c.x + 2.5, c.y - 5.5), Pos2::new(c.x + 6.0, c.y - 3.0), Pos2::new(c.x + 2.5, c.y - 0.5)],
                blue,
                Stroke::NONE,
            ));
        }
    }
}

/// Renders a crisp FLAT Directory Opus 13-style toolbar button (adapts cleanly to both Dark and Light themes).
pub fn tool_button(
    ui: &mut Ui,
    icon: ToolIcon,
    label: &str,
    active: bool,
    text_color: Color32,
    active_fill: Color32,
    _border: Color32,
) -> egui::Response {
    let fg = if active { Color32::WHITE } else { text_color };
    let text_galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(12.0),
        fg,
    );
    let desired = Vec2::new(text_galley.size().x + 26.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let p = ui.painter();
    if active {
        p.rect_filled(rect, 2.0, active_fill);
        p.rect_stroke(rect, 2.0, Stroke::new(1.0_f32, Color32::from_rgb(0x22, 0xa9, 0xff)), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        p.rect_filled(rect, 2.0, Color32::from_rgba_unmultiplied(0x00, 0x87, 0xe1, 0x35));
        p.rect_stroke(rect, 2.0, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x22, 0xa9, 0xff, 0xb0)), egui::StrokeKind::Inside);
    }
    let icon_rect = Rect::from_center_size(Pos2::new(rect.left() + 10.5, rect.center().y), Vec2::new(13.0, 13.0));
    paint_tool_icon(p, icon_rect, icon);
    p.galley(
        Pos2::new(rect.left() + 20.0, rect.center().y - text_galley.size().y * 0.5),
        text_galley,
        fg,
    );
    resp
}
