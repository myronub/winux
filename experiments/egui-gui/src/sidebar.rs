
use eframe::egui;
use crate::func::taskbar::state::{self, TaskbarMode};

// ============================================================
// PAGES
// ============================================================

#[derive(PartialEq, Clone, Copy)]
enum Page {
    GettingStarted,
    Taskbar,
    Wallpaper,
    Widgets,
    Windows,
}

// ============================================================
// TASKBAR OPTIONS
// ============================================================

#[derive(PartialEq, Clone, Copy)]


// ============================================================
// SIDEBAR STATE
// ============================================================

pub struct Sidebar {
    current_page: Page,
    taskbar_mode: TaskbarMode,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            current_page: Page::GettingStarted,
            taskbar_mode: TaskbarMode::Default,
        }
    }
}

// ============================================================
// NAVIGATION
// ============================================================

impl Sidebar {
    pub fn show_sidebar(&mut self, ctx: &egui::Context) {

        // SIDEBAR
        egui::SidePanel::left("sidebar")
            .default_width(210.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.add_space(8.0);

                ui.heading("winux");
                ui.label(
                    egui::RichText::new("info")
                        .small()
                        .weak()
                );

                ui.add_space(16.0);
                ui.separator();

                // GETTING STARTED
                ui.label(
                    egui::RichText::new("getting started")
                        .strong()
                        .small()
                );

                if ui.selectable_label(
                    self.current_page == Page::GettingStarted,
                    "Welcome"
                ).clicked() {
                    self.current_page = Page::GettingStarted;
                }

                ui.add_space(12.0);
                ui.separator();

                // GENERAL TWEAKS
                ui.label(
                    egui::RichText::new("general tweaks")
                        .strong()
                        .small()
                );

                egui::CollapsingHeader::new("Desktop")
                    .default_open(true)
                    .show(ui, |ui| {
                        if ui.selectable_label(
                            self.current_page == Page::Taskbar,
                            "Taskbar"
                        ).clicked() {
                            self.current_page = Page::Taskbar;
                        }

                        if ui.selectable_label(
                            self.current_page == Page::Wallpaper,
                            "Wallpaper"
                        ).clicked() {
                            self.current_page = Page::Wallpaper;
                        }

                        if ui.selectable_label(
                            self.current_page == Page::Widgets,
                            "Widgets"
                        ).clicked() {
                            self.current_page = Page::Widgets;
                        }
                    });

                if ui.selectable_label(
                    self.current_page == Page::Windows,
                    "Windows"
                ).clicked() {
                    self.current_page = Page::Windows;
                }
            });

        // MAIN CONTENT
        egui::CentralPanel::default().show(ctx, |ui| {

            // WINDOW DRAGGING
            let response = ui.interact(
                ui.max_rect(),
                ui.id().with("window_drag"),
                egui::Sense::click_and_drag(),
            );

            if response.drag_started() {
                ctx.send_viewport_cmd(
                    egui::ViewportCommand::StartDrag
                );
            }

            // PAGE ROUTING
            match self.current_page {
                Page::GettingStarted => self.show_getting_started(ui),
                Page::Taskbar => self.show_taskbar(ui),
                Page::Wallpaper => self.show_wallpaper(ui),
                Page::Widgets => self.show_widgets(ui),
                Page::Windows => self.show_windows(ui),
            }
        });
    }
}

// ============================================================
// DOCUMENTATION PAGES
// ============================================================

impl Sidebar {

    fn show_getting_started(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);

        ui.heading("Getting Started");
        ui.label(
            egui::RichText::new("Welcome to Winux.")
                .weak()
                .italics()
        );

        ui.separator();

        ui.add_space(8.0);

        ui.label(
            "Hey! Welcome to Winux, hopefully the only customization app you'll need."
        );

        ui.add_space(8.0);

        ui.label(
            "Good news: everything you like about other apps is here, all-in-one! \
            Bad news: I have no idea what I'm doing whatsoever, so bear with development times."
        );

        ui.add_space(16.0);

        ui.group(|ui| {
            ui.colored_label(
                egui::Color32::from_rgb(191, 97, 106),
                "WARNING"
            );

            ui.label(
                "Some scripts may make your PC a fucking mess. \
                Until you see that little 'alpha' tag in the releases, \
                don't fully trust this app with your life."
            );
        });

        ui.add_space(12.0);

        ui.label(
            "Welp, not much more to say. Check the different sections \
            and see what you can do :)"
        );
    }

    // --------------------------------------------------------

    fn show_taskbar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);

        ui.heading("Taskbar");
        ui.label(
            egui::RichText::new("Customize the appearance and behavior of your taskbar.")
                .weak()
        );

        ui.separator();
        ui.add_space(12.0);

        // POSITION & VISIBILITY
        ui.heading("position & visibility");

        ui.group(|ui| {
            ui.label("Taskbar behavior");

            egui::ComboBox::from_id_salt("taskbar_mode")
                .selected_text(match self.taskbar_mode {
                    TaskbarMode::Default => "1. default state",
                    TaskbarMode::HoverPopup => "2. popup on hover",
                    TaskbarMode::Hidden => "3. completely hidden",
                })
                .width(220.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.taskbar_mode,
                        TaskbarMode::Default,
                        "1. default state"
                    );

                    ui.selectable_value(
                        &mut self.taskbar_mode,
                        TaskbarMode::HoverPopup,
                        "2. popup on hover"
                    );

                    ui.selectable_value(
                        &mut self.taskbar_mode,
                        TaskbarMode::Hidden,
                        "3. completely hidden"
                    );
                });

            

            ui.add_space(8.0);

            if ui.button("Apply changes").clicked() {
                state::apply_taskbar_mode(self.taskbar_mode);
            }
        });

        ui.add_space(16.0);

        // ANIMATIONS
        ui.heading("Animations");

        ui.group(|ui| {
            ui.label("Configure taskbar transitions.");

            ui.checkbox(
                &mut true,
                "Enable animations"
            );
        });
    }

    // --------------------------------------------------------

    fn show_wallpaper(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.heading("Wallpaper");
        ui.separator();

        ui.label("Customize your desktop background.");
        ui.add_space(12.0);

        ui.heading("Gallery");
        ui.label("Wallpaper collection and transitions.");

        ui.heading("Effects");
        ui.label("Live wallpaper and parallax.");
    }

    // --------------------------------------------------------

    fn show_widgets(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.heading("Widgets");
        ui.separator();

        ui.label("Manage desktop widgets independently from wallpaper.");
    }

    // --------------------------------------------------------

    fn show_windows(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.heading("Windows");
        ui.separator();

        ui.heading("Window Chrome");
        ui.label("Customize title bars and window buttons.");

        ui.add_space(12.0);

        ui.heading("Animations");
        ui.label("Smoke, wobble, burn and other animations.");

        ui.add_space(12.0);

        ui.heading("Window Behavior");
        ui.label("Borderless windows.");
    }
}

// ============================================================
// TASKBAR FUNCTIONALITY
// ============================================================


