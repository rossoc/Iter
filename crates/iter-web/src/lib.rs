//! `iter serve`: a browser UI over the same database the CLI uses; one connection per request.
//! Architecture and route map: `doc/web_server.md`. The one public item is [`serve`].
//!
//! A module imports only modules before it in this order: `cx`, `url`, `assets`, `layers`, then
//! `prelude` and `ui`, then `load` and `forms`, then `parts`, then `pages`.

// The organization report view (`pages/org/org.rs`) nests several components; the compiler's
// `Send` check on the resulting future needs more than the default depth of 128.
#![recursion_limit = "256"]

#[cfg(test)]
mod a11y_tests;
#[cfg(test)]
mod agent_permissions_tests;
mod assets;
#[cfg(test)]
mod board_toast_tests;
#[cfg(test)]
mod chat_js_tests;
#[cfg(test)]
mod chat_tests;
#[cfg(test)]
mod consistency_tests;
#[cfg(test)]
mod constants_tests;
mod cx;
#[cfg(test)]
mod date_tests;
#[cfg(test)]
mod edge_style_tests;
#[cfg(test)]
mod field_group_tests;
#[cfg(test)]
mod focus_border_tests;
mod forms;
#[cfg(test)]
mod http_tests;
#[cfg(test)]
mod input_tests;
#[cfg(test)]
mod js_contract_tests;
#[cfg(test)]
mod keys_tests;
mod layers;
#[cfg(test)]
mod live_js_tests;
#[cfg(test)]
mod live_tests;
mod load;
#[cfg(test)]
mod matrix_view_tests;
#[cfg(test)]
mod modal_tests;
mod pages;
mod parts;
mod prelude;
#[cfg(test)]
mod quad_head_style_tests;
#[cfg(test)]
mod report_copy_tests;
#[cfg(test)]
mod retro_tests;
#[cfg(test)]
mod script_tests;
#[cfg(test)]
mod serve_tests;
#[cfg(test)]
mod shots_tests;
#[cfg(test)]
mod structure_tests;
#[cfg(test)]
mod task_finish_tests;
#[cfg(test)]
mod task_note_tests;
#[cfg(test)]
mod task_state_tests;
#[cfg(test)]
mod testutil;
#[cfg(test)]
mod toast_js_tests;
#[cfg(test)]
mod toast_style_tests;
#[cfg(test)]
mod toast_tests;
mod ui;
mod url;
#[cfg(test)]
mod voice_blur_tests;
#[cfg(test)]
mod voice_js_tests;
#[cfg(test)]
mod voice_style_tests;
#[cfg(test)]
mod voice_tests;

use iter_core::error::Result;
use topcoat::router::{LayerFn, Router};

fn router() -> Router {
    let builder = Router::builder()
        .layer(layers::blocking::off_the_workers)
        .layer(layers::guard::security_headers)
        .layer(layers::guard::local_only)
        .layer(layers::flash::flash)
        .layer(LayerFn::new(
            None::<&'static str>,
            pages::site::error_page::error_pages,
        ));
    [
        pages::site::routes,
        ui::register,
        pages::org::routes,
        pages::project::routes,
        pages::task::routes,
        pages::agent::routes,
        pages::board::routes,
        pages::voice::routes,
        pages::chat::routes,
    ]
    .into_iter()
    .fold(builder, |builder, routes| routes(builder))
    .build()
}

/// Serves the UI on `127.0.0.1:<port>` until the process is stopped; `open` also opens a browser.
pub fn serve(port: u16, open: bool) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
        let url = format!("http://127.0.0.1:{port}");
        println!("iter is serving {url} (Ctrl-C to stop)");
        if open {
            let opener = if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            };
            let _ = std::process::Command::new(opener).arg(&url).spawn();
        }
        // every open tab holds a `/live` stream that never ends: open requests get a short while
        // after Ctrl-C, not topcoat's 30 s
        let service = topcoat::router::RouterService::from(router()).shutdown_timeout(SHUTDOWN);
        topcoat::serve_until(listener, service, stop_signal()).await?;
        // a typed voice turn's claude is in a group of its own and lives through the Ctrl-C: its
        // reply is written to the transcript by a thread of this process, so wait for it (the
        // second Ctrl-C, still watched by `stop_signal`'s task, leaves at once)
        if pages::voice::send::in_flight() {
            println!("waiting for the voice reply (Ctrl-C again to leave at once)");
            pages::voice::send::answered().await;
        }
        Ok(())
    })
}

/// How long open requests get to finish once `iter serve` is asked to stop.
const SHUTDOWN: std::time::Duration = std::time::Duration::from_millis(500);

/// Resolves on Ctrl-C (or SIGTERM); from then on a second Ctrl-C leaves at once.
async fn stop_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
    println!("stopping (Ctrl-C again to leave at once)");
    tokio::spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            std::process::exit(130);
        }
    });
}
