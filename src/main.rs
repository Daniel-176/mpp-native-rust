#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod anim;
mod app;
mod audio;
mod config;
mod i18n;
mod images;
mod log;
mod markdown;
mod midi;
mod model;
mod net;
mod overlays;
mod piano;
mod twemoji;
mod blur;
mod theme;
mod ui;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "mpp-native [--verbose|-v] [--url WSS_URL] [--origin ORIGIN]\n\n  --verbose, -v   log every wire message (tokens are redacted) to stderr, the log panel and client.log\n  --url           WebSocket server (default wss://backend.multiplayerpiano.net/)\n  --origin        Origin header (default https://multiplayerpiano.net)\n\nPress F12 in the app to show the log panel."
        );
        return Ok(());
    }
    log::init(args.iter().any(|a| a == "--verbose" || a == "-v"));
    std::panic::set_hook(Box::new(|i| {
        loge!("panic: {i}");
    }));
    // rustls needs an explicit process-wide crypto provider
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Multiplayer Piano - interactive piano!")
            .with_inner_size([1280.0, 720.0])
            .with_min_inner_size([800.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native("mpp-native", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
