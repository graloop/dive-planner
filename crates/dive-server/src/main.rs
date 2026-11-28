use dive_server::{router, AppState, Config};
use tracing_subscriber::EnvFilter;

const USAGE: &str = "\
Usage: dive-planner              run the server (configured with DIVE_PLANNER_* variables)
       dive-planner healthcheck  exit 0 if the server on DIVE_PLANNER_ADDR answers /api/health";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => serve(),
        ["healthcheck"] => {
            let addr = Config::from_env().addr;
            match dive_server::healthcheck::check(&addr) {
                Ok(()) => println!("ok"),
                Err(e) => {
                    eprintln!("unhealthy: {e}");
                    std::process::exit(1);
                }
            }
        }
        ["-h" | "--help" | "help"] => println!("{USAGE}"),
        ["-V" | "--version"] => println!("dive-planner {}", env!("CARGO_PKG_VERSION")),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}

#[tokio::main]
async fn serve() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=warn")),
        )
        .init();

    if let Err(e) = run().await {
        tracing::error!("{e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let config = Config::from_env();
    let state = AppState::new(&config.data_dir, config.password.clone()).map_err(|e| {
        format!(
            "cannot use data directory {}: {e}",
            config.data_dir.display()
        )
    })?;
    let listener = tokio::net::TcpListener::bind(&config.addr)
        .await
        .map_err(|e| format!("cannot listen on {}: {e}", config.addr))?;
    let local = listener
        .local_addr()
        .map_err(|e| format!("cannot read the bound address: {e}"))?;

    tracing::info!(
        "dive planner {} listening on http://{local} (data: {})",
        env!("CARGO_PKG_VERSION"),
        state.store.dir().display()
    );
    if config.password.is_some() {
        tracing::info!("password protection is on (HTTP Basic auth, any user name)");
    } else if !local.ip().is_loopback() {
        tracing::warn!(
            "listening on {local} without a password: anyone on the network can read and change \
             your profile. Set DIVE_PLANNER_PASSWORD, or bind to 127.0.0.1 behind a reverse proxy."
        );
    }

    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|e| format!("server error: {e}"))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutting down");
}
