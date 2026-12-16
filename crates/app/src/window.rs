use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use freephoenix_ui::{Bridge, Shell};
use gpui_kit::{prelude::*, *};

use crate::VERSION;

/// Must match the name of the `.desktop` file: Wayland finds the window icon
/// through it.
const APP_ID: &str = "io.github.artemoko.FreePhoenix";

const DEFAULT_SIZE: (f32, f32) = (1280., 800.);
const MIN_SIZE: (f32, f32) = (640., 400.);

const SMOKE_TEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Opens the main window and returns when the app quits: `false` if the window
/// could not be opened.
///
/// `bridge` connects it to the [core](crate::core).
///
/// With `smoke_test` the app quits after its first frame and also returns
/// `false` if no frame was drawn in time.
pub fn run(bridge: Bridge, started: Instant, smoke_test: bool) -> bool {
    let drawn = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run({
            let drawn = drawn.clone();
            let failed = failed.clone();
            move |cx| {
                freephoenix_ui::init(cx);
                open_main_window(bridge, started, smoke_test, drawn, failed, cx);
                if smoke_test {
                    cx.spawn(async |cx| {
                        cx.background_executor().timer(SMOKE_TEST_TIMEOUT).await;
                        cx.update(|cx| cx.quit());
                    })
                    .detach();
                }
            }
        });

    !failed.load(Ordering::Relaxed) && (!smoke_test || drawn.load(Ordering::Relaxed))
}

fn open_main_window(
    bridge: Bridge,
    started: Instant,
    smoke_test: bool,
    drawn: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    cx: &mut App,
) {
    let opening = gpui_kit::open_window(window_options(cx), cx, move |window, cx| {
        // This callback runs when the second frame starts, so by then the
        // first one was drawn.
        window.on_next_frame(move |window, cx| {
            let elapsed_ms = started.elapsed().as_millis();
            let gpu = window.gpu_specs().map(|specs| specs.device_name);
            tracing::info!(elapsed_ms, ?gpu, "first frame");
            drawn.store(true, Ordering::Relaxed);
            if smoke_test {
                println!(
                    "first frame after {elapsed_ms} ms on {}",
                    gpu.as_deref().unwrap_or("unknown GPU")
                );
                cx.quit();
            }
        });
        cx.new(|cx| Shell::new(bridge, VERSION, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Err(error) = opening.await {
            tracing::error!("cannot open the main window: {error:#}");
            failed.store(true, Ordering::Relaxed);
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

fn window_options(cx: &App) -> WindowOptions {
    let (width, height) = DEFAULT_SIZE;
    let (min_width, min_height) = MIN_SIZE;
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(
            None,
            size(px(width), px(height)),
            cx,
        )),
        titlebar: Some(TitlebarOptions {
            title: Some("FreePhoenix".into()),
            ..Default::default()
        }),
        app_id: Some(APP_ID.into()),
        window_min_size: Some(size(px(min_width), px(min_height))),
        icon: x11_icon(),
        ..Default::default()
    }
}

/// X11 takes the icon from the program itself. Wayland uses the `.desktop`
/// file and Windows the resource inside the executable.
#[cfg(target_os = "linux")]
fn x11_icon() -> Option<Arc<image::RgbaImage>> {
    const PNG: &[u8] = include_bytes!("../../../assets/icon/freephoenix-128.png");
    match image::load_from_memory_with_format(PNG, image::ImageFormat::Png) {
        Ok(icon) => Some(Arc::new(icon.into_rgba8())),
        Err(error) => {
            tracing::warn!(%error, "cannot decode the window icon");
            None
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn x11_icon<T>() -> Option<T> {
    None
}
