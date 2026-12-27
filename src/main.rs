#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod backend;
mod ui;

use std::borrow::Cow;

use gpui::{point, prelude::*, px, size, App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions};
use serde::{Deserialize, Serialize};

/// Smallest window the layout is designed for (points): the whole activity calendar fits beside the sidebar.
pub const MIN_WINDOW: [f32; 2] = [1024.0, 620.0];

/// The window's last size and place, in the app's own folder (not %APPDATA% / ~/.local/share).
#[derive(Serialize, Deserialize, Clone, Copy)]
struct Placement {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    maximized: bool,
}

fn placement_file() -> std::path::PathBuf {
    backend::install::data_root().join(backend::install::WINDOW_STATE_FILE)
}

fn load_placement() -> Option<Placement> {
    let p: Placement = serde_json::from_str(&std::fs::read_to_string(placement_file()).ok()?).ok()?;
    // (a window closed while minimized was saved as 160×60: that one says nothing; an earlier
    // version's smaller window keeps its place)
    (p.w >= 600. && p.h >= 400.).then_some(Placement { w: p.w.max(MIN_WINDOW[0]), h: p.h.max(MIN_WINDOW[1]), ..p })
}

/// Whether enough of the window's title bar is on some display to grab it.
fn on_a_display(p: Placement, cx: &App) -> bool {
    let grab = Bounds { origin: point(px(p.x + 40.), px(p.y)), size: size(px(p.w - 80.), px(30.)) };
    let displays = cx.displays();
    displays.is_empty() || displays.iter().any(|d| d.bounds().intersects(&grab))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        attach_parent_console();
        println!("{} {}", backend::APP_NAME, backend::update::CURRENT_VERSION);
        return;
    }
    if args.iter().any(|a| a == "--demo") {
        std::env::set_var("AKULAV_DEMO", "1");
    }
    let startup = match backend::install::on_startup(&args) {
        backend::install::Startup::Exit => return,
        backend::install::Startup::Run(info) => info,
    };

    Application::new().with_assets(ui::icons::Assets).run(move |cx: &mut App| {
        let _ = cx.text_system().add_fonts(vec![
            Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.otf").as_slice()),
            Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.otf").as_slice()),
            Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Bold.otf").as_slice()),
            Cow::Borrowed(include_bytes!("../assets/fonts/DejaVuSansMono.ttf").as_slice()),
        ]);
        let saved = load_placement();
        let bounds = match saved {
            // (on a monitor that is gone now: centred instead of out of sight)
            Some(p) if on_a_display(p, cx) => Bounds { origin: point(px(p.x), px(p.y)), size: size(px(p.w), px(p.h)) },
            Some(p) => Bounds::centered(None, size(px(p.w), px(p.h)), cx),
            None => Bounds::centered(None, size(px(1280.), px(800.)), cx),
        };
        let window_bounds = if saved.is_some_and(|p| p.maximized) { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) };
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(window_bounds),
                // (the system's own title bar: full-size minimise / maximise / close, snap layouts on Windows 11)
                titlebar: Some(TitlebarOptions { title: Some(backend::APP_NAME.into()), ..Default::default() }),
                window_min_size: Some(size(px(MIN_WINDOW[0]), px(MIN_WINDOW[1]))),
                app_id: Some(backend::APP_ID.into()),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| ui::app::App::new(startup.clone(), window, cx));
                let v = view.clone();
                window.on_window_should_close(cx, move |window, cx| {
                    let skip = v.update(cx, |app, _| {
                        app.on_close();
                        app.skip_save
                    });
                    if !skip {
                        let (b, maximized) = match window.window_bounds() {
                            WindowBounds::Windowed(b) => (b, false),
                            WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
                        };
                        let p = Placement { x: b.origin.x.into(), y: b.origin.y.into(), w: b.size.width.into(), h: b.size.height.into(), maximized };
                        if let Ok(s) = serde_json::to_vec(&p) {
                            let _ = backend::settings::write_atomic(&placement_file(), &s);
                        }
                    }
                    true
                });
                view
            },
        );
        if opened.is_err() {
            eprintln!("could not open the window");
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx| cx.quit()).detach();
        cx.activate(true);
    });
}

/// Release builds use the GUI subsystem; reattach to the terminal so `--version` prints.
#[cfg(windows)]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    // SAFETY: plain Win32 call with a constant argument.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}
