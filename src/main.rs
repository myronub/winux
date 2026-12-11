#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use winux_core::{
    AppsTheme, ProfileStore, RiceProfile, TaskbarAutoHide, Wallpaper, WidgetConfig,
    WindowRuleConfig, WindowsAppTheme,
};
#[cfg(any(windows, test))]
use winux_engine::settings::EngineSettings;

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
    rule_pattern: String,
    rule_match_field: String,
    rule_float: bool,
    rule_borderless: bool,
    #[cfg(windows)]
    window_engine: Option<winux_engine::win::EngineHandle>,
}

fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Winux")
}

fn load_profile(profile: &ProfileStore) -> Result<RiceProfile, String> {
    profile.load().map_err(|e| e.to_string())
}

#[cfg(any(windows, test))]
fn settings_for_profile(profile: &RiceProfile) -> Result<EngineSettings, String> {
    let accent = profile.appearance.accent.trim();
    if accent.contains('\n') || accent.contains('\r') {
        return Err("accent color cannot contain a newline".into());
    }
    let mut text = format!(
        "general {{\n titlebar_colors = {}\n active_border = {accent}\n inactive_border = #444444\n}}\n\
         animations {{\n enabled = {}\n}}\n\
         bind = ALT, T, tile\nbind = ALT SHIFT, T, untile\nbind = ALT SHIFT, E, quit\n",
        profile.window_manager.style_titlebars,
        profile.window_manager.animate_tiling
    );
    for rule in &profile.window_manager.rules {
        if rule.pattern.trim().is_empty()
            || rule.pattern.contains('\n')
            || rule.pattern.contains('\r')
        {
            return Err("window rule patterns must be non-empty and on one line".into());
        }
        let selector = format!("{}:{}", rule.match_field, rule.pattern.trim());
        if rule.float {
            text.push_str(&format!("windowrule = float, {selector}\n"));
        }
        if rule.borderless {
            text.push_str(&format!("windowrule = borderless, {selector}\n"));
        }
    }
    let config = winux_core::Config::parse(&text).map_err(|e| e.to_string())?;
    EngineSettings::from_config(&config).map_err(|errors| errors.join("\n"))
}

impl Winux {
    fn new() -> Self {
        let dir = data_dir();
        let profile = ProfileStore::open(dir.join("profiles").join("Default.winux"))
            .expect("built-in profile path");
        let mut error = String::new();
        if !profile.profile_file().exists() {
            if let Err(e) = profile.initialize("Default") {
                error = e.to_string();
            }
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
        let wallpaper_path = match load_profile(&profile) {
            Ok(p) => p.appearance.wallpaper.unwrap_or_default(),
            Err(e) => {
                if error.is_empty() {
                    error = e.to_string();
                }
                String::new()
            }
        };
        Self {
            page: Page::Welcome,
            profile,
            taskbar,
            theme,
            wallpaper,
            error,
            wallpaper_path,
            import_path: String::new(),
            export_path: String::new(),
            command_query: String::new(),
            command_open: false,
            desktop_open: true,
            rule_pattern: String::new(),
            rule_match_field: "class".into(),
            rule_float: true,
            rule_borderless: false,
            #[cfg(windows)]
            window_engine: None,
        }
    }
    fn save_profile(&self, p: &RiceProfile) -> Result<(), String> {
        self.profile.save(p).map_err(|e| e.to_string())
    }
    fn set_taskbar(&mut self, hide: bool) {
        if !cfg!(windows) {
            self.error = "Taskbar changes require Windows.".into();
            return;
        }
        let result = (|| {
            let original = self.profile.load().map_err(|e| e.to_string())?;
            let mut next = original.clone();
            next.taskbar.auto_hide = hide;
            self.save_profile(&next)?;
            if let Err(e) = self.taskbar.apply(hide) {
                return Err(match self.save_profile(&original) {
                    Ok(()) => e.to_string(),
                    Err(rollback) => format!("{e}; also failed to restore the previous profile: {rollback}"),
                });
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
                return Err(match self.save_profile(&original) {
                    Ok(()) => e.to_string(),
                    Err(rollback) => format!("{e}; also failed to restore the previous profile: {rollback}"),
                });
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
    fn toggle_window_engine(&mut self, profile: &RiceProfile) {
        #[cfg(windows)]
        {
            if let Some(engine) = self.window_engine.as_mut() {
                match engine.stop() {
                    Ok(()) => {
                        self.window_engine = None;
                        self.error.clear();
                    }
                    Err(error) => self.error = error,
                }
                return;
            }
            match settings_for_profile(profile).and_then(|settings| {
                winux_engine::win::EngineHandle::start(settings)
            }) {
                Ok(engine) => {
                    self.window_engine = Some(engine);
                    self.error.clear();
                }
                Err(error) => self.error = error,
            }
        }
        #[cfg(not(windows))]
        {
            let _ = profile;
            self.error = "Window management requires Windows.".into();
        }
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
                let (mut hide, taskbar_error) = match self.taskbar.current() {
                    Ok(hide) => (hide, None),
                    Err(e) => (false, Some(e.to_string())),
                };
                let taskbar_available = cfg!(windows) && taskbar_error.is_none();
                if let Some(error) = taskbar_error {
                    self.error = error;
                }
                Self::group(ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.add_enabled_ui(taskbar_available, |ui| {
                        ui.label("Taskbar behavior");
                        let selected = if hide { "2. popup on hover" } else { "1. default state" };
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
                    if !cfg!(windows) {
                        ui.label("Taskbar changes require Windows.");
                    }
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
                            match self.wallpaper.revert() {
                                Ok(()) => match self.profile.load() {
                                    Ok(mut p) => {
                                        p.appearance.wallpaper = None;
                                        self.error = match self.profile.save(&p) {
                                            Ok(()) => String::new(),
                                            Err(e) => e.to_string(),
                                        };
                                        self.wallpaper_path.clear();
                                    }
                                    Err(e) => self.error = e.to_string(),
                                },
                                Err(e) => self.error = e.to_string(),
                            }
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
                match load_profile(&self.profile) {
                    Ok(mut p) => {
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
                            p.widgets.push(WidgetConfig { id: "clock".into(), enabled: true });
                        }
                        if p != before {
                            if let Err(e) = self.profile.save(&p) {
                                self.error = e.to_string();
                            }
                        }
                    }
                    Err(e) => self.error = e.to_string(),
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
                match load_profile(&self.profile) {
                    Ok(mut p) => {
                        let before = p.clone();
                        ui.heading("Window Chrome");
                        Self::group(ui, |ui| {
                            ui.checkbox(
                                &mut p.window_manager.style_titlebars,
                                "Color native title bars and borders",
                            );
                            ui.label("Uses the profile accent color. Native Windows buttons are preserved.");
                        });
                        ui.add_space(12.0);
                        ui.heading("Animations");
                        Self::group(ui, |ui| {
                            ui.checkbox(
                                &mut p.window_manager.animate_tiling,
                                "Animate tiling layout moves",
                            );
                            ui.label("Other apps control their own open, close, minimize and restore transitions.");
                        });
                        ui.add_space(12.0);
                        ui.heading("Window Behavior");
                        Self::group(ui, |ui| {
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("rule_match_field")
                                    .selected_text(&self.rule_match_field)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut self.rule_match_field, "class".into(), "Window class");
                                        ui.selectable_value(&mut self.rule_match_field, "title".into(), "Title contains");
                                    });
                                ui.text_edit_singleline(&mut self.rule_pattern);
                            });
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut self.rule_float, "Float");
                                ui.checkbox(&mut self.rule_borderless, "Borderless");
                                if ui.button("Add rule").clicked() {
                                    if self.rule_pattern.trim().is_empty()
                                        || (!self.rule_float && !self.rule_borderless)
                                    {
                                        self.error = "Enter a match pattern and select at least one rule action.".into();
                                    } else {
                                        p.window_manager.rules.push(WindowRuleConfig {
                                            match_field: self.rule_match_field.clone(),
                                            pattern: self.rule_pattern.trim().to_string(),
                                            float: self.rule_float,
                                            borderless: self.rule_borderless,
                                        });
                                        self.rule_pattern.clear();
                                    }
                                }
                            });
                            let mut remove = None;
                            for (index, rule) in p.window_manager.rules.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let actions = match (rule.float, rule.borderless) {
                                        (true, true) => "float + borderless",
                                        (true, false) => "float",
                                        (false, true) => "borderless",
                                        (false, false) => "no action",
                                    };
                                    ui.label(format!(
                                        "{}:{} — {actions}",
                                        rule.match_field, rule.pattern
                                    ));
                                    if ui.small_button("Remove").clicked() {
                                        remove = Some(index);
                                    }
                                });
                            }
                            if let Some(index) = remove {
                                p.window_manager.rules.remove(index);
                            }
                        });
                        let profile_saved = if p != before {
                            match self.profile.save(&p) {
                                Ok(()) => true,
                                Err(e) => {
                                    self.error = e.to_string();
                                    false
                                }
                            }
                        } else {
                            true
                        };
                        ui.add_space(8.0);
                        #[cfg(windows)]
                        let running = self.window_engine.is_some();
                        #[cfg(not(windows))]
                        let running = false;
                        if ui
                            .add_enabled(
                                cfg!(windows) && profile_saved,
                                egui::Button::new(if running {
                                    "Stop window management and restore"
                                } else {
                                    "Start window management"
                                }),
                            )
                            .clicked()
                        {
                            self.toggle_window_engine(&p);
                        }
                        #[cfg(windows)]
                        if running {
                            let (tile_now, restore_now) = ui
                                .horizontal(|ui| {
                                    (
                                        ui.button("Tile now").clicked(),
                                        ui.button("Restore windows").clicked(),
                                    )
                                })
                                .inner;
                            if let Some(engine) = self.window_engine.as_ref() {
                                let result = if tile_now {
                                    engine.tile_now()
                                } else if restore_now {
                                    engine.untile_now()
                                } else {
                                    Ok(())
                                };
                                if let Err(error) = result {
                                    self.error = error;
                                }
                            }
                        }
                        if running && p != before {
                            ui.label("Stop and restart window management to apply profile changes.");
                        }
                        ui.label(if cfg!(windows) {
                            "Managed only while this app is open. Hotkeys: Alt+T to tile; Alt+Shift+T to untile."
                        } else {
                            "Window management requires Windows."
                        });
                    }
                    Err(e) => self.error = e,
                }
            }
            Page::Appearance => match load_profile(&self.profile) {
                Ok(mut p) => {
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
                Err(e) => self.error = e.to_string(),
            },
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

fn mode_is_dark(mode: &str, system_theme: Option<egui::Theme>) -> bool {
    match mode {
        "light" => false,
        "dark" => true,
        _ => system_theme.map(|theme| theme == egui::Theme::Dark).unwrap_or(true),
    }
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
        let mode = profile
            .as_ref()
            .map(|p| p.appearance.mode.as_str())
            .unwrap_or("system");
        let dark = mode_is_dark(mode, ctx.system_theme());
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_PROFILE: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn explicit_modes_override_the_system_theme() {
        assert!(!mode_is_dark("light", Some(egui::Theme::Dark)));
        assert!(mode_is_dark("dark", Some(egui::Theme::Light)));
    }

    #[test]
    fn system_mode_follows_the_os_theme_with_a_dark_fallback() {
        assert!(!mode_is_dark("system", Some(egui::Theme::Light)));
        assert!(mode_is_dark("system", Some(egui::Theme::Dark)));
        assert!(mode_is_dark("system", None));
    }

    #[test]
    fn invalid_profile_is_reported_without_being_replaced() {
        let path = std::env::temp_dir().join(format!(
            "winux-invalid-profile-{}-{}.winux",
            std::process::id(),
            NEXT_PROFILE.fetch_add(1, Ordering::Relaxed)
        ));
        let profile = ProfileStore::open(path.clone()).unwrap();
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(profile.profile_file(), "not valid toml = [").unwrap();

        assert!(load_profile(&profile).is_err());
        assert_eq!(
            std::fs::read_to_string(profile.profile_file()).unwrap(),
            "not valid toml = ["
        );
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn window_profile_options_produce_valid_engine_settings() {
        let mut profile = RiceProfile::new("Test");
        profile.window_manager.animate_tiling = true;
        profile.window_manager.rules.push(WindowRuleConfig {
            match_field: "title".into(),
            pattern: "Spotify".into(),
            float: false,
            borderless: true,
        });

        let settings = settings_for_profile(&profile).unwrap();

        assert!(settings.animate_tiling);
        assert_eq!(settings.window_rules.len(), 1);
        assert!(settings.window_rules[0].borderless);
    }
}
