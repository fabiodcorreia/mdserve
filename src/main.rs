use axum::{
    Router,
    extract::{Path, State, WebSocketUpgrade, ws::WebSocket},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use clap::Parser;
use ignore::WalkBuilder;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use pulldown_cmark::{Options, Parser as MdParser, html};
use std::{net::TcpListener, path::PathBuf, sync::Arc};
use tokio::sync::{RwLock, broadcast};

// ─── CLI ─────────────────────────────────────────────────────────────────────

#[derive(Parser)]
#[command(
    name = "mdserve",
    about = "Serve a directory of markdown files as HTML",
    version
)]
struct Args {
    /// Root directory to scan for markdown files
    directory: PathBuf,
}

// ─── Shared state ────────────────────────────────────────────────────────────

#[derive(Clone)]
struct AppState {
    root: PathBuf,
    files: Arc<RwLock<Vec<PathBuf>>>,
    reload_tx: broadcast::Sender<()>,
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

fn find_markdown_files(root: &PathBuf) -> Vec<PathBuf> {
    WalkBuilder::new(root)
        .hidden(true)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .build()
        .filter_map(Result::ok)
        .filter(|e: &ignore::DirEntry| e.file_type().is_some_and(|ft| ft.is_file()))
        .filter(|e: &ignore::DirEntry| {
            e.path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        })
        .map(|e: ignore::DirEntry| e.into_path())
        .collect()
}

fn render_markdown(src: &str) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let parser = MdParser::new_ext(src, opts);
    let mut out = String::new();
    html::push_html(&mut out, parser);
    out.replace(
        r#"<pre><code class="language-mermaid">"#,
        r#"<pre class="mermaid">"#,
    )
    .replace(r#"</code></pre>"#, r#"</pre>"#)
}

const LIVE_RELOAD_JS: &str = r#"<script>
(function () {
  function connect() {
    const ws = new WebSocket(`ws://${location.host}/__livereload`);
    ws.onmessage = () => location.reload();
    ws.onclose   = () => setTimeout(connect, 1500);
  }
  connect();
})();
</script>"#;

fn full_page(title: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>{title}</title>
  <script src="https://cdn.tailwindcss.com?plugins=typography"></script>
  <script>
    tailwind.config = {{
      theme: {{
        extend: {{
          typography: {{
            DEFAULT: {{
              css: {{
                maxWidth: 'none',
              }},
            }},
          }},
        }},
      }},
    }}
  </script>
  <script src="https://cdn.jsdelivr.net/npm/mermaid/dist/mermaid.min.js"></script>
</head>
<body class="bg-white text-gray-900 min-h-screen">
  <div class="max-w-5xl mx-auto px-6 py-12">
    {body}
  </div>
  {LIVE_RELOAD_JS}
  <script>
    function initMermaid() {{
      const isDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
      const theme = isDark ? 'dark' : 'default';
      mermaid.initialize({{ 
        startOnLoad: true, 
        theme: theme,
        themeVariables: isDark ? {{
          primaryTextColor: '#fff',
          primaryColor: '#666',
          noteBkgColor: '#2d2d2d',
          noteTextColor: '#fff'
        }} : {{}}
      }});
    }}
    window.matchMedia('(prefers-color-scheme: dark)')
      .addEventListener('change', initMermaid);
    initMermaid();
  </script>
</body>
</html>"#
    )
}

// ─── Handlers ────────────────────────────────────────────────────────────────

async fn index_handler(State(state): State<AppState>) -> Html<String> {
    let files = state.files.read().await;
    let mut paths: Vec<&PathBuf> = files.iter().collect();
    paths.sort();

    let mut items = String::new();
    for abs in &paths {
        if let Ok(rel) = abs.strip_prefix(&state.root) {
            let url = rel.to_string_lossy().replace('\\', "/");
            let name = abs.file_stem().and_then(|s| s.to_str()).unwrap_or(&url);
            let dir = rel
                .parent()
                .filter(|p| *p != std::path::Path::new(""))
                .map(|p| {
                    format!(
                        r#"<span class="text-xs text-gray-400 font-mono">{}</span>"#,
                        p.to_string_lossy()
                    )
                })
                .unwrap_or_default();
            items.push_str(&format!(
                r#"<li class="flex items-center justify-between px-4 py-3 hover:bg-gray-50 transition-colors">
  <a href="/{url}" class="text-blue-600 hover:text-blue-800 font-medium">{name}</a>
  {dir}
</li>
"#
            ));
        }
    }

    let count = paths.len();
    let body = format!(
        r#"<div class="mb-10">
  <h1 class="text-3xl font-bold text-gray-900 mb-2">📚 Markdown Server</h1>
  <p class="text-gray-500 text-sm">Serving <strong class="text-gray-700">{count}</strong> file(s) from <code class="bg-gray-100 text-gray-700 px-1.5 py-0.5 rounded text-xs">{root}</code></p>
</div>
<ul class="divide-y divide-gray-100 border border-gray-200 rounded-lg overflow-hidden">
{items}
</ul>"#,
        root = state.root.display()
    );

    Html(full_page("Markdown Server", &body))
}

async fn file_handler(Path(req_path): Path<String>, State(state): State<AppState>) -> Response {
    let abs = state.root.join(&req_path);

    match tokio::fs::read_to_string(&abs).await {
        Ok(src) => {
            let rendered = render_markdown(&src);
            let title = abs
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Document");
            let rel = abs
                .strip_prefix(&state.root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| req_path.clone());
            let crumb = format!(
                r#"<p class="text-sm text-gray-400 mb-8">
  <a href="/" class="hover:text-gray-600 transition-colors">← Index</a>
  <span class="mx-2">/</span>
  <span class="text-gray-600 font-mono">{rel}</span>
</p>"#
            );
            Html(full_page(
                title,
                &format!(
                    r#"{crumb}<article class="prose prose-slate lg:prose-lg">{rendered}</article>"#
                ),
            ))
            .into_response()
        }
        Err(_) => {
            let body = r#"<div class="text-center py-20">
  <h1 class="text-4xl font-bold text-gray-300 mb-4">404</h1>
  <p class="text-gray-500 mb-6">File not found</p>
  <a href="/" class="text-blue-600 hover:underline">← Back to index</a>
</div>"#;
            (
                axum::http::StatusCode::NOT_FOUND,
                Html(full_page("Not Found", body)),
            )
                .into_response()
        }
    }
}

async fn livereload_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.on_upgrade(move |socket| handle_livereload_socket(socket, state.reload_tx.subscribe()))
}

async fn handle_livereload_socket(mut socket: WebSocket, mut rx: broadcast::Receiver<()>) {
    loop {
        tokio::select! {
            _ = rx.recv() => {
                if socket
                    .send(axum::extract::ws::Message::Text("reload".into()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            msg = socket.recv() => {
                if msg.is_none() { break; }
            }
        }
    }
}

// ─── Main ────────────────────────────────────────────────────────────────────

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    let root = args.directory.canonicalize().map_err(|e| {
        anyhow::anyhow!(
            "Cannot resolve directory '{}': {e}",
            args.directory.display()
        )
    })?;

    if !root.is_dir() {
        anyhow::bail!("'{}' is not a directory", root.display());
    }

    // ── initial file scan ────────────────────────────────────────────────────
    let initial = find_markdown_files(&root);
    println!(
        "Found {} markdown file(s) in '{}'",
        initial.len(),
        root.display()
    );
    let files = Arc::new(RwLock::new(initial));

    // ── broadcast channel for live reload ────────────────────────────────────
    let (reload_tx, _) = broadcast::channel::<()>(32);

    let state = AppState {
        root: root.clone(),
        files: files.clone(),
        reload_tx: reload_tx.clone(),
    };

    // ── file watcher ─────────────────────────────────────────────────────────
    let (watch_tx, mut watch_rx) = tokio::sync::mpsc::unbounded_channel::<()>();

    let mut watcher: RecommendedWatcher =
        notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(ev) = res {
                match ev.kind {
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
                        let _ = watch_tx.send(());
                    }
                    _ => {}
                }
            }
        })?;
    watcher.watch(&root, RecursiveMode::Recursive)?;

    // Async task: debounce changes, rescan, broadcast reload
    tokio::spawn({
        let files = files.clone();
        let root = root.clone();
        async move {
            while watch_rx.recv().await.is_some() {
                tokio::time::sleep(tokio::time::Duration::from_millis(150)).await;
                while watch_rx.try_recv().is_ok() {}

                let new_files = find_markdown_files(&root);
                println!("[watch] rescanned — {} file(s)", new_files.len());
                *files.write().await = new_files;
                let _ = reload_tx.send(());
            }
        }
    });

    // ── HTTP server ──────────────────────────────────────────────────────────
    let ephemeral = TcpListener::bind("127.0.0.1:0")?;
    let port = ephemeral.local_addr()?.port();
    drop(ephemeral);

    let addr = format!("127.0.0.1:{port}");
    let url = format!("http://{addr}");

    let router = Router::new()
        .route("/", get(index_handler))
        .route("/__livereload", get(livereload_handler))
        .route("/{*path}", get(file_handler))
        .with_state(state);

    println!("🚀  Listening on {url}");

    tokio::spawn({
        let url = url.clone();
        async move {
            tokio::time::sleep(tokio::time::Duration::from_millis(300)).await;
            if let Err(e) = open::that(&url) {
                eprintln!("Could not open browser: {e}");
            }
        }
    });

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, router).await?;

    Ok(())
}
