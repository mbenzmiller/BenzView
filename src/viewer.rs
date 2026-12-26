use crate::archive::ArchiveReader;
use directories::ProjectDirs;
use eframe::egui;
use std::fs;
use std::path::{Path, PathBuf};

pub enum DecodedPayload {
    Static(egui::ColorImage),
    Animated(Vec<(egui::ColorImage, std::time::Duration)>),
}

pub struct AnimatedGif {
    pub frames: Vec<(egui::TextureHandle, std::time::Duration)>,
    pub current_frame: usize,
    pub last_frame_time: std::time::Instant,
}

impl Clone for AnimatedGif {
    fn clone(&self) -> Self {
        Self {
            frames: self.frames.clone(),
            current_frame: self.current_frame,
            last_frame_time: self.last_frame_time,
        }
    }
}

pub struct Viewer {
    pub archive: Option<std::sync::Arc<ArchiveReader>>,
    pub current_index: usize,
    pub total_pages: usize,
    pub textures: Vec<egui::TextureHandle>,
    pub cache: std::collections::HashMap<usize, egui::TextureHandle>,
    pub gif_cache: std::collections::HashMap<usize, AnimatedGif>,
    pub two_page_mode: bool,
    pub is_rtl: bool,
    pub single_first_page: bool,
    pub current_path: Option<PathBuf>,
    pub save_history_enabled: bool,
    pub active_gifs: [Option<AnimatedGif>; 2],
    generation: usize,
    in_flight: std::collections::HashSet<(usize, usize)>,
    request_tx: std::sync::mpsc::Sender<(usize, usize, std::sync::Arc<ArchiveReader>)>,
    result_rx: std::sync::mpsc::Receiver<(usize, usize, Result<DecodedPayload, String>)>,
}

fn fix_rot(mut i: image::DynamicImage, b: &[u8]) -> image::DynamicImage {
    if let Ok(e) = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(b)) {
        if let Some(f) = e.get_field(exif::Tag::Orientation, exif::In::PRIMARY) {
            i = match f.value.get_uint(0) {
                Some(2) => i.fliph(),
                Some(3) => i.rotate180(),
                Some(4) => i.flipv(),
                Some(5) => i.rotate90().fliph(),
                Some(6) => i.rotate90(),
                Some(7) => i.rotate270().fliph(),
                Some(8) => i.rotate270(),
                _ => i,
            }
        }
    }
    i
}
fn decode_to_cpu(archive: &ArchiveReader, index: usize) -> Result<DecodedPayload, String> {
    let bytes = archive.read_entry_bytes(index).map_err(|e| e.to_string())?;

    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes))
            .map_err(|e| e.to_string())?;
        let mut frames = Vec::new();

        for frame_res in image::AnimationDecoder::into_frames(decoder) {
            let frame = frame_res.map_err(|e| e.to_string())?;
            let (numer, denom) = frame.delay().numer_denom_ms();
            let delay_ms = numer.checked_div(denom).unwrap_or(100) as u64;
            let delay =
                std::time::Duration::from_millis(if delay_ms == 0 { 100 } else { delay_ms });

            let rgba = frame.into_buffer();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            frames.push((color_image, delay));
        }

        if frames.len() > 1 {
            Ok(DecodedPayload::Animated(frames))
        } else if frames.len() == 1 {
            Ok(DecodedPayload::Static(frames[0].0.clone()))
        } else {
            Err("Empty GIF".to_string())
        }
    } else {
        let dyn_img = fix_rot(
            image::load_from_memory(&bytes).map_err(|e| e.to_string())?,
            &bytes,
        );
        let rgba = dyn_img.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        Ok(DecodedPayload::Static(color_image))
    }
}

impl Viewer {
    pub fn new() -> Self {
        let (is_rtl, two_page_mode, single_first_page, save_history_enabled, _, _) =
            Self::load_settings();
        let (request_tx, request_rx) =
            std::sync::mpsc::channel::<(usize, usize, std::sync::Arc<ArchiveReader>)>();
        let (result_tx, result_rx) =
            std::sync::mpsc::channel::<(usize, usize, Result<DecodedPayload, String>)>();

        std::thread::spawn(move || {
            while let Ok((gen, idx, arch)) = request_rx.recv() {
                let res = decode_to_cpu(&arch, idx);
                let _ = result_tx.send((gen, idx, res));
            }
        });

        Self {
            archive: None,
            current_index: 0,
            total_pages: 0,
            textures: Vec::new(),
            cache: std::collections::HashMap::new(),
            gif_cache: std::collections::HashMap::new(),
            two_page_mode,
            is_rtl,
            single_first_page,
            current_path: None,
            save_history_enabled,
            active_gifs: [None, None],
            generation: 0,
            in_flight: std::collections::HashSet::new(),
            request_tx,
            result_rx,
        }
    }

    fn get_history_path() -> Option<PathBuf> {
        let proj_dirs = ProjectDirs::from("", "", "benzview")?;
        let mut path = proj_dirs.data_local_dir().to_path_buf();
        path.push("history.txt");
        Some(path)
    }

    pub fn load_history() -> Vec<(usize, PathBuf)> {
        let mut path = Self::get_history_path().unwrap_or_default();

        if !path.exists() {
            // Try fallback: ~/.local/share/manga-reader/history.txt
            let home = std::env::var("HOME").ok();
            if let Some(h) = home {
                let mut fallback = PathBuf::from(h);
                fallback.push(".local");
                fallback.push("share");
                fallback.push("manga-reader");
                fallback.push("history.txt");
                if fallback.exists() {
                    path = fallback;
                }
            }
        }

        if !path.exists() {
            return Vec::new();
        }
        let content = fs::read_to_string(path).unwrap_or_default();
        content
            .lines()
            .filter_map(|line| {
                let (idx_str, path_str) = line.split_once('|')?;
                let idx = idx_str.parse::<usize>().ok()?;
                let path = PathBuf::from(path_str);
                if path.exists() {
                    Some((idx, path))
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn save_history(&self) {
        if !self.save_history_enabled {
            return;
        }
        let Some(raw_path) = &self.current_path else {
            return;
        };
        let Some(history_path) = Self::get_history_path() else {
            return;
        };
        let parent = history_path.parent().unwrap_or_else(|| Path::new(""));
        let _ = fs::create_dir_all(parent);

        let mut history = Self::load_history();

        // Remove old entry for same path
        let canon = std::fs::canonicalize(raw_path).unwrap_or_else(|_| raw_path.clone());
        history.retain(|(_, path)| {
            std::fs::canonicalize(path).unwrap_or_else(|_| path.clone()) != canon
        });
        history.insert(0, (self.current_index, canon));
        // Keep 10
        history.truncate(10);

        let content = history
            .iter()
            .map(|(idx, path)| format!("{}|{}", idx, path.to_string_lossy()))
            .collect::<Vec<_>>()
            .join("\n");
        let _ = fs::write(history_path, content);
    }

    fn get_settings_path() -> Option<PathBuf> {
        let proj_dirs = ProjectDirs::from("", "", "benzview")?;
        let mut path = proj_dirs.data_local_dir().to_path_buf();
        path.push("settings.txt");
        Some(path)
    }

    pub fn save_settings(&self, click_to_turn: bool, show_hud: bool) {
        let Some(path) = Self::get_settings_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let content = format!(
            "is_rtl={}
two_page_mode={}
single_first_page={}
save_history_enabled={}
click_to_turn={}
show_hud={}
",
            self.is_rtl,
            self.two_page_mode,
            self.single_first_page,
            self.save_history_enabled,
            click_to_turn,
            show_hud
        );
        let _ = fs::write(path, content);
    }

    pub fn load_settings() -> (bool, bool, bool, bool, bool, bool) {
        let mut is_rtl = true;
        let mut two_page_mode = false;
        let mut single_first_page = true;
        let mut save_history_enabled = true;
        let mut click_to_turn = true;
        let mut show_hud = true;

        if let Some(path) = Self::get_settings_path() {
            if let Ok(content) = fs::read_to_string(path) {
                for line in content.lines() {
                    let Some((key, val)) = line.split_once('=') else {
                        continue;
                    };
                    let val = val.trim();
                    match key.trim() {
                        "is_rtl" => is_rtl = val == "true",
                        "two_page_mode" => two_page_mode = val == "true",
                        "single_first_page" => single_first_page = val == "true",
                        "save_history_enabled" => save_history_enabled = val == "true",
                        "click_to_turn" => click_to_turn = val == "true",
                        "show_hud" => show_hud = val == "true",
                        _ => {}
                    }
                }
            }
        }
        (
            is_rtl,
            two_page_mode,
            single_first_page,
            save_history_enabled,
            click_to_turn,
            show_hud,
        )
    }

    pub fn load(&mut self, path: PathBuf, ctx: &egui::Context) -> Result<(), String> {
        let archive = std::sync::Arc::new(ArchiveReader::new(&path).map_err(|e| e.to_string())?);
        self.total_pages = archive.len();

        // Restore index from history if available
        let mut current_index = archive.initial_index;
        let is_image = path.is_file()
            && path.extension().is_some_and(|ext| {
                let e = ext.to_ascii_lowercase();
                e == "jpg" || e == "jpeg" || e == "png" || e == "webp" || e == "gif" || e == "bmp"
            });

        if !is_image && current_index == 0 {
            let history = if self.save_history_enabled {
                Self::load_history()
            } else {
                Vec::new()
            };
            let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if let Some((idx, _hist_path)) = history
                .iter()
                .find(|(_, p)| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()) == canon)
            {
                current_index = (*idx).min(self.total_pages.saturating_sub(1));
            }
        }
        self.current_index = current_index;

        self.archive = Some(archive);
        self.cache.clear();
        self.gif_cache.clear();
        self.current_path = Some(path);
        self.generation += 1;
        self.in_flight.clear();
        let _ = self.load_texture(ctx);
        self.save_history();
        Ok(())
    }

    pub fn load_texture(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.textures.clear();
        self.active_gifs = [None, None];
        let Some(archive) = self.archive.clone() else {
            return Ok(());
        };
        if self.total_pages == 0 {
            return Ok(());
        }

        ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.current_title()));

        if self.two_page_mode && self.single_first_page && self.current_index == 0 {
            // Cover page: always single page
            let (tex0, anim0) = self.get_or_decode_page(0, ctx)?;
            self.textures.push(tex0);
            self.active_gifs[0] = anim0;
        } else if self.two_page_mode {
            // Two-page mode: load up to two pages
            let (tex0, anim0) = self.get_or_decode_page(self.current_index, ctx)?;
            let is_wide0 = tex0.size()[0] > tex0.size()[1];
            self.textures.push(tex0);
            self.active_gifs[0] = anim0;

            if !is_wide0 && self.current_index + 1 < self.total_pages {
                let (tex1, anim1) = self.get_or_decode_page(self.current_index + 1, ctx)?;
                let is_wide1 = tex1.size()[0] > tex1.size()[1];
                if !is_wide1 {
                    self.textures.push(tex1);
                    self.active_gifs[1] = anim1;
                }
            }
        } else {
            // Single-page mode
            let (tex0, anim0) = self.get_or_decode_page(self.current_index, ctx)?;
            self.textures.push(tex0);
            self.active_gifs[0] = anim0;
        }

        // Pre-load next pages
        let mut preload_indices = Vec::new();
        preload_indices.push(self.current_index.saturating_add(1));
        preload_indices.push(self.current_index.saturating_add(2));
        if self.current_index > 0 {
            preload_indices.push(self.current_index.saturating_sub(1));
        }
        if self.current_index > 1 {
            preload_indices.push(self.current_index.saturating_sub(2));
        }

        for &idx in &preload_indices {
            if idx < self.total_pages
                && !self.cache.contains_key(&idx)
                && !self.in_flight.contains(&(self.generation, idx))
            {
                self.in_flight.insert((self.generation, idx));
                let _ = self
                    .request_tx
                    .send((self.generation, idx, archive.clone()));
            }
        }

        // Prune cache
        self.cache
            .retain(|&idx, _| idx.abs_diff(self.current_index) <= 4);
        self.gif_cache
            .retain(|&idx, _| idx.abs_diff(self.current_index) <= 4);

        Ok(())
    }

    fn get_or_decode_page(
        &mut self,
        index: usize,
        ctx: &egui::Context,
    ) -> Result<(egui::TextureHandle, Option<AnimatedGif>), String> {
        if let Some(tex) = self.cache.get(&index) {
            let anim = self.gif_cache.get(&index).cloned();
            return Ok((tex.clone(), anim));
        }

        let archive = self.archive.as_ref().ok_or("No archive loaded")?;
        let payload = decode_to_cpu(archive, index)?;

        match payload {
            DecodedPayload::Static(color_image) => {
                let tex = ctx.load_texture(
                    format!("page_{}", index),
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                self.cache.insert(index, tex.clone());
                Ok((tex, None))
            }
            DecodedPayload::Animated(frames) => {
                let mut animated_frames = Vec::new();
                for (i, (color_image, delay)) in frames.into_iter().enumerate() {
                    let tex = ctx.load_texture(
                        format!("page_{}_f{}", index, i),
                        color_image,
                        egui::TextureOptions::LINEAR,
                    );
                    animated_frames.push((tex, delay));
                }
                if let Some(first_frame) = animated_frames.first() {
                    self.cache.insert(index, first_frame.0.clone());
                }
                let anim = AnimatedGif {
                    frames: animated_frames,
                    current_frame: 0,
                    last_frame_time: std::time::Instant::now(),
                };
                self.gif_cache.insert(index, anim.clone());
                Ok((anim.frames[0].0.clone(), Some(anim)))
            }
        }
    }

    pub fn poll_decoded(&mut self, ctx: &egui::Context) {
        while let Ok((gen, idx, res)) = self.result_rx.try_recv() {
            self.in_flight.remove(&(gen, idx));
            if gen != self.generation || idx.abs_diff(self.current_index) > 4 {
                continue;
            }
            if let Ok(payload) = res {
                match payload {
                    DecodedPayload::Static(color_image) => {
                        let tex = ctx.load_texture(
                            format!("page_{}", idx),
                            color_image,
                            egui::TextureOptions::LINEAR,
                        );
                        self.cache.insert(idx, tex);
                    }
                    DecodedPayload::Animated(frames) => {
                        let mut animated_frames = Vec::new();
                        for (i, (color_image, delay)) in frames.into_iter().enumerate() {
                            let tex = ctx.load_texture(
                                format!("page_{}_f{}", idx, i),
                                color_image,
                                egui::TextureOptions::LINEAR,
                            );
                            animated_frames.push((tex, delay));
                        }
                        if let Some(first_frame) = animated_frames.first() {
                            self.cache.insert(idx, first_frame.0.clone());
                        }
                        let anim = AnimatedGif {
                            frames: animated_frames,
                            current_frame: 0,
                            last_frame_time: std::time::Instant::now(),
                        };
                        self.gif_cache.insert(idx, anim);
                    }
                }
            }
        }
    }

    pub fn next_page(&mut self, ctx: &egui::Context) {
        if self.total_pages == 0 {
            return;
        }
        let step = if self.two_page_mode {
            self.textures.len().max(1)
        } else {
            1
        };

        if self.current_index + step < self.total_pages {
            self.current_index += step;
            let _ = self.load_texture(ctx);
            self.save_history();
        }
    }

    pub fn prev_page(&mut self, ctx: &egui::Context) {
        if self.total_pages == 0 || self.current_index == 0 {
            return;
        }

        let step = if !self.two_page_mode
            || self.current_index == 1
            || (self.single_first_page && self.current_index == 2)
        {
            1
        } else {
            let cur = self.current_index;
            let mut is_wide = |idx: usize| {
                if !self.cache.contains_key(&idx) && !self.gif_cache.contains_key(&idx) {
                    let _ = self.get_or_decode_page(idx, ctx);
                }
                if let Some(tex) = self.cache.get(&idx) {
                    tex.size()[0] > tex.size()[1]
                } else if let Some(anim) = self.gif_cache.get(&idx) {
                    anim.frames
                        .first()
                        .is_some_and(|(tex, _)| tex.size()[0] > tex.size()[1])
                } else {
                    false
                }
            };

            if is_wide(cur - 1) || is_wide(cur - 2) {
                1
            } else {
                2
            }
        };

        self.current_index = self.current_index.saturating_sub(step);
        let _ = self.load_texture(ctx);
        self.save_history();
    }

    pub fn current_title(&self) -> String {
        let mut title = "BenzView".to_string();
        if let Some(archive) = &self.archive {
            if let Some(name) = archive.get_entry_name(self.current_index) {
                let is_archive = archive.path.is_file()
                    && ["zip", "cbz", "rar", "cbr", "cb7", "7z"].iter().any(|ext| {
                        archive
                            .path
                            .extension()
                            .is_some_and(|e| e.to_ascii_lowercase() == *ext)
                    });

                if is_archive {
                    let archive_name = archive
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    title = format!("BenzView - {} ({})", archive_name, name);
                } else {
                    title = format!("BenzView - {}", name);
                }
            }
        }
        title
    }

    pub fn update_animation(&mut self, ctx: &egui::Context) {
        let mut min_remaining_delay = std::time::Duration::from_secs(3600);
        let mut any_active = false;

        for slot in 0..2 {
            if let Some(ref mut gif) = self.active_gifs[slot] {
                any_active = true;
                let frame_delay = gif.frames[gif.current_frame].1;
                let elapsed = gif.last_frame_time.elapsed();

                if elapsed >= frame_delay {
                    gif.current_frame = (gif.current_frame + 1) % gif.frames.len();
                    gif.last_frame_time = std::time::Instant::now();

                    if slot < self.textures.len() {
                        self.textures[slot] = gif.frames[gif.current_frame].0.clone();
                    }
                }

                let remaining_delay = frame_delay
                    .checked_sub(gif.last_frame_time.elapsed())
                    .unwrap_or(std::time::Duration::ZERO);
                if remaining_delay < min_remaining_delay {
                    min_remaining_delay = remaining_delay;
                }
            }
        }

        if any_active {
            ctx.request_repaint_after(min_remaining_delay);
        }
    }

    pub fn build_image_rgba(
        archive: &ArchiveReader,
        index: usize,
        is_two_page: bool,
        is_rtl: bool,
        rot: u8,
    ) -> Result<(usize, usize, Vec<u8>), String> {
        let b0 = archive.read_entry_bytes(index).map_err(|e| e.to_string())?;
        let p0 = fix_rot(
            image::load_from_memory(&b0).map_err(|e| e.to_string())?,
            &b0,
        )
        .to_rgba8();
        let combined = if is_two_page && index + 1 < archive.len() {
            let b1 = archive
                .read_entry_bytes(index + 1)
                .map_err(|e| e.to_string())?;
            let p1 = fix_rot(
                image::load_from_memory(&b1).map_err(|e| e.to_string())?,
                &b1,
            )
            .to_rgba8();
            let p1_scaled = if p0.height() != p1.height() && p1.height() > 0 {
                let w = ((p1.width() as f32 * (p0.height() as f32 / p1.height() as f32)).round()
                    as u32)
                    .max(1);
                std::borrow::Cow::Owned(image::imageops::resize(
                    &p1,
                    w,
                    p0.height(),
                    image::imageops::FilterType::Lanczos3,
                ))
            } else {
                std::borrow::Cow::Borrowed(&p1)
            };
            let (l, r): (&image::RgbaImage, &image::RgbaImage) = if is_rtl {
                (&*p1_scaled, &p0)
            } else {
                (&p0, &*p1_scaled)
            };
            let mut canvas = image::RgbaImage::new(l.width() + r.width(), p0.height());
            image::imageops::overlay(&mut canvas, l, 0, 0);
            image::imageops::overlay(&mut canvas, r, l.width() as i64, 0);
            canvas
        } else {
            p0
        };
        let out = match rot % 4 {
            1 => image::imageops::rotate90(&combined),
            2 => image::imageops::rotate180(&combined),
            3 => image::imageops::rotate270(&combined),
            _ => combined,
        };
        Ok((out.width() as usize, out.height() as usize, out.into_raw()))
    }
}
