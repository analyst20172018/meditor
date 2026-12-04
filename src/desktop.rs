use meditor::{
    markdown,
    storage::{SaveHistory, Storage},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows},
    window::{Icon, WindowBuilder},
};
use wry::{NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

#[derive(Deserialize)]
struct Request {
    id: u64,
    action: String,
    #[serde(default)]
    data: Value,
}

enum AppEvent {
    Request(Request),
    Reply(u64, Result<Value, String>),
}

enum FileJob {
    Open(PathBuf),
    New,
    Save(Option<PathBuf>, String, SaveHistory),
    Import(PathBuf),
    Image(String),
}

fn file_job(files: &mut Storage, job: FileJob) -> Result<Value, String> {
    match job {
        FileJob::Open(path) => {
            let source = files.open(&path)?;
            Ok(json!({"source": source, "path": path}))
        }
        FileJob::New => {
            *files = Storage::default();
            Ok(Value::Null)
        }
        FileJob::Save(path, source, history) => {
            let path = path
                .or_else(|| files.path().map(Path::to_owned))
                .ok_or("Choose a destination for this document.")?;
            let result = files.save_with_history(&path, &source, &history)?;
            Ok(json!({"source": result.source, "rebase": result.rebase, "path": path}))
        }
        FileJob::Import(path) => {
            let src = files.import_image(&path)?;
            Ok(json!({"src":src, "name":path.file_name().unwrap_or_default().to_string_lossy()}))
        }
        FileJob::Image(reference) => Ok(json!(files.image_url(&reference))),
    }
}

fn interface() -> String {
    include_str!("../ui/window.html")
        .replace("/* EMBED_STYLES */", include_str!("../ui/style.css"))
        .replace("/* EMBED_EDITOR */", include_str!("../ui/editor.js"))
        .replace("/* EMBED_FIND */", include_str!("../ui/find.js"))
        .replace("/* EMBED_APP */", include_str!("../ui/app.js"))
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let events = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let icon = Icon::from_resource(1, None).ok();
    let window = WindowBuilder::new()
        .with_title("Untitled — MEditor")
        .with_window_icon(icon.clone())
        .with_taskbar_icon(icon)
        .with_inner_size(LogicalSize::new(1060, 770))
        .with_min_inner_size(LogicalSize::new(480, 340))
        .build(&events)?;
    let proxy = events.create_proxy();
    let replies = proxy.clone();
    let (file_tx, file_rx) = mpsc::channel::<(u64, FileJob)>();
    thread::spawn(move || {
        let mut files = Storage::default();
        for (id, job) in file_rx {
            let _ = replies.send_event(AppEvent::Reply(id, file_job(&mut files, job)));
        }
    });
    let replies = proxy.clone();
    let (render_tx, render_rx) = mpsc::channel::<(u64, String)>();
    thread::spawn(move || {
        for (id, source) in render_rx {
            let _ = replies.send_event(AppEvent::Reply(id, Ok(json!(markdown::render(&source)))));
        }
    });
    let profile = std::env::var_os("LOCALAPPDATA")
        .map(|dir| PathBuf::from(dir).join("MEditor").join("WebView"));
    let mut context = WebContext::new(profile);
    let ipc_proxy = proxy.clone();
    // NavigateToString reports a synthetic URI for the initial bundled page.
    let initial_navigation = std::cell::Cell::new(true);
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(interface())
        .with_navigation_handler(move |_| initial_navigation.replace(false))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_browser_accelerator_keys(false)
        .with_ipc_handler(move |message| {
            if let Ok(request) = serde_json::from_str(message.body()) {
                let _ = ipc_proxy.send_event(AppEvent::Request(request));
            }
        })
        .build(&window)?;
    let mut launch_path = std::env::args_os().nth(1).map(PathBuf::from);
    let mut current_path: Option<PathBuf> = None;
    let mut ready = false;
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if ready {
                    let _ = web.evaluate_script("window.requestClose()");
                } else {
                    *flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(AppEvent::Reply(id, result)) => {
                if let Ok(value) = &result
                    && let Some(path) = value.get("path").and_then(Value::as_str)
                {
                    current_path = Some(PathBuf::from(path));
                }
                let (ok, payload) = match result {
                    Ok(value) => (true, value),
                    Err(error) => (false, json!(error)),
                };
                let _ = web.evaluate_script(&format!("window.receive({id},{ok},{payload})"));
            }
            Event::UserEvent(AppEvent::Request(req)) => {
                let id = req.id;
                let arg = |field: &str| req.data[field].as_str().unwrap_or_default();
                let finish = |result| {
                    let _ = proxy.send_event(AppEvent::Reply(id, result));
                };
                let submit = |job| {
                    if file_tx.send((id, job)).is_err() {
                        finish(Err(
                            "The file service stopped. Your edits are still open.".into()
                        ));
                    }
                };
                let dialog = || {
                    let dialog = rfd::FileDialog::new().set_parent(&window);
                    match current_path.as_deref().and_then(Path::parent) {
                        Some(dir) => dialog.set_directory(dir),
                        None => dialog,
                    }
                };
                match req.action.as_str() {
                    "ready" => {
                        ready = true;
                        if let Some(path) = launch_path.take() {
                            submit(FileJob::Open(path));
                        } else {
                            finish(Ok(Value::Null));
                        }
                    }
                    "render" => {
                        if render_tx.send((id, arg("source").to_owned())).is_err() {
                            finish(Err("The Markdown renderer stopped.".into()));
                        }
                    }
                    "new" => {
                        current_path = None;
                        submit(FileJob::New);
                    }
                    "open" => {
                        match dialog()
                            .set_title("Open Markdown")
                            .add_filter("Markdown", &["md", "markdown", "mdown", "txt"])
                            .add_filter("All files", &["*"])
                            .pick_file()
                        {
                            Some(path) => submit(FileJob::Open(path)),
                            None => finish(Ok(Value::Null)),
                        }
                    }
                    "save" => {
                        let source = arg("source").to_owned();
                        let Ok(history) = serde_json::from_value(req.data["history"].clone())
                        else {
                            finish(Err("Couldn’t read this document’s edit history.".into()));
                            return;
                        };
                        if req.data["as"].as_bool() == Some(true) || current_path.is_none() {
                            let name = current_path
                                .as_deref()
                                .and_then(Path::file_name)
                                .and_then(|s| s.to_str())
                                .unwrap_or("Untitled.md");
                            match dialog()
                                .set_title("Save Markdown")
                                .add_filter("Markdown", &["md"])
                                .set_file_name(name)
                                .save_file()
                            {
                                Some(path) => submit(FileJob::Save(Some(path), source, history)),
                                None => finish(Ok(Value::Null)),
                            }
                        } else {
                            submit(FileJob::Save(None, source, history));
                        }
                    }
                    "pickImage" => {
                        match dialog()
                            .set_title("Choose an image")
                            .add_filter("Images", &["png", "jpg", "jpeg"])
                            .pick_file()
                        {
                            Some(path) => submit(FileJob::Import(path)),
                            None => finish(Ok(Value::Null)),
                        }
                    }
                    "image" => submit(FileJob::Image(arg("src").to_owned())),
                    "clipboardRead" => finish(
                        arboard::Clipboard::new()
                            .and_then(|mut clipboard| clipboard.get_text())
                            .map(Value::String)
                            .map_err(|e| format!("Couldn’t read text from the clipboard. {e}")),
                    ),
                    "clipboardWrite" => finish(
                        arboard::Clipboard::new()
                            .and_then(|mut clipboard| clipboard.set_text(arg("text")))
                            .map(|_| Value::Null)
                            .map_err(|e| e.to_string()),
                    ),
                    "title" => {
                        window.set_title(arg("title"));
                        finish(Ok(Value::Null));
                    }
                    "openLink" => {
                        let link = arg("url");
                        if link.starts_with("https://") || link.starts_with("http://") {
                            finish(
                                open::that_detached(link)
                                    .map(|_| Value::Null)
                                    .map_err(|e| e.to_string()),
                            );
                        } else {
                            finish(Err(
                                "Only HTTP and HTTPS links can open in a browser.".into()
                            ));
                        }
                    }
                    "exit" => *flow = ControlFlow::Exit,
                    _ => finish(Err("Unknown editor command.".into())),
                }
            }
            _ => {}
        }
    })
}
