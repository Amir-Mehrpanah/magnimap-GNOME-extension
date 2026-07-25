mod backend;
mod config;
mod handlers;
mod input;
mod ipc;
mod keymap;
mod state;

fn parse_initial_k(args: &[String]) -> f64 {
    args.iter()
        .position(|a| a == "--k")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(1.0)
}

fn main() {
    tracing_subscriber::fmt::init();

    let args: Vec<String> = std::env::args().collect();
    let initial_k = parse_initial_k(&args);
    let (keymap, zoom_cfg) = config::load_or_default();

    if let Err(err) = backend::winit::run(zoom_cfg, keymap, initial_k) {
        tracing::error!("zoomwm exited with an error: {err}");
        std::process::exit(1);
    }
}
