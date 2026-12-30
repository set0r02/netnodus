use tracing::error;

use netnodus_desktop::capture;
use netnodus_desktop::config::AppConfig;
use netnodus_desktop::identity::IdentityStore;
use netnodus_desktop::ui;

#[tokio::main]
async fn main() {
    // Enable Per-Monitor DPI Awareness V2 before any screen capture or mouse injection.
    capture::enable_dpi_awareness();

    tracing_subscriber::fmt()
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .init();

    let config = AppConfig::load();
    let identity_store = IdentityStore::new(config.identity_file.clone());

    if let Err(err) = ui::cli::run(config, identity_store).await {
        error!("NetNodus desktop exited with error: {err}");
        std::process::exit(1);
    }
}
