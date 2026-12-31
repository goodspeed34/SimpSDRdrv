// WebView2 on Windows and WKWebView on macOS.
use super::{Desktop, ITEMS, Item};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopWindowTarget},
    window::{Window, WindowBuilder},
};
use tray_icon::{
    Icon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};
use wry::{WebView, WebViewBuilder};
type Error = Box<dyn std::error::Error>;
fn dot(online: bool) -> Icon {
    let mut rgba = Vec::new();
    for y in 0..32 {
        for x in 0..32 {
            let radius = ((x as f32 - 15.5).powi(2) + (y as f32 - 15.5).powi(2)).sqrt();
            let rgb = if radius > 12.0 {
                [23, 36, 50]
            } else if online {
                [36, 206, 101]
            } else {
                [237, 69, 69]
            };
            rgba.extend(rgb);
            rgba.push(((14.5 - radius).clamp(0., 1.) * 255.) as u8);
        }
    }
    Icon::from_rgba(rgba, 32, 32).unwrap()
}
struct Panel {
    view: WebView,
    window: Window,
}
impl Panel {
    fn new(
        target: &EventLoopWindowTarget<()>,
        url: &str,
        mode: Option<&str>,
        send: mpsc::Sender<String>,
    ) -> Result<Self, Error> {
        let (title, w, h) = if mode.is_some() {
            ("SimpSDRdrv · Decoder", 1080., 650.)
        } else {
            ("SimpSDRdrv · V7", 1280., 840.)
        };
        let window = WindowBuilder::new()
            .with_title(title)
            .with_inner_size(LogicalSize::new(w, h))
            .build(target)?;
        let allowed = url.to_owned();
        let location = mode.map_or_else(|| url.into(), |m| format!("{url}#decoder-{m}"));
        let view = WebViewBuilder::new()
            .with_url(location)
            .with_navigation_handler(move |url| url.split('#').next() == Some(allowed.as_str()))
            .with_ipc_handler(move |request| {
                if crate::skim::MODES.contains(&request.body().as_str()) {
                    let _ = send.send(request.body().clone());
                }
            })
            .build(&window)?;
        Ok(Self { view, window })
    }
    fn show(&self) {
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
    }
}
pub fn run(app: Desktop) -> Result<(), String> {
    launch(app).map_err(|e| e.to_string())
}
fn launch(app: Desktop) -> Result<(), Error> {
    let events = EventLoop::new();
    let (tx, rx) = mpsc::channel();
    let main = Panel::new(&events, &app.url, None, tx.clone())?;
    let mut decoder: Option<Panel> = None;
    let mut state = app.hub.desktop_state();
    let menu = Menu::new();
    let mut entries = Vec::new();
    for item in ITEMS {
        let (text, enabled) = state.entry(item);
        let entry = MenuItem::new(text, enabled, None);
        menu.append(&entry)?;
        entries.push((item, entry));
    }
    let mut tray = None;
    let mut next = Instant::now();
    events.run(move |event, target, flow| {
        *flow = ControlFlow::WaitUntil(next);
        match event {
            // AppKit needs the main event loop running before creating a status item.
            Event::NewEvents(StartCause::Init) => {
                tray = TrayIconBuilder::new()
                    .with_menu(Box::new(menu.clone()))
                    .with_tooltip(state.status)
                    .with_icon(dot(state.connected))
                    .build()
                    .map_err(|e| eprintln!("Tray unavailable: {e}"))
                    .ok();
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                window_id,
                ..
            } => {
                if window_id == main.window.id() {
                    if tray.is_some() {
                        main.window.set_visible(false);
                    } else {
                        *flow = ControlFlow::Exit;
                    }
                } else if decoder.as_ref().is_some_and(|p| p.window.id() == window_id) {
                    decoder = None;
                }
            }
            Event::MainEventsCleared if Instant::now() >= next => {
                next = Instant::now() + Duration::from_millis(150);
                *flow = ControlFlow::WaitUntil(next);
                while let Ok(event) = MenuEvent::receiver().try_recv() {
                    if let Some((item, _)) =
                        entries.iter().find(|(_, entry)| entry.id() == &event.id)
                    {
                        match item {
                            Item::Quit => {
                                crate::web::stop_recording(&app.hub, &app.tx);
                                *flow = ControlFlow::Exit;
                                return;
                            }
                            Item::Show => main.show(),
                            _ => app.command(*item),
                        }
                    }
                }
                if let Some(mode) = rx.try_iter().last() {
                    if let Some(panel) = &decoder {
                        let _ = panel.view.load_url(&format!("{}#decoder-{mode}", app.url));
                        panel.show();
                    } else {
                        match Panel::new(target, &app.url, Some(&mode), tx.clone()) {
                            Ok(panel) => decoder = Some(panel),
                            Err(e) => eprintln!("Cannot show decoder: {e}"),
                        }
                    }
                }
                let current = app.hub.desktop_state();
                if current != state {
                    if let Some(tray) = &tray {
                        let _ = tray.set_tooltip(Some(current.status));
                        if state.connected != current.connected {
                            let _ = tray.set_icon(Some(dot(current.connected)));
                        }
                    }
                    for (item, entry) in &entries {
                        let (label, enabled) = current.entry(*item);
                        entry.set_text(label);
                        entry.set_enabled(enabled);
                    }
                    state = current;
                }
            }
            _ => {}
        }
    })
}

#[cfg(windows)]
pub fn warn_duplicate(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            owner: *mut std::ffi::c_void,
            text: *const u16,
            title: *const u16,
            style: u32,
        ) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let title = wide("SimpSDRdrv already running");
    let body = wide(message);
    unsafe {
        MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), 0x30);
    }
}

#[cfg(target_os = "macos")]
pub fn warn_duplicate(message: &str) {
    let _ = std::process::Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            r#"display alert "SimpSDRdrv already running" message (item 1 of argv) as warning"#,
            "-e",
            "end run",
            message,
        ])
        .status();
}
