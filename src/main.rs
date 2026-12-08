
use eframe::egui;
use std::fs;
use std::path::Path;
mod sidebar;
mod func; 

const WINDOW_SIZE: [f32; 2] = [1378.0, 768.0];

fn first_visit() {
    let marker = Path::new("amicool.txt");

    if marker.exists() {
        println!("[ok] first visit check passed");
        println!("[ok] returning to main");
        return;
    }

    for dir in ["data", "config", "exports"] {
        fs::create_dir_all(dir).expect("[err] failed to create dirs");
    }

    fs::write(marker, "initialized")
        .expect("[err] failed to create marker");

    println!("[ok] first visit setup complete");
}

fn init_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "custom".into(),
        egui::FontData::from_static(
            include_bytes!("../assets/ttf/0xproto.ttf")
        ).into(),
    );

    fonts.families
        .get_mut(&egui::FontFamily::Proportional)
        .unwrap()
        .insert(0, "custom".into());

    ctx.set_fonts(fonts);
}

fn init_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    style.visuals.dark_mode = true;
    style.visuals.panel_fill = egui::Color32::from_rgb(18, 18, 24);
    style.visuals.window_fill = egui::Color32::from_rgb(24, 24, 32);
    style.visuals.override_text_color =
        Some(egui::Color32::from_rgb(230, 230, 240));

    ctx.set_style(style);
}

struct Winux {
    sidebar: sidebar::Sidebar,
}


impl eframe::App for Winux {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            // Drag window from the background.
            let response = ui.interact(
                ui.max_rect(),
                ui.id().with("window_drag"),
                egui::Sense::click_and_drag(),
            );

            if response.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            self.sidebar.show_sidebar(ctx); 

        });
    }
}

fn main() -> eframe::Result<()> {
    first_visit();

    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(WINDOW_SIZE)
        .with_decorations(false)
        .with_icon(
            eframe::icon_data::from_png_bytes(
                include_bytes!("../assets/icon/winux.png")
            ).unwrap()
        );

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "winux . . .",
        options,
        Box::new(|cc| {
            init_fonts(&cc.egui_ctx);
            init_theme(&cc.egui_ctx);

            Ok(Box::new(Winux {
                sidebar: sidebar::Sidebar::default(),
            }))
        }),
    )
}
