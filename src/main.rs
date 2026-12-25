mod answer;
mod art;
mod cache;
mod hltb;
mod igdb;
mod limits;
mod proxy;
#[cfg(test)]
mod tests;
mod web;

use std::{convert::Infallible, future::Future, pin::pin, process::ExitCode, sync::Arc, time::Duration};

use hyper::{Request, server::conn::http1, service::service_fn};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    server::graceful::GracefulShutdown,
};
use tokio::{net::TcpListener, time::timeout};

use crate::{
    proxy::{Hosts, Keys, Proxy},
    web::Web,
};

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_default().trim().to_owned()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let port: u16 = setting("PORT").parse().unwrap_or(3000);
    if std::env::args().any(|argument| argument == "--check") {
        let health = Web::new().ask(Request::get(format!("http://127.0.0.1:{port}/health")), "").await;
        return if health.is_ok_and(|answer| answer.status.is_success()) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let keys = Keys {
        rawg: setting("RAWG_API_KEY"),
        steamgrid: setting("STEAMGRID_API_KEY"),
        igdb_client: setting("IGDB_CLIENT_ID"),
        igdb_secret: setting("IGDB_CLIENT_SECRET"),
    };
    let megabytes: u64 = setting("CACHE_MB").parse().unwrap_or(24);
    let hosts = Hosts {
        predecessor: Some(setting("OLD_PROXY")).filter(|host| !host.is_empty()),
        ..Hosts::default()
    };
    let proxy = Arc::new(Proxy::new(hosts, keys, megabytes << 20));
    let listener = match TcpListener::bind(("0.0.0.0", port)).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("port {port} is not free: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("listening on port {port}");
    serve(listener, proxy, told_to_stop()).await;
    ExitCode::SUCCESS
}

/// Answers until it is told to stop, then lets the open questions finish.
async fn serve(listener: TcpListener, proxy: Arc<Proxy>, stop: impl Future<Output = ()>) {
    let mut stop = pin!(stop);
    let connections = GracefulShutdown::new();
    let catching_up = tokio::spawn({
        let proxy = proxy.clone();
        async move { proxy.catch_up().await }
    });
    loop {
        let (stream, peer) = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(accepted) => accepted,
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
            () = &mut stop => break,
        };
        let _ = stream.set_nodelay(true);
        let proxy = proxy.clone();
        let answer = service_fn(move |request| {
            let proxy = proxy.clone();
            async move { Ok::<_, Infallible>(proxy.respond(request, peer.ip()).await) }
        });
        // Longer than the front door keeps a silent connection, so that it is never the one to be surprised.
        let connection = http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(Duration::from_secs(120))
            .serve_connection(TokioIo::new(stream), answer);
        let connection = connections.watch(connection);
        tokio::spawn(async move {
            let _ = connection.await;
        });
    }
    drop(listener);
    catching_up.abort();
    let _ = timeout(Duration::from_secs(8), connections.shutdown()).await;
}

#[cfg(unix)]
async fn told_to_stop() {
    use tokio::signal::unix::{SignalKind, signal};
    let (mut stop, mut interrupt) = (signal(SignalKind::terminate()).unwrap(), signal(SignalKind::interrupt()).unwrap());
    tokio::select! {
        _ = stop.recv() => {}
        _ = interrupt.recv() => {}
    }
}

#[cfg(not(unix))]
async fn told_to_stop() {
    let _ = tokio::signal::ctrl_c().await;
}
