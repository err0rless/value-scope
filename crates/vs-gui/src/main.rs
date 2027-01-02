//! Starts everything: the broker and the research on their threads, and the window.

// Do not open a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use vs_core::{tr, trf};
use vs_engine::Engine;
use vs_toss::{Broker, vault};

/// The names of the keys for OpenDART and Tiingo in the credential store.
const DART: &str = "dart";
const TIINGO: &str = "tiingo";

/// Whether the app can order anything, with real money or on paper. While it can't, it only reads
/// the account, and nothing on screen leads to an order. See `docs/trading-safety.md`.
const TRADES: bool = false;

/// Whether a newer release takes the place of this build. There are only some for Windows.
const UPDATES: bool = cfg!(all(windows, not(debug_assertions)));

fn main() -> ExitCode {
    let Some(dir) = folder() else {
        return fail(tr!("사용자 폴더를 찾지 못했습니다."));
    };
    vs_gui::speak(&dir);
    let lock = match lock(&dir) {
        Ok(lock) => lock,
        Err(why) => return fail(&why),
    };
    // Asked before an update gives the file another name.
    let exe = std::env::current_exe();
    let settings = vs_data::Settings {
        // What a developer builds stays what it is.
        exe: exe.as_ref().ok().filter(|_| UPDATES).cloned(),
        dir: dir.clone(),
        dart_key: vault::get(DART),
        fund_key: vault::get(TIINGO),
        keep_key: Box::new(|source, key| {
            let name = match source {
                vs_core::Source::Tiingo => TIINGO,
                _ => DART,
            };
            match key {
                Some(key) => vault::set(name, key),
                None => vault::delete(name),
            }
        }),
    };
    let result = vs_gui::run(dir.clone(), TRADES, move |ctx| {
        let ctx = ctx.clone();
        let broker = |emit| {
            let broker = Broker::start(dir, TRADES, emit);
            Box::new(move |command| broker.send(command)) as vs_engine::Trade
        };
        Box::new(Engine::start(settings, broker, move || {
            ctx.request_repaint()
        }))
    });
    drop(lock);
    // The window has told why.
    match result {
        Ok(false) => ExitCode::SUCCESS,
        // The lock is free, and everything else ends with this process.
        Ok(true) => match exe.and_then(|exe| Command::new(exe).spawn()) {
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => fail(&trf!("다시 시작하지 못했습니다. 직접 실행해 주세요.\n{e}")),
        },
        Err(_) => ExitCode::FAILURE,
    }
}

fn fail(why: &str) -> ExitCode {
    vs_gui::show_error(why);
    ExitCode::FAILURE
}

/// Where the files of the app are, see `docs/architecture.md`.
fn folder() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(dir) = var("VALUE_SCOPE_DATA") {
        return Some(dir.into());
    }
    let parent = if cfg!(windows) {
        PathBuf::from(var("LOCALAPPDATA")?)
    } else {
        match var("XDG_DATA_HOME") {
            Some(dir) => dir.into(),
            None => PathBuf::from(var("HOME")?).join(".local/share"),
        }
    };
    Some(parent.join(vs_core::APP_ID))
}

/// Two copies would watch the same rules and take the connection to Toss from each other.
fn lock(dir: &std::path::Path) -> Result<File, String> {
    let trouble = |e| {
        let dir = dir.display();
        trf!("{dir}에 저장할 수 없습니다.\n{e}")
    };
    std::fs::create_dir_all(dir).map_err(trouble)?;
    let file = File::create(dir.join("running")).map_err(trouble)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(tr!("ValueScope가 이미 실행 중입니다.").into()),
        Err(TryLockError::Error(e)) => Err(trouble(e)),
    }
}
