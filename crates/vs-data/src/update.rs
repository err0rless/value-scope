//! Looks for a newer release of the app on GitHub, and puts it in the place of this one.
//!
//! Windows lets nobody write into a program that runs, but it can get another name. So the new
//! one is loaded into a file beside it, checked, and then the two change places. Until then
//! nothing has happened to the app, and afterwards every start opens the new one.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use vs_core::{Command, Event, Tone, Update, tr, trf};

use crate::Emit;
use crate::http::{self, Failure, Http};

const NEWEST: &str = "https://api.github.com/repos/err0rless/value-scope/releases/latest";
/// Nothing from elsewhere is ever loaded.
const FILES: &str = "https://github.com/err0rless/value-scope/releases/download/";
const ASSET: &str = "value-scope.exe";
/// Far more than it will ever be.
const LARGEST: u64 = 200 << 20;
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

type Version = [u32; 3];

/// Only whole versions: one for trying out is offered to nobody.
fn version(text: &str) -> Option<Version> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut next = || {
        let part = parts.next()?;
        let is_number = part.bytes().all(|b| b.is_ascii_digit());
        is_number.then(|| part.parse().ok()).flatten()
    };
    let version = [next()?, next()?, next()?];
    parts.next().is_none().then_some(version)
}

#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Release {
    version: String,
    url: String,
    size: u64,
    /// SHA-256 in small hexadecimal digits.
    digest: String,
}

/// The release in an answer of GitHub if it is newer than `own`. One that can't be checked
/// counts as none that makes sense.
fn newer(answer: &[u8], own: Version) -> Result<Option<Release>, Failure> {
    let answer: Answer = serde_json::from_slice(answer).map_err(|_| Failure::Malformed)?;
    let found = version(&answer.tag_name).ok_or(Failure::Malformed)?;
    if found <= own {
        return Ok(None);
    }
    let asset = answer.assets.into_iter().find(|asset| asset.name == ASSET);
    let asset = asset.ok_or(Failure::Malformed)?;
    let digest = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"));
    let digest = digest
        .map(str::to_ascii_lowercase)
        .filter(|d| d.len() == 64);
    let is_sound = asset.browser_download_url.starts_with(FILES) && asset.size <= LARGEST;
    match digest {
        Some(digest) if is_sound => Ok(Some(Release {
            version: found.map(|part| part.to_string()).join("."),
            url: asset.browser_download_url,
            size: asset.size,
            digest,
        })),
        _ => Err(Failure::Malformed),
    }
}

fn why(failure: &Failure) -> String {
    match failure {
        Failure::Offline => {
            tr!("GitHub에 연결하지 못했습니다. 인터넷 연결을 확인해 주세요.").into()
        }
        // Too many questions from this address within an hour.
        Failure::Status(403 | 429) => {
            tr!("GitHub가 잠시 요청을 받지 않습니다. 한 시간 뒤에 다시 시도해 주세요.").into()
        }
        Failure::Status(status) => trf!("GitHub가 요청을 거절했습니다({status})."),
        Failure::Malformed => tr!("릴리즈 정보를 읽지 못했습니다.").into(),
    }
}

/// Writes, counts and sums up what comes in.
struct Sum<'a> {
    file: File,
    hash: Sha256,
    count: u64,
    told: u8,
    size: u64,
    tell: &'a mut dyn FnMut(u8),
}

impl Write for Sum<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.file.write(bytes)?;
        self.hash.update(&bytes[..count]);
        self.count += count as u64;
        let percent = (self.count * 100 / self.size.max(1)).min(100) as u8;
        if percent > self.told {
            self.told = percent;
            (self.tell)(percent);
        }
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// The files around the app.
struct Place {
    exe: PathBuf,
    /// The next one, while it isn't whole or not checked.
    new: PathBuf,
    /// The one before. It can't be deleted as long as it runs.
    old: PathBuf,
}

impl Place {
    fn of(exe: PathBuf) -> Self {
        Self {
            new: exe.with_extension("new"),
            old: exe.with_extension("old"),
            exe,
        }
    }

    /// Takes away what the last update has left. The app before may still be ending.
    fn clean(&self) {
        let _ = fs::remove_file(&self.new);
        for _ in 0..20 {
            match fs::remove_file(&self.old) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    std::thread::sleep(Duration::from_millis(250));
                }
                _ => return,
            }
        }
    }

    /// `load` writes the new app. It only gets its place if it is what the release says.
    fn install(
        &self,
        release: &Release,
        load: impl FnOnce(&mut dyn Write) -> Result<(), Failure>,
        tell: &mut dyn FnMut(u8),
    ) -> Result<(), String> {
        let result = self.load(release, load, tell).and_then(|()| {
            self.swap()
                .map_err(|e| trf!("프로그램 파일을 바꾸지 못했습니다.\n{e}"))
        });
        if result.is_err() {
            let _ = fs::remove_file(&self.new);
        }
        result
    }

    fn load(
        &self,
        release: &Release,
        load: impl FnOnce(&mut dyn Write) -> Result<(), Failure>,
        tell: &mut dyn FnMut(u8),
    ) -> Result<(), String> {
        let trouble = |e| trf!("프로그램이 있는 폴더에 저장하지 못했습니다.\n{e}");
        let mut sum = Sum {
            file: File::create(&self.new).map_err(trouble)?,
            hash: Sha256::new(),
            count: 0,
            told: 0,
            size: release.size,
            tell,
        };
        load(&mut sum).map_err(|failure| why(&failure))?;
        sum.file.sync_all().map_err(trouble)?;
        let digest: String = sum
            .hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if sum.count != release.size || digest != release.digest {
            return Err(tr!("받은 파일이 릴리즈와 달라 설치하지 않았습니다.").into());
        }
        Ok(())
    }

    fn swap(&self) -> io::Result<()> {
        fs::rename(&self.exe, &self.old)?;
        fs::rename(&self.new, &self.exe).inspect_err(|_| {
            // Without this there would be no app any more.
            let _ = fs::rename(&self.old, &self.exe);
        })
    }
}

fn look(http: &Http, own: Version) -> Result<Option<Release>, Failure> {
    newer(&http.get(NEWEST, &http::agent(""))?, own)
}

fn install(http: &Http, place: &Place, release: &Release, emit: &Emit) -> Result<(), String> {
    let load = |file: &mut dyn Write| http.load(&release.url, &http::agent(""), release.size, file);
    let version = &release.version;
    place.install(release, load, &mut |percent| {
        emit(Event::Update(Update::Loading(version.clone(), percent)));
    })
}

/// Looks now and every few hours, and tells only then what it wasn't asked for if there is
/// something new.
pub fn run(exe: &Path, inbox: &Receiver<Command>, emit: &Emit) {
    let Some(own) = version(env!("CARGO_PKG_VERSION")) else {
        return;
    };
    let tell = |update| emit(Event::Update(update));
    tell(Update::Unknown);
    let place = Place::of(exe.to_owned());
    place.clean();
    let http = Http::new();
    let mut known: Option<Release> = None;
    let mut is_asked = false;
    loop {
        match look(&http, own) {
            Ok(Some(release)) => {
                let is_new = known.as_ref() != Some(&release);
                tell(Update::Available(release.version.clone()));
                if is_new && !is_asked {
                    let version = &release.version;
                    emit(Event::Message {
                        tone: Tone::Info,
                        title: trf!("새 버전 {version}"),
                        detail: tr!("설정에서 업데이트할 수 있습니다.").into(),
                    });
                }
                known = Some(release);
            }
            Ok(None) => {
                known = None;
                tell(Update::Newest);
            }
            Err(failure) if is_asked => tell(Update::Failed(None, why(&failure))),
            Err(_) => {}
        }
        // Until it is time to look again.
        loop {
            match (inbox.recv_timeout(EVERY), &known) {
                (Ok(Command::LookForUpdate), _) => is_asked = true,
                (Ok(Command::InstallUpdate), Some(release)) => {
                    let version = release.version.clone();
                    tell(Update::Loading(version.clone(), 0));
                    match install(&http, &place, release, emit) {
                        // There is nothing left to do before the next start.
                        Ok(()) => return tell(Update::Ready(version)),
                        Err(why) => tell(Update::Failed(Some(version), why)),
                    }
                    continue;
                }
                (Ok(_), _) => continue,
                (Err(RecvTimeoutError::Timeout), _) => is_asked = false,
                (Err(RecvTimeoutError::Disconnected), _) => return,
            }
            break;
        }
        if is_asked {
            tell(Update::Looking);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: Version = [1, 0, 0];

    fn answer(tag: &str, digest: &str, url: &str) -> Vec<u8> {
        serde_json::json!({
            "tag_name": tag,
            "assets": [
                {"name": "notes.txt", "size": 1, "digest": null, "browser_download_url": url},
                {"name": ASSET, "size": 3, "digest": digest, "browser_download_url": url},
            ],
        })
        .to_string()
        .into_bytes()
    }

    fn sha256(bytes: &[u8]) -> String {
        let digest = Sha256::digest(bytes);
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn release(bytes: &[u8]) -> Release {
        Release {
            version: "1.1.0".into(),
            url: format!("{FILES}v1.1.0/{ASSET}"),
            size: bytes.len() as u64,
            digest: sha256(bytes),
        }
    }

    /// A folder with the app in it.
    fn place(name: &str) -> Place {
        let name = format!("value-scope-update-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(ASSET), "before").unwrap();
        Place::of(dir.join(ASSET))
    }

    fn files(place: &Place) -> Vec<(String, String)> {
        let dir = place.exe.parent().unwrap();
        let files = fs::read_dir(dir).unwrap().map(|file| {
            let file = file.unwrap();
            let name = file.file_name().into_string().unwrap();
            (name, fs::read_to_string(file.path()).unwrap())
        });
        let mut files: Vec<_> = files.collect();
        files.sort();
        files
    }

    fn named(files: &[(&str, &str)]) -> Vec<(String, String)> {
        let files = files.iter();
        files.map(|(a, b)| ((*a).into(), (*b).into())).collect()
    }

    #[test]
    fn versions_are_compared_by_their_numbers() {
        assert!(version("v1.10.0") > version("1.9.3"));
        for strange in ["", "v1", "1.0", "1.0.0.0", "1.0.0-beta", "1.+1.0", "1..0"] {
            assert_eq!(version(strange), None, "{strange}");
        }
    }

    #[test]
    fn only_a_newer_release_that_can_be_checked_counts() {
        let (url, digest) = (format!("{FILES}v1.1.0/{ASSET}"), "a".repeat(64));
        let sound = format!("sha256:{digest}");
        let found = newer(&answer("v1.1.0", &sound, &url), OWN)
            .unwrap()
            .unwrap();
        assert_eq!((found.version.as_str(), found.size), ("1.1.0", 3));
        assert_eq!(found.digest, digest);
        for old in ["v1.0.0", "v0.9.9"] {
            assert_eq!(newer(&answer(old, &sound, &url), OWN), Ok(None));
        }
        let elsewhere = "https://github.com/somebody/else/releases/download/v1.1.0/value-scope.exe";
        for bad in [
            answer("v1.1.0", "md5:1", &url),
            answer("v1.1.0", &sound, elsewhere),
            answer("newest", &sound, &url),
            br#"{"tag_name":"v1.1.0"}"#.to_vec(),
            b"<html>".to_vec(),
        ] {
            assert_eq!(newer(&bad, OWN), Err(Failure::Malformed));
        }
    }

    #[test]
    fn the_new_app_takes_the_place_of_the_old_one() {
        let place = place("swap");
        let mut told = Vec::new();
        let load = |file: &mut dyn Write| {
            file.write_all(b"af").unwrap();
            file.write_all(b"ter").unwrap();
            Ok(())
        };
        let result = place.install(&release(b"after"), load, &mut |p| told.push(p));
        assert_eq!(result, Ok(()));
        assert_eq!(told, [40, 100]);
        let expected = [("value-scope.exe", "after"), ("value-scope.old", "before")];
        assert_eq!(files(&place), named(&expected));
        // The next start.
        place.clean();
        assert_eq!(files(&place), named(&expected[..1]));
        let _ = fs::remove_dir_all(place.exe.parent().unwrap());
    }

    #[test]
    fn what_is_cut_off_or_different_leaves_the_app_alone() {
        let place = place("bad");
        for (bytes, end) in [
            (&b"aft"[..], Ok(())),
            (b"other", Ok(())),
            (b"afterwards", Ok(())),
            (b"af", Err(Failure::Offline)),
        ] {
            let load = |file: &mut dyn Write| {
                file.write_all(bytes).unwrap();
                end
            };
            let result = place.install(&release(b"after"), load, &mut |_| {});
            assert!(result.is_err());
            assert_eq!(files(&place), named(&[("value-scope.exe", "before")]));
        }
        let _ = fs::remove_dir_all(place.exe.parent().unwrap());
    }

    /// Loads the real newest release over a copy of this very program while that runs:
    /// `VS_UPDATE=1 … update::tests::a_running_program -- --ignored --nocapture`
    #[test]
    #[ignore = "uses the internet and replaces the program it is in"]
    fn a_running_program_is_replaced() {
        assert!(std::env::var_os("VS_UPDATE").is_some(), "run a copy of it");
        let http = Http::new();
        let release = look(&http, [0, 9, 0]).unwrap().expect("a release");
        println!("{release:?}");
        let place = Place::of(std::env::current_exe().unwrap());
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = count.clone();
        let emit: Emit = std::sync::Arc::new(move |_| {
            seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        install(&http, &place, &release, &emit).unwrap();
        assert!(count.load(std::sync::atomic::Ordering::Relaxed) > 50);
        assert_eq!(sha256(&fs::read(&place.exe).unwrap()), release.digest);
        assert!(place.old.exists() && !place.new.exists());
    }
}
