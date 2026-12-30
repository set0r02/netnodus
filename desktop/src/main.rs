use tracing::error;

use netnodus_desktop::capture;
use netnodus_desktop::config::AppConfig;
use netnodus_desktop::identity::IdentityStore;
use netnodus_desktop::ui;

fn main() {
    // Enable Per-Monitor DPI Awareness V2 before any screen capture or mouse injection.
    capture::enable_dpi_awareness();

    tracing_subscriber::fmt()
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .init();

    let config = AppConfig::load();
    let use_cli = std::env::args().any(|a| a == "--cli");

    if use_cli {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let identity_store = IdentityStore::new(config.identity_file.clone());
        if let Err(err) = rt.block_on(ui::cli::run(config, identity_store)) {
            error!("NetNodus CLI exited with error: {err}");
            std::process::exit(1);
        }
    } else if let Err(err) = ui::gui::run(config) {
        error!("NetNodus GUI exited with error: {err}");
        std::process::exit(1);
    }
}
