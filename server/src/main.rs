//! Genesis — serveur de simulation. Les mondes tournent en continu ;
//! les navigateurs se connectent pour regarder et agir.

mod db;
mod manager;
mod sim;
mod web;

use std::path::PathBuf;
use std::sync::Arc;

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

fn env_bool(key: &str, default: bool) -> bool {
    match std::env::var(key) {
        Ok(v) => matches!(v.to_lowercase().as_str(), "1" | "true" | "yes" | "oui"),
        Err(_) => default,
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();

    let port: u16 = env_or("PORT", "8080").parse()?;
    let data_dir = PathBuf::from(env_or("DATA_DIR", "./data"));
    let static_dir = env_or("STATIC_DIR", "../client/dist");
    std::fs::create_dir_all(&data_dir)?;

    let db = Arc::new(db::Db::open(&data_dir.join("genesis.db"))?);
    let autosave = env_or("AUTOSAVE_MINUTES", "5").parse::<u64>().unwrap_or(5).max(1) * 60;
    let mgr = Arc::new(manager::Manager::new(db.clone(), data_dir.clone(), autosave));
    {
        let m = mgr.clone();
        tokio::task::spawn_blocking(move || m.start_all()).await??;
    }

    let cfg = web::Config {
        allow_registration: env_bool("ALLOW_REGISTRATION", true),
        cookie_secure: env_bool("COOKIE_SECURE", false),
        max_worlds: env_or("MAX_WORLDS", "3").parse().unwrap_or(3),
    };
    let state = web::AppState { db, mgr: mgr.clone(), cfg: Arc::new(cfg) };
    let app = web::router(state, &static_dir);

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    tracing::info!("Genesis écoute sur http://0.0.0.0:{port} (données : {})", data_dir.display());
    axum::serve(listener, app).with_graceful_shutdown(shutdown_signal()).await?;

    tracing::info!("arrêt : sauvegarde de tous les mondes…");
    mgr.stop_all().await;
    tracing::info!("terminé");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
}
