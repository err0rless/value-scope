//! The window of ValueScope.
//!
//! [`run`] opens it with an engine, which is any [`Service`](vs_core::Service).

mod app;
mod chart;
mod choices;
mod format;
pub mod logo;
#[cfg(windows)]
mod platform;
mod theme;
mod ui;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, PoisonError};

pub use app::{App, Page};
use eframe::egui::{Context, IconData, OpenUrl, ViewportBuilder};
use vs_core::chrono::{FixedOffset, Utc};
use vs_core::{APP_NAME, Service, Time, trf};

/// The size of the window at the start, and the smallest one in which everything fits.
const SIZE: [f32; 2] = [1360.0, 860.0];
pub const LEAST: [f32; 2] = [1080.0, 680.0];

/// Speaks the language that the user has chosen for the window of `dir`. It has to come before
/// everything else, see [`vs_core::language`].
pub fn speak(dir: &Path) {
    vs_core::speak(choices::Choices::read(dir).language);
}

/// Opens the window and returns when it has been closed. What the user chooses for it is kept in
/// `dir`. `engine` gets the context, as it wakes the window with `request_repaint` when there are
/// events. Unless the app `trades`, nothing leads to an order.
///
/// Returns whether the user wants the app to start again.
pub fn run(
    dir: PathBuf,
    trades: bool,
    engine: impl FnOnce(&Context) -> Box<dyn Service> + 'static,
) -> eframe::Result<bool> {
    let again = Rc::new(Cell::new(false));
    let wish = again.clone();
    // Windows gets sharp ones of its own in `dress`, and without one here nothing replaces them.
    let icon = if cfg!(windows) {
        IconData::default()
    } else {
        IconData {
            rgba: logo::paint(64),
            width: 64,
            height: 64,
        }
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_app_id(vs_core::APP_ID)
            .with_icon(icon)
            .with_inner_size(SIZE)
            .with_min_inner_size(LEAST),
        centered: true,
        ..Default::default()
    };
    let result = eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            let service = engine(&cc.egui_ctx);
            Ok(Box::new(App::new(cc, service, dir, trades, wish)))
        }),
    );
    if let Err(e) = &result {
        show_error(&trf!(
            "창을 열지 못했습니다.\n{e}",
            "The window could not be opened.\n{e}"
        ));
    }
    result.map(|()| again.get())
}

/// Tells why there is no window.
pub fn show_error(text: &str) {
    #[cfg(windows)]
    platform::show_error(APP_NAME, text);
    #[cfg(not(windows))]
    eprintln!("{APP_NAME}: {text}");
}

/// Korean time, which everything on screen is in.
fn now() -> Time {
    const HOURS: i32 = 9 * 3600;
    let zone = FixedOffset::east_opt(HOURS).expect("a valid offset");
    Utc::now().with_timezone(&zone)
}

/// Opens an address in the browser, but only one of the web. Returns whether it is one.
fn browse(ctx: &Context, address: &str) -> bool {
    let is_web = is_web(address);
    if is_web {
        ctx.open_url(OpenUrl::new_tab(address));
    }
    is_web
}

/// Feeds come from outside. Nothing else than a page may be started with what they say.
fn is_web(address: &str) -> bool {
    let address = address.trim();
    let rest = ["https://", "http://"].iter().find_map(|scheme| {
        let start = address.get(..scheme.len())?;
        start
            .eq_ignore_ascii_case(scheme)
            .then(|| &address[scheme.len()..])
    });
    rest.is_some_and(|rest| {
        rest.starts_with(|c: char| c.is_ascii_alphanumeric())
            && !address.contains(|c: char| c.is_whitespace() || c.is_control() || c == '"')
    })
}

/// Whether the user wants to see animations.
fn has_animations() -> bool {
    #[cfg(windows)]
    return platform::has_animations();
    #[cfg(not(windows))]
    true
}

/// Gives the title bar the colors of the page, and the window its icon.
fn dress(window: &eframe::Frame) {
    #[cfg(windows)]
    platform::dress(window);
    #[cfg(not(windows))]
    let _ = window;
}

/// A thread that has panicked leaves nothing behind that would be worse than old.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pages_of_the_web_are_opened() {
        assert!(is_web("https://www.sec.gov/a?b=c#d"));
        assert!(is_web("HTTP://example.com"));
        for address in [
            "",
            "file:///C:/Windows/System32/calc.exe",
            "calc.exe",
            "javascript:alert(1)",
            "ms-settings:",
            "https://",
            "https:// example.com",
            "https://example.com\" & calc",
            "\\\\server\\share",
        ] {
            assert!(!is_web(address), "{address}");
        }
    }
}
