#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use winux_core::{
    AppsTheme, ProfileStore, RiceProfile, TaskbarAutoHide, Wallpaper, WidgetConfig, WindowsAppTheme,
};

#[cfg(windows)]
type ThemeStore = winux_core::RegistryStore;
#[cfg(not(windows))]
type ThemeStore = winux_core::InMemoryStore;
#[cfg(windows)]
type TaskbarStore = winux_core::ShellTaskbar;
#[cfg(not(windows))]
type TaskbarStore = winux_core::InMemoryTaskbar;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Welcome,
    Taskbar,
    Wallpaper,
    Widgets,
    Windows,
    Appearance,
    Profiles,
    Recovery,
}

struct Winux {
    page: Page,
    profile: ProfileStore,
    taskbar: TaskbarAutoHide<TaskbarStore>,
    theme: WindowsAppTheme<ThemeStore>,
    wallpaper: Wallpaper,
    error: String,
    wallpaper_path: String,
    import_path: String,
    export_path: String,
    command_query: String,
    command_open: bool,
    desktop_open: bool,
}

fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Winux")
}

impl Winux {
    fn new() -> Self {
        let dir = data_dir();
        let profile = ProfileStore::open(dir.join("profiles").join("Default.winux"))
            .expect("built-in profile path");
        if !profile.profile_file().exists() {
            let _ = profile.initialize("Default");
        }
        #[cfg(windows)]
        let (store, notify, taskbar_store) = (
            winux_core::RegistryStore,
            Box::new(winux_core::broadcast_theme_change) as Box<dyn Fn()>,
            winux_core::ShellTaskbar,
        );
        #[cfg(not(windows))]
        let (store, notify, taskbar_store) = (
            winux_core::InMemoryStore::new(None),
            Box::new(|| {}) as Box<dyn Fn()>,
            winux_core::InMemoryTaskbar::default(),
        );
        let theme = WindowsAppTheme::new(store, dir.join("apps-theme-backup.json"), notify);
        let taskbar = TaskbarAutoHide::new(taskbar_store, dir.join("taskbar-backup.json"));
        let wallpaper = Wallpaper::new(dir.join("wallpaper-backup.txt"));
        let wallpaper_path = profile
            .load()
            .ok()
            .and_then(|p| p.appearance.wallpaper)
            .unwrap_or_default();
        Self {
            page: Page::Welcome,
            profile,
            taskbar,
            theme,
            wallpaper,
            error: String::new(),
            wallpaper_path,
            import_path: String::new(),
            export_path: String::new(),
            command_query: String::new(),
            command_open: false,
            desktop_open: true,
        }
    }
    fn save_profile(&self, p: &RiceProfile) -> Result<(), String> {
        self.profile.save(p).map_err(|e| e.to_string())
    }
    fn set_taskbar(&mut self, hide: bool) {
        let result = (|| {
            let original = self.profile.load().map_err(|e| e.to_string())?;
            let mut next = original.clone();
            next.taskbar.auto_hide = hide;
            self.save_profile(&next)?;
            if let Err(e) = self.taskbar.apply(hide) {
                let _ = self.save_profile(&original);
                return Err(e.to_string());
            }
            Ok(())
        })();
        self.error = result.err().unwrap_or_default();
    }
    fn apply_wallpaper(&mut self) {
        let result = (|| {
            let original = self.profile.load().map_err(|e| e.to_string())?;
            let mut next = original.clone();
            next.appearance.wallpaper = Some(self.wallpaper_path.clone());
            self.save_profile(&next)?;
            if let Err(e) = self.wallpaper.apply(&self.wallpaper_path) {
                let _ = self.save_profile(&original);
                return Err(e.to_string());
            }
            Ok(())
        })();
        self.error = result.err().unwrap_or_default();
    }
    fn restore_all(&mut self) {
        let a = self.theme.revert().map_err(|e| e.to_string());
        let b = self.taskbar.revert().map_err(|e| e.to_string());
        let c = self.wallpaper.revert().map_err(|e| e.to_string());
        self.error = [a.err(), b.err(), c.err()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n");
    }
    fn page_title(&self) -> &'static str {
        match self.page {
            Page::Welcome => "Getting Started",
            Page::Taskbar => "Taskbar",
            Page::Wallpaper => "Wallpaper",
            Page::Widgets => "Widgets",
            Page::Windows => "Windows",
            Page::Appearance => "Appearance",
            Page::Profiles => "Profiles",
            Page::Recovery => "Recovery",
        }
    }
    fn nav(ui: &mut egui::Ui, selected: &mut Page, page: Page, name: &str) {
        if ui.selectable_label(*selected == page, name).clicked() {
            *selected = page;
        }
    }
    fn group(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::group(ui.style()).show(ui, add);
    }
    fn draw(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("navigation")
            .default_width(210.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                ui.heading("winux");
                ui.label(egui::RichText::new("rice control center").small().weak());
                ui.add_space(16.0);
                ui.separator();
                ui.label(egui::RichText::new("getting started").strong().small());
                Self::nav(ui, &mut self.page, Page::Welcome, "Welcome");
                ui.add_space(12.0);
                ui.separator();
                ui.label(egui::RichText::new("general tweaks").strong().small());
                egui::CollapsingHeader::new("Desktop")
                    .default_open(self.desktop_open)
                    .show(ui, |ui| {
                        Self::nav(ui, &mut self.page, Page::Taskbar, "Taskbar");
                        Self::nav(ui, &mut self.page, Page::Wallpaper, "Wallpaper");
                        Self::nav(ui, &mut self.page, Page::Widgets, "Widgets");
                    });
                Self::nav(ui, &mut self.page, Page::Windows, "Windows");
                ui.add_space(12.0);
                ui.separator();
                Self::nav(ui, &mut self.page, Page::Appearance, "Appearance");
                Self::nav(ui, &mut self.page, Page::Profiles, "Profiles");
                Self::nav(ui, &mut self.page, Page::Recovery, "Recovery");
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        egui::RichText::new(format!("{}", self.profile.root().display()))
                            .small()
                            .weak(),
                    );
                    ui.label("ACTIVE PROFILE");
                });
            });
        egui::TopBottomPanel::top("command_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(self.page_title()).strong());
                ui.separator();
                ui.label(
                    self.profile
                        .load()
                        .map(|p| p.name)
                        .unwrap_or_else(|_| "Profile error".into()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("⌘K  Actions").clicked() {
                        self.command_open = true;
                    }
                });
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(12.0);
            self.show_page(ui);
        });
        if self.command_open {
            egui::Window::new("Quick actions")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, [0.0, 80.0])
                .show(ctx, |ui| {
                    ui.text_edit_singleline(&mut self.command_query);
                    ui.separator();
                    for (name, page) in [
                        ("Open Taskbar", Page::Taskbar),
                        ("Open Wallpaper", Page::Wallpaper),
                        ("Open Widgets", Page::Widgets),
                        ("Open Profiles", Page::Profiles),
                        ("Open Recovery", Page::Recovery),
                    ] {
                        if name
                            .to_lowercase()
                            .contains(&self.command_query.to_lowercase())
                            && ui.selectable_label(false, name).clicked()
                        {
                            self.page = page;
                            self.command_open = false;
                        }
                    }
                    if ui.button("Close").clicked() {
                        self.command_open = false;
                    }
                });
        }
    }
    fn show_page(&mut self, ui: &mut egui::Ui) {
        let title = self.page_title();
        ui.heading(title);
        match self.page {
            Page::Welcome => {
                ui.label(egui::RichText::new("Welcome to Winux.").weak().italics());
                ui.separator();
                ui.label("A focused control center for your Windows rice: one profile, clear actions, and recovery in reach.");
                ui.add_space(8.0);
                Self::group(ui, |ui| {
                    ui.colored_label(egui::Color32::from_rgb(191, 97, 106), "STATUS");
                    ui.label("Winux is in active development. Windows-only changes are unavailable on this computer.");
                });
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    Self::group(ui, |ui| {
                        ui.label("ACTIVE PROFILE");
                        ui.strong(
                            self.profile
                                .load()
                                .map(|p| p.name)
                                .unwrap_or_else(|e| e.to_string()),
                        );
                    });
                    Self::group(ui, |ui| {
                        ui.label("WINDOWS THEME");
                        ui.label(if cfg!(windows) {
                            "Connected"
                        } else {
                            "Unavailable on macOS"
                        });
                    });
                    Self::group(ui, |ui| {
                        ui.label("RECOVERY");
                        ui.label(format!(
                            "{} changes backed up",
                            self.theme.can_revert() as u8
                                + self.taskbar.can_revert() as u8
                                + self.wallpaper.can_revert() as u8
                        ));
                    });
                });
            }
            Page::Taskbar => {
                ui.label(
                    egui::RichText::new("Customize the appearance and behavior of your taskbar.")
                        .weak(),
                );
                ui.separator();
                ui.add_space(8.0);
                ui.heading("position & visibility");
                let mut hide = self.taskbar.current().unwrap_or(false);
                Self::group(ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.label("Taskbar behavior");
                    let selected = if hide {
                        "2. popup on hover"
                    } else {
                        "1. default state"
                    };
                    egui::ComboBox::from_id_salt("taskbar_mode")
                        .selected_text(selected)
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut hide, false, "1. default state");
                            ui.selectable_value(&mut hide, true, "2. popup on hover");
                        });
                    if ui.button("Apply changes").clicked() {
                        self.set_taskbar(hide);
                    }
                    ui.label("Changes are backed up and can be restored.");
                });
                ui.add_space(16.0);
                ui.heading("Animations");
                Self::group(ui, |ui| {
                    ui.label("Configure taskbar transitions.");
                    ui.add_enabled(false, egui::Checkbox::new(&mut false, "Enable animations"));
                    ui.label("Custom taskbar animation is not implemented yet.");
                });
            }
            Page::Wallpaper => {
                ui.label("Customize your desktop background.");
                ui.separator();
                ui.add_space(8.0);
                ui.heading("Gallery");
                Self::group(ui, |ui| {
                    ui.label("Image path");
                    ui.text_edit_singleline(&mut self.wallpaper_path);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(cfg!(windows), egui::Button::new("Apply wallpaper"))
                            .clicked()
                        {
                            self.apply_wallpaper();
                        }
                        if ui
                            .add_enabled(
                                cfg!(windows) && self.wallpaper.can_revert(),
                                egui::Button::new("Restore previous"),
                            )
                            .clicked()
                        {
                            let result = self.wallpaper.revert().map_err(|e| e.to_string());
                            if result.is_ok() {
                                if let Ok(mut p) = self.profile.load() {
                                    p.appearance.wallpaper = None;
                                    let _ = self.profile.save(&p);
                                }
                                self.wallpaper_path.clear();
                            }
                            self.error = result.err().unwrap_or_default();
                        }
                    });
                    ui.label(if cfg!(windows) {
                        "Select a local image path. Original wallpaper is saved for recovery."
                    } else {
                        "Wallpaper changes require Windows."
                    });
                });
                ui.add_space(12.0);
                ui.heading("Effects");
                ui.label("Live wallpaper and parallax are not implemented yet.");
            }
            Page::Widgets => {
                ui.separator();
                ui.label("Manage desktop widgets independently from wallpaper.");
                let mut p = self
                    .profile
                    .load()
                    .unwrap_or_else(|_| RiceProfile::new("Default"));
                let before = p.clone();
                let mut clock = p.widgets.iter().any(|w| w.id == "clock" && w.enabled);
                Self::group(ui, |ui| {
                    ui.label(egui::RichText::new("CLOCK").strong());
                    ui.checkbox(&mut clock, "Enable clock preview");
                    if clock {
                        ui.heading(clock_utc());
                    }
                    ui.label("This preview lives in Winux; floating desktop placement is not implemented.");
                });
                p.widgets.retain(|w| w.id != "clock");
                if clock {
                    p.widgets.push(WidgetConfig {
                        id: "clock".into(),
                        enabled: true,
                    });
                }
                if p != before {
                    if let Err(e) = self.profile.save(&p) {
                        self.error = e.to_string();
                    }
                }
            }
            Page::Windows => {
                ui.label("Windows settings that Winux can safely restore.");
                ui.separator();
                ui.heading("App theme");
                let current = self.theme.current().unwrap_or(AppsTheme::Light);
                let mut dark = current == AppsTheme::Dark;
                Self::group(ui, |ui| {
                    ui.label("Choose light or dark mode for Windows apps.");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut dark, false, "Light");
                        ui.radio_value(&mut dark, true, "Dark");
                    });
                    if ui
                        .add_enabled(cfg!(windows), egui::Button::new("Apply app theme"))
                        .clicked()
                    {
                        let result = self.theme.apply(if dark {
                            AppsTheme::Dark
                        } else {
                            AppsTheme::Light
                        });
                        self.error = result.err().map(|e| e.to_string()).unwrap_or_default();
                    }
                    ui.label(if cfg!(windows) {
                        "The original registry value is backed up before the first change."
                    } else {
                        "Applying this setting requires Windows."
                    });
                });
                ui.add_space(12.0);
                ui.heading("Window Chrome");
                ui.label("Title bars and window buttons are not implemented for other apps.");
                ui.add_space(12.0);
                ui.heading("Animations");
                ui.label("Window open, close, minimize and restore effects are not implemented.");
                ui.add_space(12.0);
                ui.heading("Window Behavior");
                ui.label("Borderless windows and per-app rules are not implemented.");
            }
            Page::Appearance => {
                let mut p = self
                    .profile
                    .load()
                    .unwrap_or_else(|_| RiceProfile::new("Default"));
                let before = p.clone();
                Self::group(ui, |ui| {
                    ui.label("Winux appearance");
                    egui::ComboBox::from_label("Color mode")
                        .selected_text(&p.appearance.mode)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut p.appearance.mode, "system".into(), "System");
                            ui.selectable_value(&mut p.appearance.mode, "light".into(), "Light");
                            ui.selectable_value(&mut p.appearance.mode, "dark".into(), "Dark");
                        });
                    ui.label("Accent color (hex)");
                    ui.text_edit_singleline(&mut p.appearance.accent);
                    if parse_hex(&p.appearance.accent).is_none() {
                        ui.colored_label(egui::Color32::LIGHT_RED, "Use a color such as #4cc2ff.");
                    }
                });
                if p != before {
                    if let Err(e) = self.profile.save(&p) {
                        self.error = e.to_string();
                    }
                }
            }
            Page::Profiles => {
                Self::group(ui, |ui| {
                    ui.label("Portable .winux profile");
                    ui.label(self.profile.root().display().to_string());
                    ui.label("Profile file: rice.toml");
                    ui.horizontal(|ui| {
                        ui.label("Export copy to");
                        ui.text_edit_singleline(&mut self.export_path);
                        if ui.button("Export").clicked() {
                            self.error = copy_profile(&self.profile, &self.export_path);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Import from");
                        ui.text_edit_singleline(&mut self.import_path);
                        if ui.button("Import").clicked() {
                            self.error = import_profile(&self.profile, &self.import_path);
                        }
                    });
                });
            }
            Page::Recovery => {
                ui.label("Restore individual changes or return every supported setting to its saved state.");
                ui.separator();
                ui.label(format!(
                    "Windows app theme backup: {}",
                    if self.theme.can_revert() {
                        "available"
                    } else {
                        "none"
                    }
                ));
                ui.label(format!(
                    "Taskbar backup: {}",
                    if self.taskbar.can_revert() {
                        "available"
                    } else {
                        "none"
                    }
                ));
                ui.label(format!(
                    "Wallpaper backup: {}",
                    if self.wallpaper.can_revert() {
                        "available"
                    } else {
                        "none"
                    }
                ));
                if ui
                    .add_enabled(
                        cfg!(windows)
                            && (self.theme.can_revert()
                                || self.taskbar.can_revert()
                                || self.wallpaper.can_revert()),
                        egui::Button::new("Restore all Windows changes"),
                    )
                    .clicked()
                {
                    self.restore_all();
                }
            }
        }
        if !self.error.is_empty() {
            ui.add_space(12.0);
            ui.colored_label(egui::Color32::from_rgb(210, 80, 90), &self.error);
        }
    }
}

fn clock_utc() -> String {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 60;
    format!("{:02}:{:02} UTC", (n / 60) % 24, n % 60)
}
fn parse_hex(value: &str) -> Option<egui::Color32> {
    let s = value.trim().strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(egui::Color32::from_rgb(r, g, b))
}
fn copy_profile(profile: &ProfileStore, dest: &str) -> String {
    if dest.trim().is_empty() {
        return "Choose an export folder ending in .winux.".into();
    }
    let target = match ProfileStore::open(dest) {
        Ok(p) => p,
        Err(e) => return e.to_string(),
    };
    match profile.load().and_then(|p| target.save(&p)) {
        Ok(()) => "Profile exported.".into(),
        Err(e) => format!("Export failed: {e}"),
    }
}
fn import_profile(profile: &ProfileStore, src: &str) -> String {
    let path = PathBuf::from(src);
    let input = if path.is_dir() {
        path.join("rice.toml")
    } else {
        path
    };
    match std::fs::read_to_string(input) {
        Ok(text) => match toml::from_str::<RiceProfile>(&text) {
            Ok(p) => match profile.save(&p) {
                Ok(()) => "Profile imported.".into(),
                Err(e) => format!("Import failed: {e}"),
            },
            Err(e) => format!("Invalid profile: {e}"),
        },
        Err(e) => format!("Import failed: {e}"),
    }
}

impl eframe::App for Winux {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_secs(30));
        let profile = self.profile.load().ok();
        let dark = profile
            .as_ref()
            .map(|p| p.appearance.mode != "light")
            .unwrap_or(true);
        let mut visuals = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        if let Some(accent) = profile
            .as_ref()
            .and_then(|p| parse_hex(&p.appearance.accent))
        {
            visuals.selection.bg_fill = accent;
            visuals.widgets.active.bg_fill = accent;
        }
        visuals.panel_fill = if dark {
            egui::Color32::from_rgb(18, 18, 24)
        } else {
            egui::Color32::from_rgb(242, 243, 247)
        };
        visuals.window_fill = if dark {
            egui::Color32::from_rgb(24, 24, 32)
        } else {
            egui::Color32::from_rgb(250, 250, 252)
        };
        ctx.set_visuals(visuals);
        self.draw(ctx);
    }
}

fn main() -> eframe::Result<()> {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "0xProto".into(),
        egui::FontData::from_static(include_bytes!("../assets/fonts/0xproto.ttf")).into(),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "0xProto".into());
    }
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = egui::Color32::from_rgb(18, 18, 24);
    visuals.window_fill = egui::Color32::from_rgb(24, 24, 32);
    visuals.override_text_color = Some(egui::Color32::from_rgb(230, 230, 240));
    visuals.selection.bg_fill = egui::Color32::from_rgb(0, 104, 135);
    visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(18, 18, 24);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(30, 30, 38);
    let mut style = egui::Style::default();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1378.0, 768.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "winux . . .",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_fonts(fonts);
            cc.egui_ctx.set_style(style);
            Ok(Box::new(Winux::new()))
        }),
    )
}
