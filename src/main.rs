mod archive;
mod viewer;

use crate::viewer::Viewer;
use directories::ProjectDirs;
use eframe::egui;
use rfd::FileDialog;
use std::time::{Duration, Instant};

#[derive(PartialEq, Clone, Copy)]
enum FitMode {
    Window,
    Width,
    Height,
    Original,
}

struct MangaApp {
    viewer: Viewer,
    show_hud: bool,
    zoom: f32,
    pan: egui::Vec2,
    max_vertical_pan: f32,
    is_scrubber_visible: bool,
    last_mouse_time: Instant,
    is_fullscreen: bool,
    show_help: bool,
    click_to_turn: bool,
    last_window_size: [f32; 2],
    rotation_quarters: u8,
    fit_mode: FitMode,
    status_toast: Option<(String, Instant)>,
    clipboard: Option<arboard::Clipboard>,
    copy_rx: Option<std::sync::mpsc::Receiver<Result<(usize, usize, Vec<u8>), String>>>,
}

impl MangaApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (_, _, _, _, click_to_turn, show_hud) = Viewer::load_settings();
        let mut app = Self {
            viewer: Viewer::new(),
            show_hud,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            max_vertical_pan: 0.0,
            is_scrubber_visible: show_hud,
            last_mouse_time: Instant::now(),
            is_fullscreen: false,
            show_help: false,
            click_to_turn,
            last_window_size: load_window_size(),
            rotation_quarters: 0,
            fit_mode: FitMode::Window,

            status_toast: None,
            clipboard: arboard::Clipboard::new().ok(),
            copy_rx: None,
        };

        if let Some(path_arg) = std::env::args().nth(1) {
            let path = std::path::PathBuf::from(path_arg);
            if path.exists() {
                let ctx = &cc.egui_ctx;
                app.load_path(path, ctx);
            }
        }
        app
    }

    fn open_file(&mut self, ctx: &egui::Context) {
        let file = FileDialog::new()
            .add_filter(
                "Manga/Comic",
                &[
                    "cbz", "zip", "cbr", "rar", "cb7", "7z", "jpg", "jpeg", "png", "webp", "gif",
                    "bmp",
                ],
            )
            .pick_file();

        if let Some(path) = file {
            self.load_path(path, ctx);
        }
    }

    fn open_folder(&mut self, ctx: &egui::Context) {
        let folder = FileDialog::new().pick_folder();

        if let Some(path) = folder {
            self.load_path(path, ctx);
        }
    }
    fn copy_image(&mut self, ctx: &egui::Context) {
        if self.copy_rx.is_some() {
            return;
        }
        let Some(archive) = self.viewer.archive.clone() else {
            self.status_toast = Some(("No archive loaded".to_string(), Instant::now()));
            return;
        };
        let index = self.viewer.current_index;
        let is_two_page = self.viewer.textures.len() == 2 && index + 1 < self.viewer.total_pages;
        let is_rtl = self.viewer.is_rtl;
        let rot = self.rotation_quarters;
        let ctx_clone = ctx.clone();

        let (tx, rx) = std::sync::mpsc::channel();
        self.copy_rx = Some(rx);
        self.status_toast = Some(("Copying image...".to_string(), Instant::now()));

        std::thread::spawn(move || {
            let res =
                crate::viewer::Viewer::build_image_rgba(&archive, index, is_two_page, is_rtl, rot);
            let _ = tx.send(res);
            ctx_clone.request_repaint();
        });
    }

    fn load_path(&mut self, path: std::path::PathBuf, ctx: &egui::Context) {
        match self.viewer.load(path, ctx) {
            Ok(()) => {
                self.reset_view();
                ctx.request_repaint();
            }
            Err(e) => {
                self.status_toast = Some((format!("Error: {}", e), Instant::now()));
            }
        }
    }

    fn toggle_cover_offset(&mut self, ctx: &egui::Context) {
        self.viewer.single_first_page = !self.viewer.single_first_page;
        self.apply_cover_offset(ctx);
    }
    fn apply_cover_offset(&mut self, ctx: &egui::Context) {
        let idx = self.viewer.current_index;
        if idx > 0 && self.viewer.two_page_mode && (self.viewer.single_first_page == (idx % 2 == 0))
        {
            self.viewer.current_index -= 1;
        }
        self.viewer.save_settings(self.click_to_turn, self.show_hud);
        let _ = self.viewer.load_texture(ctx);
        self.reset_view();
        ctx.request_repaint();
    }

    fn shift_spread_pairing(&mut self, ctx: &egui::Context) {
        if self.viewer.two_page_mode && self.viewer.total_pages > 1 {
            self.viewer.current_index = if self.viewer.current_index > 0 {
                self.viewer.current_index - 1
            } else {
                1
            };
            let _ = self.viewer.load_texture(ctx);
            self.viewer.save_history();
            self.reset_view();
            ctx.request_repaint();
        }
    }

    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        self.rotation_quarters = 0;
    }
}

impl eframe::App for MangaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.viewer.poll_decoded(ctx);
        self.viewer.update_animation(ctx);
        if let Some(rx) = &self.copy_rx {
            if let Ok(res) = rx.try_recv() {
                self.copy_rx = None;
                match res {
                    Ok((width, height, bytes)) => {
                        if self.clipboard.is_none() {
                            self.clipboard = arboard::Clipboard::new().ok();
                        }
                        if let Some(cb) = &mut self.clipboard {
                            let img = arboard::ImageData {
                                width,
                                height,
                                bytes: std::borrow::Cow::Owned(bytes),
                            };
                            match cb.set_image(img) {
                                Ok(_) => {
                                    self.status_toast = Some((
                                        "Copied image to clipboard!".to_string(),
                                        Instant::now(),
                                    ))
                                }
                                Err(e) => {
                                    self.status_toast =
                                        Some((format!("Clipboard error: {}", e), Instant::now()))
                                }
                            }
                        } else {
                            self.status_toast =
                                Some(("Clipboard unavailable".to_string(), Instant::now()));
                        }
                    }
                    Err(e) => {
                        self.status_toast = Some((format!("Copy failed: {}", e), Instant::now()))
                    }
                }
            }
        }
        let input = ctx.input(|i| i.clone());

        for file in &input.raw.dropped_files {
            if let Some(path) = &file.path {
                self.load_path(path.clone(), ctx);
                break;
            }
        }

        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));

        if input.pointer.any_down() || input.pointer.delta() != egui::Vec2::ZERO {
            if let Some(pos) = input.pointer.hover_pos() {
                let screen_h = ctx.screen_rect().height();
                if pos.y > screen_h - 80.0 || input.pointer.any_down() {
                    self.is_scrubber_visible = true;
                    self.last_mouse_time = Instant::now();
                }
            }
        }
        if !self.show_hud && self.last_mouse_time.elapsed() > Duration::from_secs(3) {
            self.is_scrubber_visible = false;
        }

        if input.raw_scroll_delta.y != 0.0 {
            if input.modifiers.ctrl || self.zoom > 1.05 {
                let zoom_delta = (input.raw_scroll_delta.y * 0.0015).exp();
                self.zoom = (self.zoom * zoom_delta).clamp(0.1, 10.0);
            } else if self.max_vertical_pan > 1.0 {
                let limit = self.max_vertical_pan;
                let dy = input.raw_scroll_delta.y * 1.5;
                if dy < 0.0 && self.pan.y <= -limit + 1.0 {
                    self.viewer.next_page(ctx);
                    self.reset_view();
                } else if dy > 0.0 && self.pan.y >= limit - 1.0 {
                    self.viewer.prev_page(ctx);
                    self.reset_view();
                } else {
                    self.pan.y = (self.pan.y + dy).clamp(-limit, limit);
                }
                ctx.request_repaint();
            } else if input.raw_scroll_delta.y < 0.0 {
                self.viewer.next_page(ctx);
                self.reset_view();
                ctx.request_repaint();
            } else {
                self.viewer.prev_page(ctx);
                self.reset_view();
                ctx.request_repaint();
            }
        }

        let go_forward = if self.viewer.is_rtl {
            input.key_pressed(egui::Key::ArrowLeft)
        } else {
            input.key_pressed(egui::Key::ArrowRight)
        };
        let go_backward = if self.viewer.is_rtl {
            input.key_pressed(egui::Key::ArrowRight)
        } else {
            input.key_pressed(egui::Key::ArrowLeft)
        };

        if go_forward {
            self.viewer.next_page(ctx);
            self.reset_view();
            ctx.request_repaint();
        }
        if go_backward {
            self.viewer.prev_page(ctx);
            self.reset_view();
            ctx.request_repaint();
        }
        if input.key_pressed(egui::Key::Num0) {
            self.reset_view();
        }
        if input.key_pressed(egui::Key::Num2) {
            self.viewer.two_page_mode = !self.viewer.two_page_mode;
            self.viewer.save_settings(self.click_to_turn, self.show_hud);
            let _ = self.viewer.load_texture(ctx);
            self.reset_view();
            ctx.request_repaint();
        }
        if input.key_pressed(egui::Key::W) {
            self.fit_mode = match self.fit_mode {
                FitMode::Window => FitMode::Width,
                FitMode::Width => FitMode::Height,
                FitMode::Height => FitMode::Original,
                FitMode::Original => FitMode::Window,
            };
            self.reset_view();
            ctx.request_repaint();
        }
        let copy_triggered = input.events.iter().any(|e| matches!(e, egui::Event::Copy))
            || ((input.modifiers.ctrl || input.modifiers.command)
                && !input.modifiers.alt
                && input.key_pressed(egui::Key::C));
        if copy_triggered {
            self.copy_image(ctx);
        } else if input.key_pressed(egui::Key::C) && !input.modifiers.ctrl && !input.modifiers.alt {
            if input.modifiers.shift {
                self.shift_spread_pairing(ctx);
            } else {
                self.toggle_cover_offset(ctx);
            }
        }
        if input.key_pressed(egui::Key::R) {
            self.viewer.is_rtl = !self.viewer.is_rtl;
            self.viewer.save_settings(self.click_to_turn, self.show_hud);
            ctx.request_repaint();
        }
        if input.key_pressed(egui::Key::OpenBracket) {
            self.rotation_quarters = (self.rotation_quarters + 3) % 4;
            self.pan = egui::Vec2::ZERO;
        }
        if input.key_pressed(egui::Key::CloseBracket) {
            self.rotation_quarters = (self.rotation_quarters + 1) % 4;
            self.pan = egui::Vec2::ZERO;
        }
        if input.key_pressed(egui::Key::H) {
            self.show_hud = !self.show_hud;
            if self.show_hud {
                self.is_scrubber_visible = true;
            } else {
                self.last_mouse_time = Instant::now();
            }
            self.viewer.save_settings(self.click_to_turn, self.show_hud);
        }
        if input.key_pressed(egui::Key::F) {
            self.is_fullscreen = !self.is_fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.is_fullscreen));
        }
        if input.key_pressed(egui::Key::F1) || input.key_pressed(egui::Key::Questionmark) {
            self.show_help = !self.show_help;
        }
        if self.show_help && input.key_pressed(egui::Key::Escape) {
            self.show_help = false;
        }
        if input.key_pressed(egui::Key::M) {
            self.click_to_turn = !self.click_to_turn;
            self.viewer.save_settings(self.click_to_turn, self.show_hud);
        }
        if input.key_pressed(egui::Key::S) {
            self.viewer.save_history_enabled = !self.viewer.save_history_enabled;
            self.viewer.save_settings(self.click_to_turn, self.show_hud);
            self.viewer.save_history();
        }

        egui::TopBottomPanel::top("top_panel").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Open File...").clicked() {
                        self.open_file(ctx);
                        ui.close_menu();
                    }
                    if ui.button("Open Folder...").clicked() {
                        self.open_folder(ctx);
                        ui.close_menu();
                    }
                    if ui.button("Copy Image [Ctrl+C]").clicked() {
                        self.copy_image(ctx);
                        ui.close_menu();
                    }
                    ui.menu_button("Recent", |ui| {
                        let history = Viewer::load_history();
                        if history.is_empty() {
                            ui.label("No recent files");
                        } else {
                            for (idx, path) in history {
                                let name = path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("Unknown")
                                    .to_string();
                                let label = format!("{}(Page {})", name, idx + 1);
                                if ui.button(label).clicked() {
                                    self.load_path(path, ctx);
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button("Clear Recent").clicked() {
                                if let Some(proj_dirs) = ProjectDirs::from("", "", "benzview") {
                                    let _ = std::fs::remove_file(
                                        proj_dirs.data_local_dir().join("history.txt"),
                                    );
                                }
                                if let Ok(home) = std::env::var("HOME") {
                                    let home_path = std::path::PathBuf::from(home);
                                    let _ = std::fs::remove_file(
                                        home_path.join(".local/share/manga-reader/history.txt"),
                                    );
                                }
                                ui.close_menu();
                            }
                        }
                    });
                    ui.separator();
                    if ui.button("Exit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui
                        .checkbox(&mut self.viewer.two_page_mode, "2-Page Spread [2]")
                        .changed()
                    {
                        let _ = self.viewer.load_texture(ctx);
                        self.reset_view();
                        ctx.request_repaint();
                        self.viewer.save_settings(self.click_to_turn, self.show_hud);
                    }
                    if ui
                        .checkbox(&mut self.viewer.single_first_page, "Cover Page Offset [C]")
                        .changed()
                    {
                        self.apply_cover_offset(ctx);
                    }
                    if ui
                        .add_enabled(
                            self.viewer.two_page_mode,
                            egui::Button::new("Shift Spread Pairing [Shift+C]"),
                        )
                        .clicked()
                    {
                        self.shift_spread_pairing(ctx);
                        ui.close_menu();
                    }
                    if ui
                        .checkbox(&mut self.viewer.is_rtl, "Manga Mode (RTL) [R]")
                        .changed()
                    {
                        self.viewer.save_settings(self.click_to_turn, self.show_hud);
                        ctx.request_repaint();
                    }
                    ui.separator();
                    ui.menu_button("Fit Mode [W]", |ui| {
                        let mut changed = false;
                        if ui
                            .selectable_value(&mut self.fit_mode, FitMode::Window, "Window")
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .selectable_value(&mut self.fit_mode, FitMode::Width, "Width")
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .selectable_value(&mut self.fit_mode, FitMode::Height, "Height")
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .selectable_value(&mut self.fit_mode, FitMode::Original, "Original")
                            .changed()
                        {
                            changed = true;
                        }
                        if changed {
                            self.reset_view();
                            ctx.request_repaint();
                            ui.close_menu();
                        }
                    });
                    ui.separator();
                    if ui.button("Rotate 90° CCW [").clicked() {
                        self.rotation_quarters = (self.rotation_quarters + 3) % 4;
                        self.pan = egui::Vec2::ZERO;
                        ui.close_menu();
                    }
                    if ui.button("Rotate 90° CW ]").clicked() {
                        self.rotation_quarters = (self.rotation_quarters + 1) % 4;
                        self.pan = egui::Vec2::ZERO;
                        ui.close_menu();
                    }
                    if self.rotation_quarters != 0 && ui.button("Reset Rotation").clicked() {
                        self.rotation_quarters = 0;
                        self.pan = egui::Vec2::ZERO;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.checkbox(&mut self.show_hud, "Show HUD [H]").changed() {
                        self.is_scrubber_visible = self.show_hud;
                        self.viewer.save_settings(self.click_to_turn, self.show_hud);
                    }
                });
                ui.menu_button("Preferences", |ui| {
                    if ui
                        .checkbox(&mut self.click_to_turn, "Click-to-Turn Page [M]")
                        .changed()
                    {
                        self.viewer.save_settings(self.click_to_turn, self.show_hud);
                    }
                    if ui
                        .checkbox(
                            &mut self.viewer.save_history_enabled,
                            "Save Reading History [S]",
                        )
                        .changed()
                    {
                        self.viewer.save_settings(self.click_to_turn, self.show_hud);
                        self.viewer.save_history();
                    }
                });
                if ui.button("Shortcuts [F1]").clicked() {
                    self.show_help = !self.show_help;
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let (rect, response) =
                ui.allocate_at_least(ui.available_size(), egui::Sense::click_and_drag());
            let painter = ui.painter();

            if response.dragged() && !input.pointer.secondary_down() {
                self.pan += response.drag_delta();
            }
            if response.double_clicked() {
                self.reset_view();
            }

            if self.click_to_turn
                && response.clicked_by(egui::PointerButton::Primary)
                && self.zoom <= 1.05
            {
                if let Some(click_pos) = input.pointer.interact_pos() {
                    let is_left_half = click_pos.x < rect.center().x;
                    if self.viewer.is_rtl {
                        // Manga: Left -> Next, Right -> Prev
                        if is_left_half {
                            self.viewer.next_page(ctx);
                            self.reset_view();
                            ctx.request_repaint();
                        } else {
                            self.viewer.prev_page(ctx);
                            self.reset_view();
                            ctx.request_repaint();
                        }
                    } else {
                        // Comic: Right -> Next, Left -> Prev
                        if !is_left_half {
                            self.viewer.next_page(ctx);
                            self.reset_view();
                            ctx.request_repaint();
                        } else {
                            self.viewer.prev_page(ctx);
                            self.reset_view();
                            ctx.request_repaint();
                        }
                    }
                }
            }

            let mut page_rects: Vec<(egui::TextureId, egui::Rect, egui::Rect)> = Vec::new();
            self.max_vertical_pan = 0.0;
            let tex_count = self.viewer.textures.len();
            let is_sideways = self.rotation_quarters % 2 == 1;
            let rot_angle = (self.rotation_quarters as f32) * std::f32::consts::FRAC_PI_2;

            let draw_rotated_tex =
                |painter: &egui::Painter, tex_id: egui::TextureId, unrotated_rect: egui::Rect| {
                    let mut mesh = egui::epaint::Mesh::with_texture(tex_id);
                    mesh.add_rect_with_uv(unrotated_rect, uv, egui::Color32::WHITE);
                    if self.rotation_quarters != 0 {
                        mesh.rotate(
                            egui::emath::Rot2::from_angle(rot_angle),
                            unrotated_rect.center(),
                        );
                    }
                    painter.add(egui::Shape::mesh(mesh));
                };

            if tex_count == 1 {
                let tex = &self.viewer.textures[0];
                let tex_size = tex.size_vec2();
                let eff_size = if is_sideways {
                    egui::vec2(tex_size.y, tex_size.x)
                } else {
                    tex_size
                };
                let eff_size = egui::vec2(eff_size.x.max(1.0), eff_size.y.max(1.0));
                let scale = match self.fit_mode {
                    FitMode::Window => (rect.width() / eff_size.x).min(rect.height() / eff_size.y),
                    FitMode::Width => rect.width() / eff_size.x,
                    FitMode::Height => rect.height() / eff_size.y,
                    FitMode::Original => 1.0,
                } * self.zoom;

                let unrotated_size = tex_size * scale;
                let visual_size = eff_size * scale;
                if visual_size.y > rect.height() {
                    self.max_vertical_pan = (visual_size.y - rect.height()) * 0.5;
                    if self.pan == egui::Vec2::ZERO {
                        self.pan.y = self.max_vertical_pan;
                    }
                }
                let center = rect.center() + self.pan;

                let unrotated_rect = egui::Rect::from_center_size(center, unrotated_size);
                let visual_rect = egui::Rect::from_center_size(center, visual_size);
                draw_rotated_tex(painter, tex.id(), unrotated_rect);
                page_rects.push((tex.id(), unrotated_rect, visual_rect));
            } else if tex_count == 2 {
                let t0 = &self.viewer.textures[0];
                let t1 = &self.viewer.textures[1];
                let s0 = t0.size_vec2();
                let s1 = t1.size_vec2();

                let norm_factor = if s1.y > 0.0 { s0.y / s1.y } else { 1.0 };
                let norm_s1 = s1 * norm_factor;
                let raw_combined_w = s0.x + norm_s1.x;
                let raw_max_h = s0.y;
                let eff_w = if is_sideways {
                    raw_max_h
                } else {
                    raw_combined_w
                };
                let eff_h = if is_sideways {
                    raw_combined_w
                } else {
                    raw_max_h
                };

                let (eff_w, eff_h) = (eff_w.max(1.0), eff_h.max(1.0));
                let scale = match self.fit_mode {
                    FitMode::Window => (rect.width() / eff_w).min(rect.height() / eff_h),
                    FitMode::Width => rect.width() / eff_w,
                    FitMode::Height => rect.height() / eff_h,
                    FitMode::Original => 1.0,
                } * self.zoom;

                let d0 = s0 * scale;
                let d1 = norm_s1 * scale;
                let total_w = d0.x + d1.x;
                let total_visual_h = eff_h * scale;

                if total_visual_h > rect.height() {
                    self.max_vertical_pan = (total_visual_h - rect.height()) * 0.5;
                    if self.pan == egui::Vec2::ZERO {
                        self.pan.y = self.max_vertical_pan;
                    }
                }

                let (left_tex, left_size, right_tex, right_size) = if self.viewer.is_rtl {
                    (t1, d1, t0, d0)
                } else {
                    (t0, d0, t1, d1)
                };

                let spread_center = rect.center() + self.pan;
                let rot = egui::emath::Rot2::from_angle(rot_angle);

                let left_offset = rot * egui::vec2(-total_w / 2.0 + left_size.x / 2.0, 0.0);
                let right_offset = rot * egui::vec2(total_w / 2.0 - right_size.x / 2.0, 0.0);

                let left_rect =
                    egui::Rect::from_center_size(spread_center + left_offset, left_size);
                let right_rect =
                    egui::Rect::from_center_size(spread_center + right_offset, right_size);

                draw_rotated_tex(painter, left_tex.id(), left_rect);
                draw_rotated_tex(painter, right_tex.id(), right_rect);

                let left_vis = if is_sideways {
                    egui::vec2(left_size.y, left_size.x)
                } else {
                    left_size
                };
                let right_vis = if is_sideways {
                    egui::vec2(right_size.y, right_size.x)
                } else {
                    right_size
                };
                page_rects.push((
                    left_tex.id(),
                    left_rect,
                    egui::Rect::from_center_size(spread_center + left_offset, left_vis),
                ));
                page_rects.push((
                    right_tex.id(),
                    right_rect,
                    egui::Rect::from_center_size(spread_center + right_offset, right_vis),
                ));
            }

            if input.pointer.secondary_down() {
                if let Some(mouse_pos) = input.pointer.hover_pos() {
                    if let Some((tex_id, unrotated_rect, _)) =
                        page_rects.iter().find(|(_, _, v)| v.contains(mouse_pos))
                    {
                        let magnification = 2.5_f32;
                        let loupe_size = egui::Vec2::splat(280.0);
                        let loupe_rect = egui::Rect::from_center_size(mouse_pos, loupe_size);

                        // Calculate mouse position in unrotated space
                        let rot_angle =
                            (self.rotation_quarters as f32) * std::f32::consts::FRAC_PI_2;
                        let inv_rot = egui::emath::Rot2::from_angle(-rot_angle);
                        let p_unrot = inv_rot
                            * (mouse_pos.to_vec2() - unrotated_rect.center().to_vec2())
                            + unrotated_rect.center().to_vec2();

                        // Compute UVs in unrotated space
                        let uv_pos =
                            (p_unrot - unrotated_rect.min.to_vec2()) / unrotated_rect.size();
                        let uv_half = (loupe_size / (unrotated_rect.size() * magnification)) * 0.5;
                        let uv_half_clamped = uv_half.min(egui::Vec2::splat(0.5));
                        let clamped_center =
                            uv_pos.clamp(uv_half_clamped, egui::Vec2::splat(1.0) - uv_half_clamped);
                        let target_uv = egui::Rect::from_center_size(
                            clamped_center.to_pos2(),
                            uv_half_clamped * 2.0,
                        );

                        // Draw the loupe using a rotated mesh to match the background
                        let mut mesh = egui::epaint::Mesh::with_texture(*tex_id);
                        mesh.add_rect_with_uv(loupe_rect, target_uv, egui::Color32::WHITE);
                        if self.rotation_quarters != 0 {
                            mesh.rotate(
                                egui::emath::Rot2::from_angle(rot_angle),
                                loupe_rect.center(),
                            );
                        }
                        painter.add(egui::Shape::mesh(mesh));
                        painter.rect_stroke(
                            loupe_rect,
                            4.0_f32,
                            egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(61, 174, 233)),
                        );
                    }
                }
            }
            if !input.raw.hovered_files.is_empty() {
                let rect = ctx.screen_rect();
                painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(150));
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Drop file or folder to open",
                    egui::FontId::proportional(32.0),
                    egui::Color32::WHITE,
                );
            }
        });

        if !self.viewer.textures.is_empty()
            && self.viewer.total_pages > 1
            && self.is_scrubber_visible
        {
            egui::Area::new(egui::Id::new("bottom_scrubber"))
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -12.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(egui::Color32::from_black_alpha(190))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let current = self.viewer.current_index as f32;
                                let total = self.viewer.total_pages.saturating_sub(1) as f32;
                                ui.spacing_mut().slider_width =
                                    (ctx.screen_rect().width() * 0.6).max(200.0);

                                let mut slider_val = current;
                                if self.viewer.is_rtl {
                                    slider_val = total - current;
                                }

                                if ui
                                    .add(
                                        egui::Slider::new(&mut slider_val, 0.0..=total)
                                            .show_value(false),
                                    )
                                    .changed()
                                {
                                    let max_idx = self.viewer.total_pages.saturating_sub(1);
                                    let raw_idx = if self.viewer.is_rtl {
                                        (total - slider_val).round() as usize
                                    } else {
                                        slider_val.round() as usize
                                    };
                                    let new_index = raw_idx.min(max_idx);
                                    if new_index != self.viewer.current_index {
                                        self.viewer.current_index = new_index;
                                        let _ = self.viewer.load_texture(ctx);
                                        self.reset_view();
                                        self.viewer.save_history();
                                    }
                                }
                                ui.label(format!(
                                    "{} / {}",
                                    self.viewer.current_index + 1,
                                    self.viewer.total_pages
                                ));
                            });
                        });
                });
        }

        if self.show_hud && !self.viewer.textures.is_empty() {
            egui::Area::new(egui::Id::new("hud"))
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 32.0))
                .show(ctx, |ui| {
                    let text = format!(
                        "Page {} / {}",
                        self.viewer.current_index + 1,
                        self.viewer.total_pages
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(text)
                                .color(egui::Color32::WHITE)
                                .background_color(egui::Color32::from_black_alpha(150))
                                .size(16.0),
                        )
                        .wrap_mode(egui::TextWrapMode::Extend),
                    );
                });
        }

        if self.show_help {
            egui::Window::new("Keyboard & Mouse Shortcuts")
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    egui::Grid::new("shortcuts_grid")
                        .num_columns(2)
                        .spacing([24.0, 8.0])
                        .striped(true)
                        .show(ui, |ui| {
                            let rows = [
                                (
                                    "Left / Right Arrow or Click",
                                    "Turn page (adapts to RTL / LTR)",
                                ),
                                ("Mouse Wheel", "Flip pages"),
                                ("Ctrl + Mouse Wheel", "Zoom in / out"),
                                ("Left-Click + Drag", "Pan zoomed page"),
                                ("Double-Click or 0", "Reset zoom & pan"),
                                ("Right-Click + Hold", "2.5x Magnifying Loupe"),
                                ("2", "Toggle 1-Page / 2-Page Spread"),
                                ("C", "Toggle Cover Page Offset"),
                                ("Shift + C", "Shift 2-page spread pairing by 1 page"),
                                ("R", "Toggle RTL (Manga) / LTR (Comic)"),
                                ("W", "Cycle Fit mode (Window/Width/Height/Original)"),
                                ("H", "Toggle HUD & bottom page scrubber"),
                                ("F", "Toggle Fullscreen"),
                                ("M", "Toggle click-to-turn-page"),
                                ("S", "Toggle saving reading history & auto-resume"),
                                ("[ / ]", "Rotate page 90° left / right"),
                                ("F1 or ? (Esc to close)", "Toggle this shortcuts window"),
                                ("Ctrl + C", "Copy current image to clipboard"),
                            ];
                            for (key, desc) in rows {
                                ui.strong(key);
                                ui.label(desc);
                                ui.end_row();
                            }
                        });
                });
        }

        if let Some((msg, time)) = &self.status_toast {
            if time.elapsed() < Duration::from_secs(2) {
                egui::Area::new(egui::Id::new("toast"))
                    .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0))
                    .show(ctx, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(msg)
                                    .color(egui::Color32::WHITE)
                                    .background_color(egui::Color32::from_black_alpha(180))
                                    .size(16.0),
                            )
                            .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }

        let rect = ctx.screen_rect();
        let size = [rect.width().round(), rect.height().round()];
        if size[0] >= 400.0 && size[1] >= 300.0 && size != self.last_window_size {
            self.last_window_size = size;
            let path = window_size_path();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, format!("{}x{}", size[0], size[1]));
        }

        if self.is_scrubber_visible {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

fn window_size_path() -> std::path::PathBuf {
    if let Some(proj_dirs) = ProjectDirs::from("", "", "benzview") {
        let mut path = proj_dirs.data_local_dir().to_path_buf();
        path.push("window_size.txt");
        path
    } else {
        std::path::PathBuf::from("window_size.txt")
    }
}

fn load_window_size() -> [f32; 2] {
    if let Ok(text) = std::fs::read_to_string(window_size_path()) {
        if let Some((w_str, h_str)) = text.trim().split_once("x") {
            if let (Ok(w), Ok(h)) = (w_str.parse::<f32>(), h_str.parse::<f32>()) {
                if w >= 400.0 && h >= 300.0 {
                    return [w, h];
                }
            }
        }
    }
    [1280.0, 720.0]
}

fn cleanup_stale_temp_dirs() {
    if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with("benzview-") {
                if let Ok(m) = e.metadata() {
                    if let Ok(age) = m
                        .modified()
                        .and_then(|t| t.elapsed().map_err(|_| std::io::Error::other("")))
                    {
                        if age.as_secs() > 86400 {
                            let _ = std::fs::remove_dir_all(e.path());
                        }
                    }
                }
            }
        }
    }
}
fn main() -> eframe::Result<()> {
    cleanup_stale_temp_dirs();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(load_window_size())
            .with_app_id("benzview")
            .with_icon({
                let img = image::load_from_memory(include_bytes!("../benzview.png"))
                    .expect("Failed to load icon")
                    .to_rgba8();
                let (w, h) = img.dimensions();
                egui::IconData {
                    rgba: img.into_raw(),
                    width: w,
                    height: h,
                }
            }),
        ..Default::default()
    };
    eframe::run_native(
        "BenzView",
        options,
        Box::new(|cc| Ok(Box::new(MangaApp::new(cc)))),
    )
}
