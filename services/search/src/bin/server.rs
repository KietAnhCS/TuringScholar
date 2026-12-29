
//! The HTTP server. Listens on `127.0.0.1:SERVER_PORT` unless `SERVER_ADDRESS` says otherwise.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use anyhow::Context;
use tracing_subscriber::EnvFilter;
use vnsearch::api::router;
use vnsearch::config::AppConfig;
use vnsearch::service::engine;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let config = Arc::new(AppConfig::from_env()?);
    let address: IpAddr = match std::env::var("SERVER_ADDRESS") {
        Ok(v) => v
            .trim()
            .parse()
            .with_context(|| format!("invalid SERVER_ADDRESS {v:?}"))?,
        Err(_) => Ipv4Addr::LOCALHOST.into(),
    };
    // The index is ready before the port opens.
    let state = engine::build(config.clone())?;
    let app = router(state, &config.cors_origins);

    tokio::runtime::Runtime::new()?.block_on(async move {
        let listener = tokio::net::TcpListener::bind(SocketAddr::new(address, config.port)).await?;
        tracing::info!("listening on http://{}", listener.local_addr()?);
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
        Ok(())
    })
}
