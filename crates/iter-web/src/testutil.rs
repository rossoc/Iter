//! The router test harness every web test shares: a test that reads or writes the config or the
//! database runs again in a child process of this test binary whose `$XDG_CONFIG_HOME` and
//! `$HOME` are a scratch folder ([`isolated_in`]), then drives the real [`router`] in process
//! (no socket) with [`send`], [`get`] or [`post`]. The user's own `iter.yaml`, database and
//! tmux server are never read or written (wiki: `web-router-tests-run-on-a-scratch-config`).

use crate::router;
use std::{path::Path, process::Command};
use topcoat::router::{Body, Method, StatusCode, request::Request, to_bytes};

/// Set in the child: the test body runs there.
const CHILD: &str = "ITER_WEB_TEST_CHILD";

pub(crate) const HOST: &str = "127.0.0.1:3000";
pub(crate) const ORIGIN: &str = "http://127.0.0.1:3000";

/// What a browser's `<form method="post">` sends from one of this server's tabs.
pub(crate) const FROM_A_TAB: [(&str, &str); 6] = [
    ("host", HOST),
    ("origin", ORIGIN),
    ("sec-fetch-site", "same-origin"),
    ("sec-fetch-mode", "navigate"),
    ("sec-fetch-dest", "document"),
    ("content-type", "application/x-www-form-urlencoded"),
];

/// In the parent: runs test `name` of `module` (that file's `module_path!()`) again in a child
/// whose config folder is a scratch one holding `yaml` as `iter.yaml` (none if `None`), asserts
/// it passed, and returns `true` (the caller then returns). In the child: `false`, and the caller
/// runs its body.
pub(crate) fn isolated_in(module: &str, name: &str, yaml: Option<&str>) -> bool {
    isolated_with(module, name, yaml, &[])
}

/// [`isolated_in`] with `env` also set in the child (a `TZ`, say).
pub(crate) fn isolated_with(
    module: &str,
    name: &str,
    yaml: Option<&str>,
    env: &[(&str, &str)],
) -> bool {
    if std::env::var_os(CHILD).is_some() {
        iter_core::config::load().expect("the scratch config loads");
        return false;
    }
    let home = iter_core::fixtures::scratch(&format!("web-{name}"));
    let config_home = home.join("config");
    let dir = config_home.join("iter");
    std::fs::create_dir_all(&dir).expect("scratch config folder");
    if let Some(yaml) = yaml {
        std::fs::write(dir.join("iter.yaml"), yaml).expect("scratch config");
    }
    let module = module.split_once("::").map_or("", |(_, m)| m);
    let test = format!("{module}::{name}");
    let out = Command::new(std::env::current_exe().expect("the test binary"))
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env("XDG_CONFIG_HOME", &config_home)
        .env("HOME", &home)
        // a tmux the code asks (the tasks' states list the sessions) finds no server: its
        // socket would be in the scratch home, never the user's
        .env("TMUX_TMPDIR", &home)
        .env_remove("TMUX")
        .envs(env.iter().copied())
        .output()
        .expect("the test binary runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let saved = read(&dir.join("iter.yaml"));
    let _ = std::fs::remove_dir_all(&home);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{test} in a scratch config folder failed:\n--- stdout\n{stdout}\n--- stderr\n{stderr}\n--- iter.yaml\n{saved}"
    );
    true
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
}

impl Answer {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub(crate) fn cookies(&self) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(k, _)| k == "set-cookie")
            .map(|(_, v)| v.as_str())
            .collect()
    }

    /// The page with its `<main>` cut out: the frame around it, where the toasts live.
    pub(crate) fn outside_main(&self) -> String {
        let start = self.body.find("<main").expect("a page with a <main>");
        let end = self.body.find("</main>").expect("a closed <main>");
        format!("{}{}", &self.body[..start], &self.body[end..])
    }
}

/// Any request through the real router, in process.
pub(crate) fn send(method: Method, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
    let mut req = Request::builder().method(method).uri(path);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let req = req.body(Body::from(body.to_string())).expect("a request");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(async {
            let response = router().handle(req).await;
            let status = response.status();
            let headers = response
                .headers()
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
                .collect();
            let bytes = to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap_or_default();
            Answer {
                status,
                headers,
                body: String::from_utf8_lossy(&bytes).into_owned(),
            }
        })
}

pub(crate) fn get(path: &str) -> Answer {
    send(Method::GET, path, &[("host", HOST)], "")
}

/// A POST from a tab on `referer` (`None`: no `Referer`), as a form (`navigate`) or a
/// script's `fetch` (`cors`).
pub(crate) fn post(path: &str, body: &str, mode: &str, referer: Option<&str>) -> Answer {
    let mut headers: Vec<(&str, &str)> = FROM_A_TAB
        .iter()
        .copied()
        .map(|(k, v)| {
            if k == "sec-fetch-mode" {
                (k, mode)
            } else {
                (k, v)
            }
        })
        .collect();
    if let Some(referer) = referer {
        headers.push(("referer", referer));
    }
    send(Method::POST, path, &headers, body)
}
