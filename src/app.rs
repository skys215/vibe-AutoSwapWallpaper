use crate::{
    config::{validate_schedule, Config, DisplaySchedule, RestoreOnExit, Schedule},
    wallpaper,
};
use anyhow::Result;
use eframe::egui;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

pub fn run() -> Result<()> {
    let config = Arc::new(Mutex::new(Config::load()?));
    let worker_config = Arc::clone(&config);
    thread::spawn(move || scheduler_loop(worker_config));
    let _tray = crate::tray::create();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "AutoSwapWallpaper",
        options,
        Box::new(move |cc| {
            configure_chinese_font(&cc.egui_ctx);
            Box::new(App::new(config))
        }),
    )
    .map_err(|e| anyhow::anyhow!(e.to_string()))
}

fn configure_chinese_font(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyhbd.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    let Some(path) = candidates
        .iter()
        .find(|path| std::path::Path::new(path).is_file())
    else {
        return;
    };
    let Ok(data) = std::fs::read(path) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("windows-chinese".into(), egui::FontData::from_owned(data));
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "windows-chinese".into());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "windows-chinese".into());
    ctx.set_fonts(fonts);
}

fn scheduler_loop(config: Arc<Mutex<Config>>) {
    loop {
        let now = chrono::Local::now();
        if let Ok(c) = config.lock() {
            if c.enabled {
                if let Some(schedule) = c.active_schedule().and_then(|s| {
                    s.schedules.iter().find(|s| {
                        s.time == now.format("%H:%M").to_string() && validate_schedule(s).is_none()
                    })
                }) {
                    if let Some(id) = c.target_display_ids.first() {
                        let _ = wallpaper::set(id, std::path::Path::new(&schedule.image));
                    }
                }
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
}

struct App {
    config: Arc<Mutex<Config>>,
    displays: Vec<wallpaper::DisplayInfo>,
    status: String,
    clock: String,
    images: HashMap<String, Result<egui::TextureHandle, String>>,
    preview: Option<String>,
}

fn compact_path(path: &str) -> String {
    const WIDTH: usize = 40;
    if path.chars().count() <= WIDTH {
        return path.into();
    }
    let filename = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let length = filename.chars().count();
    if length > WIDTH - 10 {
        if length <= WIDTH {
            return filename.into();
        }
        return format!(
            "...{}",
            filename
                .chars()
                .skip(length - (WIDTH - 3))
                .collect::<String>()
        );
    }
    let prefix: String = path.chars().take((WIDTH - 3 - length).min(10)).collect();
    format!("{prefix}...{filename}")
}

fn load_preview(ctx: &egui::Context, path: &str) -> Result<egui::TextureHandle, String> {
    let image = image::open(path).map_err(|e| format!("图片无法预览：{e}"))?;
    // shortcut: 预览最长边限制为 1600 像素，需要原图缩放查看时再加载全尺寸纹理。
    let image = image.thumbnail(1600, 1600).to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Ok(ctx.load_texture(
        path,
        egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
        egui::TextureOptions::LINEAR,
    ))
}

impl App {
    fn new(config: Arc<Mutex<Config>>) -> Self {
        Self {
            config,
            displays: wallpaper::displays().unwrap_or_default(),
            status: String::new(),
            clock: chrono::Local::now().format("%H:%M:%S").to_string(),
            images: HashMap::new(),
            preview: None,
        }
    }
    fn ensure_display_schedule(c: &mut Config, id: &str) {
        if !c.display_schedules.iter().any(|s| s.display_id == id) {
            c.display_schedules.push(DisplaySchedule {
                display_id: id.into(),
                schedules: vec![Schedule {
                    time: "08:00".into(),
                    image: String::new(),
                }],
            });
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.clock = chrono::Local::now().format("%H:%M:%S").to_string();
        let mut visible_images = HashSet::new();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("AutoSwapWallpaper");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.heading(&self.clock);
                });
            });
            let mut changed = false;
            if let Ok(mut c) = self.config.lock() {
                ui.horizontal(|ui| {
                    ui.label("目标显示器:");
                    let mut selected = c.target_display_ids.first().cloned().unwrap_or_default();
                    egui::ComboBox::from_id_source("display")
                        .selected_text(if selected.is_empty() {
                            "请选择"
                        } else {
                            &selected
                        })
                        .show_ui(ui, |ui| {
                            for d in &self.displays {
                                if ui
                                    .selectable_value(&mut selected, d.id.clone(), &d.name)
                                    .clicked()
                                {
                                    changed = true;
                                }
                            }
                        });
                    if changed {
                        c.target_display_ids = vec![selected.clone()];
                        Self::ensure_display_schedule(&mut c, &selected);
                        if let Err(e) = c.save_original_if_missing(&selected) {
                            self.status = e.to_string();
                        }
                    }
                });
                ui.separator();
                let target_id = c.target_display_ids.first().cloned();
                if let Some(group) = c.active_schedule_mut() {
                    ui.label("每天循环的壁纸计划");
                    let mut remove = None;
                    let can_remove = group.schedules.len() > 1;
                    for (i, item) in group.schedules.iter_mut().enumerate() {
                        ui.push_id(i, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut item.time).desired_width(70.0),
                                );
                                let mut ready = false;
                                if item.image.is_empty() {
                                    ui.add_sized([96.0, 54.0], egui::Label::new("未选择图片"));
                                } else {
                                    visible_images.insert(item.image.clone());
                                    match self
                                        .images
                                        .entry(item.image.clone())
                                        .or_insert_with(|| load_preview(ctx, &item.image))
                                    {
                                        Ok(texture) => {
                                            let size = texture.size_vec2();
                                            let scale = (96.0 / size.x).min(54.0 / size.y);
                                            ui.add(
                                                egui::Image::new(&*texture)
                                                    .fit_to_exact_size(size * scale),
                                            );
                                            ready = true;
                                        }
                                        Err(error) => {
                                            ui.add_sized(
                                                [96.0, 54.0],
                                                egui::Label::new("预览失败"),
                                            )
                                            .on_hover_text(error.as_str());
                                        }
                                    }
                                }
                                if ui.add_enabled(ready, egui::Button::new("预览")).clicked() {
                                    self.preview = Some(item.image.clone());
                                }
                                let mut display_path = compact_path(&item.image);
                                ui.add_sized(
                                    [240.0, ui.spacing().interact_size.y],
                                    egui::TextEdit::singleline(&mut display_path)
                                        .interactive(false)
                                        .hint_text("未选择图片"),
                                )
                                .on_hover_text(&item.image);
                                if ui.button("选择图片").clicked() {
                                    if let Some(path) = rfd::FileDialog::new().pick_file() {
                                        self.images.remove(&item.image);
                                        item.image = path.display().to_string();
                                    }
                                }
                                if ui.button("删除").clicked() && can_remove {
                                    remove = Some(i);
                                }
                                if ui.button("立即切换壁纸").clicked() {
                                    if let Some(id) = target_id.as_deref() {
                                        let diagnosis =
                                            wallpaper::diagnose(id, Path::new(&item.image));
                                        match wallpaper::set(id, Path::new(&item.image)) {
                                            Ok(()) => {
                                                self.status = format!(
                                                    "已请求切换：{}。诊断：{}（无需管理员权限）",
                                                    item.time, diagnosis
                                                )
                                            }
                                            Err(e) => {
                                                self.status =
                                                    format!("切换失败：{}。诊断：{}", e, diagnosis)
                                            }
                                        }
                                    } else {
                                        self.status = "请先选择目标显示器".into();
                                    }
                                }
                            });
                        });
                        if let Some(error) = validate_schedule(item) {
                            if !item.image.is_empty() {
                                ui.colored_label(
                                    egui::Color32::RED,
                                    format!("{}：{}", item.time, error),
                                );
                            }
                        }
                    }
                    if let Some(i) = remove {
                        group.schedules.remove(i);
                    }
                    if ui.button("添加时间").clicked() {
                        group.schedules.push(Schedule {
                            time: "12:00".into(),
                            image: String::new(),
                        });
                    }
                } else {
                    ui.label("请先选择目标显示器");
                }
                ui.separator();
                let was_enabled = c.enabled;
                ui.checkbox(&mut c.enabled, "启用定时切换");
                if !was_enabled && c.enabled {
                    if let Some(id) = c.target_display_ids.first().cloned() {
                        if let Err(e) = c.save_original_if_missing(&id) {
                            self.status = e.to_string();
                            c.enabled = false;
                        }
                    }
                }
                ui.checkbox(&mut c.autostart, "开机自启动");
                ui.horizontal(|ui| {
                    if ui.button("恢复原壁纸").clicked() {
                        if let Some(id) = c.target_display_ids.first() {
                            if let Some(original) =
                                c.original_wallpapers.iter().find(|x| &x.display_id == id)
                            {
                                match wallpaper::set(id, std::path::Path::new(&original.wallpaper))
                                {
                                    Ok(()) => self.status = "已恢复原壁纸".into(),
                                    Err(e) => self.status = e.to_string(),
                                }
                            }
                        }
                    }
                    if ui.button("保存").clicked() {
                        changed = true;
                        self.status = "正在保存...".into();
                    }
                });
                if changed {
                    let result = wallpaper::autostart(c.autostart).and_then(|_| c.save());
                    self.status = match result {
                        Ok(()) => "保存成功，设置已生效".into(),
                        Err(e) => format!("保存失败：{}", e),
                    };
                }
            }
            if !self.status.is_empty() {
                ui.label(&self.status);
            }
        });
        if let Some(path) = self.preview.clone() {
            let mut open = true;
            egui::Window::new("壁纸预览")
                .open(&mut open)
                .default_width(800.0)
                .show(ctx, |ui| {
                    visible_images.insert(path.clone());
                    match self
                        .images
                        .entry(path.clone())
                        .or_insert_with(|| load_preview(ctx, &path))
                    {
                        Ok(texture) => {
                            let available = egui::vec2(
                                ui.available_width().max(1.0),
                                (ctx.screen_rect().height() - 140.0).max(1.0),
                            );
                            let size = texture.size_vec2();
                            let scale = (available.x / size.x).min(available.y / size.y).min(1.0);
                            ui.add(egui::Image::new(&*texture).fit_to_exact_size(size * scale));
                        }
                        Err(error) => {
                            ui.colored_label(egui::Color32::RED, error.as_str());
                        }
                    }
                });
            if !open {
                self.preview = None;
            }
        }
        self.images.retain(|path, _| visible_images.contains(path));
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let Ok(mut c) = self.config.lock() else {
            return;
        };
        let restore = match c.restore_on_exit {
            RestoreOnExit::Restore => true,
            RestoreOnExit::Keep => false,
            RestoreOnExit::Ask => {
                let restore = wallpaper::confirm(
                    "退出 AutoSwapWallpaper",
                    "是否恢复为启用定时切换前的原壁纸？",
                );
                let never_ask = wallpaper::confirm("退出提示", "以后退出时不再询问？");
                if never_ask {
                    c.restore_on_exit = if restore {
                        RestoreOnExit::Restore
                    } else {
                        RestoreOnExit::Keep
                    };
                }
                restore
            }
        };
        if restore {
            if let Some(id) = c.target_display_ids.first() {
                if let Some(original) = c.original_wallpapers.iter().find(|x| &x.display_id == id) {
                    let _ = wallpaper::set(id, std::path::Path::new(&original.wallpaper));
                }
            }
        }
        let _ = c.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_paths_keep_filenames_and_respect_character_limit() {
        assert_eq!(compact_path(r"C:\图片\壁纸.jpg"), r"C:\图片\壁纸.jpg");
        let path = format!("C:\\{}\\壁纸.jpg", "目录".repeat(30));
        let short = compact_path(&path);
        assert!(short.starts_with(&path.chars().take(10).collect::<String>()));
        assert!(short.ends_with("...壁纸.jpg"));
        let name = format!("{}.jpg", "图".repeat(28));
        assert_eq!(compact_path(&format!("C:\\long-directory\\{name}")), name);
        let name = format!("{}.png", "图".repeat(60));
        let short = compact_path(&format!("C:\\{name}"));
        assert_eq!(short.chars().count(), 40);
        assert!(short.starts_with("..."));
        assert!(short.ends_with(".png"));
        for length in 0..80 {
            let path = format!("C:\\{}\\{}.jpg", "目录".repeat(30), "图".repeat(length));
            assert!(compact_path(&path).chars().count() <= 40);
        }
    }
}
