//! Runs the official tools of Anthropic and OpenAI, which the user has installed and signed
//! in to. The app never sees the sign-in.
//!
//! They only get text and return text: no shell, no files, no web, no plugins.

use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;
use vs_core::{AiEffort, AiModel, AiTool, Link, claude_models, tr, trf};

use crate::prompt::Prompt;

/// Large models read whole reports for minutes.
const LONGEST: Duration = Duration::from_secs(480);
/// If they think for long before they write.
const LONGEST_SLOW: Duration = Duration::from_secs(1200);
pub const PAUSE: Duration = Duration::from_millis(60);
/// How long the window stays for a tool that doesn't end.
const LAST_WAIT: Duration = Duration::from_millis(500);

/// With this one Codex can read every file of the user, even in its sandbox.
const SHELL: &str = "shell_tool";
/// What Codex could do besides answering. Names come and go, so only known ones are used.
const CODEX_FEATURES: &[&str] = &[
    "apps",
    "browser_use",
    "browser_use_external",
    "code_mode_host",
    "computer_use",
    "hooks",
    "image_generation",
    "in_app_browser",
    "multi_agent",
    "plugins",
    "remote_plugin",
    SHELL,
    "unified_exec",
    "view_image",
];

#[derive(Debug, PartialEq)]
pub enum Trouble {
    Canceled,
    /// For the user.
    Failed(String),
}

fn failed(text: impl Into<String>) -> Trouble {
    Trouble::Failed(text.into())
}

/// Where the tool is. Never looks in the current folder, where anything could be.
pub fn find(tool: AiTool) -> Option<PathBuf> {
    let name = match tool {
        AiTool::Claude => "claude",
        AiTool::Codex => "codex",
    };
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    // A PATH from before the installation doesn't have them yet.
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    folders.extend(home.map(|home| PathBuf::from(home).join(".local/bin")));
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        folders.push(PathBuf::from(local).join("Programs/OpenAI/Codex/bin"));
    }
    let folders = folders.into_iter().filter(|folder| folder.is_absolute());
    folders
        .map(|folder| folder.join(&file))
        .find(|file| file.is_file())
}

struct Output {
    is_success: bool,
    text: String,
    errors: String,
}

/// Ends the tool, whatever happens.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Hands on what comes, piece by piece, up to 8 MB.
fn read(stream: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (sender, pieces) = channel();
    if let Some(stream) = stream {
        std::thread::spawn(move || {
            let mut stream = stream.take(8 << 20);
            let mut piece = vec![0; 64 << 10];
            loop {
                match stream.read(&mut piece) {
                    Ok(0) => break,
                    Ok(length) if sender.send(piece[..length].to_vec()).is_err() => break,
                    Ok(_) => {}
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });
    }
    pieces
}

/// What has come from a tool that has ended. Something it has started may live on and keep the
/// stream open, so its end isn't waited for forever.
fn joined(pieces: &Receiver<Vec<u8>>, until: Instant) -> String {
    let mut bytes = Vec::new();
    let left = || until.saturating_duration_since(Instant::now());
    while let Ok(piece) = pieces.recv_timeout(left()) {
        bytes.extend(piece);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[derive(Default)]
struct State {
    is_closed: bool,
    running: usize,
}

/// Where the tools run, and only as long as the app does: Windows would let them go on.
pub struct Tools {
    /// Of their own, as they look around where they start.
    pub folder: PathBuf,
    state: Mutex<State>,
    has_ended: Condvar,
}

/// One of those that run, until it is dropped.
struct Turn<'a>(&'a Tools);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.state().running -= 1;
        self.0.has_ended.notify_all();
    }
}

impl Tools {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            state: Mutex::default(),
            has_ended: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn turn(&self) -> Result<Turn<'_>, Trouble> {
        let mut state = self.state();
        if state.is_closed {
            return Err(Trouble::Canceled);
        }
        state.running += 1;
        Ok(Turn(self))
    }

    /// Ends what runs, and nothing starts any more. Takes a moment, and never much longer.
    pub fn close(&self) {
        let mut state = self.state();
        if std::mem::replace(&mut state.is_closed, true) {
            return;
        }
        let is_busy = |state: &mut State| state.running > 0;
        drop(self.has_ended.wait_timeout_while(state, LAST_WAIT, is_busy));
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .current_dir(&self.folder)
            // With these, the tools would bill a key instead of using the sign-in.
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("ANTHROPIC_AUTH_TOKEN")
            .env_remove("OPENAI_API_KEY")
            .env_remove("CODEX_API_KEY")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window flashes up.
            command.creation_flags(0x0800_0000);
        }
        command
    }

    fn run(
        &self,
        mut command: Command,
        input: Option<String>,
        longest: Duration,
        is_canceled: &AtomicBool,
    ) -> Result<Output, Trouble> {
        // Dropped after the tool, so it is only over when that has ended.
        let _turn = self.turn()?;
        if input.is_some() {
            command.stdin(Stdio::piped());
        }
        let child = command.spawn();
        let child = child.map_err(|_| failed(tr!("AI 도구를 실행하지 못했습니다.")))?;
        let mut running = Running(child);
        if let (Some(text), Some(mut stdin)) = (input, running.0.stdin.take()) {
            std::thread::spawn(move || {
                let _ = stdin.write_all(text.as_bytes());
            });
        }
        let text = read(running.0.stdout.take());
        let errors = read(running.0.stderr.take());
        let started = Instant::now();
        let status = loop {
            if is_canceled.load(Ordering::Relaxed) || self.state().is_closed {
                return Err(Trouble::Canceled);
            }
            if started.elapsed() > longest {
                return Err(failed(tr!(
                    "AI가 제시간에 답하지 않았습니다. 다시 시도해 주세요."
                )));
            }
            match running.0.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(PAUSE),
                Err(_) => {
                    return Err(failed(tr!("AI 도구의 상태를 확인하지 못했습니다.")));
                }
            }
        };
        let until = Instant::now() + Duration::from_secs(2);
        Ok(Output {
            is_success: status.success(),
            text: joined(&text, until),
            errors: joined(&errors, until),
        })
    }

    /// Whether the tool is there and signed in.
    pub fn check(&self, tool: AiTool) -> Link {
        let Some(program) = find(tool) else {
            return Link::Missing;
        };
        let mut command = self.command(&program);
        command.args(match tool {
            AiTool::Claude => ["auth", "status"],
            AiTool::Codex => ["login", "status"],
        });
        match self.run(
            command,
            None,
            Duration::from_secs(30),
            &AtomicBool::new(false),
        ) {
            Ok(output) if output.is_success => Link::Connected,
            Ok(_) => Link::Failed(sign_in(tool)),
            Err(Trouble::Failed(why)) => Link::Failed(why),
            Err(Trouble::Canceled) => Link::Missing,
        }
    }

    /// Which models there are, the default one first.
    pub fn models(&self, tool: AiTool) -> Vec<AiModel> {
        match tool {
            AiTool::Claude => claude_models(),
            AiTool::Codex => {
                let Some(program) = find(tool) else {
                    return Vec::new();
                };
                let mut command = self.command(&program);
                command.args(["debug", "models"]);
                let is_canceled = AtomicBool::new(false);
                let output = self.run(command, None, Duration::from_secs(30), &is_canceled);
                output.map_or(Vec::new(), |output| catalog(&output.text))
            }
        }
    }

    /// Asks once. The answer has the shape of the schema. Without a `model` or an `effort` the
    /// tool chooses.
    pub fn ask(
        &self,
        tool: AiTool,
        model: Option<&str>,
        effort: Option<AiEffort>,
        prompt: &Prompt,
        is_canceled: &AtomicBool,
    ) -> Result<Reply, Trouble> {
        let longest = match effort {
            Some(effort) if effort.is_slow() => LONGEST_SLOW,
            _ => LONGEST,
        };
        let missing = || failed(trf!("{}가 설치되어 있지 않습니다.", tool.name()));
        let program = find(tool).ok_or_else(missing)?;
        let mut command = self.command(&program);
        let effort = effort.map(|effort| ["--effort", effort.id()]);
        let Prompt {
            rules,
            question,
            schema,
            ..
        } = prompt;
        match tool {
            AiTool::Claude => {
                let model = model.unwrap_or("sonnet");
                command
                    .args(["-p", "--safe-mode", "--tools", "", "--strict-mcp-config"])
                    .args(["--setting-sources", "", "--no-session-persistence"])
                    .args(["--model", model])
                    .args(effort.into_iter().flatten())
                    .args(["--output-format", "json"])
                    .args([
                        "--system-prompt",
                        rules,
                        "--json-schema",
                        &schema.to_string(),
                    ]);
                let output = self.run(command, Some(question.clone()), longest, is_canceled)?;
                claude(&output, model)
            }
            AiTool::Codex => {
                let file = self.keep(schema)?;
                let list = {
                    let mut list = self.command(&program);
                    list.args(["features", "list"]);
                    self.run(list, None, Duration::from_secs(30), is_canceled)?
                };
                command
                    .args([
                        "exec",
                        "--ephemeral",
                        "--ignore-user-config",
                        "--ignore-rules",
                    ])
                    .args(["--skip-git-repo-check", "--sandbox", "read-only"])
                    .args([
                        "--web-search",
                        "disabled",
                        "--no-subagents",
                        "--no-read-memories",
                    ])
                    .args(["--json", "--output-schema"])
                    .arg(&file);
                if let Some(model) = model {
                    command.args(["--model", model]);
                }
                command.args(effort.into_iter().flatten());
                for name in unwanted(&list)? {
                    command.args(["--disable", name]);
                }
                command.arg("-");
                let question = format!("{rules}\n\n{question}");
                let output = self.run(command, Some(question), longest, is_canceled)?;
                Ok(Reply {
                    answer: codex(&output)?,
                    instead: None,
                })
            }
        }
    }

    /// Codex reads the schema from a file. One that is right already is left alone, as another
    /// question may be reading it.
    fn keep(&self, schema: &Value) -> Result<PathBuf, Trouble> {
        let name = format!("answer-{}.json", schema_name(schema));
        let (file, text) = (self.folder.join(name), schema.to_string());
        if std::fs::read_to_string(&file).is_ok_and(|known| known == text) {
            return Ok(file);
        }
        match std::fs::write(&file, text) {
            Ok(()) => Ok(file),
            Err(_) => Err(failed(tr!("앱 데이터 폴더에 쓰지 못했습니다."))),
        }
    }
}

fn sign_in(tool: AiTool) -> String {
    match tool {
        AiTool::Claude => {
            tr!("Claude Code에 로그인되어 있지 않습니다. 터미널에서 claude auth login을 실행한 뒤 다시 확인해 주세요.")
        }
        AiTool::Codex => {
            tr!("Codex에 로그인되어 있지 않습니다. 터미널에서 codex login을 실행한 뒤 다시 확인해 주세요.")
        }
    }
    .into()
}

/// The exact model for a name that the app has offered before, such as `opus`. Those stood for
/// the newest of a kind, so nobody knew which version answered.
pub fn exact(id: String) -> String {
    let is_it = |model: &AiModel| model.id.split('-').nth(1) == Some(&id);
    let known = claude_models().into_iter().find(is_it);
    known.map_or(id, |model| model.id)
}

/// What Codex offers to people, in its order.
fn catalog(text: &str) -> Vec<AiModel> {
    let catalog: Value = serde_json::from_str(text.trim()).unwrap_or_default();
    let all = catalog["models"].as_array().into_iter().flatten();
    let mut all: Vec<(i64, AiModel)> = all
        .filter(|model| model["visibility"] == "list")
        .filter_map(|model| {
            let id = model["slug"].as_str().filter(|id| is_id(id))?;
            let name = model["display_name"].as_str().unwrap_or(id);
            let effort = |id: &Value| {
                let is_it = |effort: &AiEffort| id.as_str() == Some(effort.id());
                AiEffort::ALL.into_iter().find(is_it)
            };
            let efforts = model["supported_reasoning_levels"].as_array();
            let efforts = efforts.into_iter().flatten();
            let known = AiModel {
                id: id.into(),
                name: name.chars().take(40).collect(),
                efforts: efforts
                    .filter_map(|level| effort(&level["effort"]))
                    .collect(),
                effort: effort(&model["default_reasoning_level"]),
            };
            Some((model["priority"].as_i64().unwrap_or(i64::MAX), known))
        })
        .collect();
    all.sort_by_key(|(priority, _)| *priority);
    all.into_iter().map(|(_, model)| model).take(30).collect()
}

/// It becomes an argument, so it can't be another option.
pub fn is_id(id: &str) -> bool {
    let is_plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.:/[]".contains(&b);
    id.len() <= 80
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id.bytes().all(is_plain)
}

#[derive(Debug)]
pub struct Reply {
    pub answer: Value,
    /// The model that has answered, if it isn't the one that was asked.
    pub instead: Option<String>,
}

/// All shapes may be in use at the same time.
fn schema_name(schema: &Value) -> &'static str {
    let has = |name: &str| schema["properties"].get(name).is_some();
    if has("trigger") {
        "rule"
    } else if has("conditions") {
        "filter"
    } else {
        "text"
    }
}

/// What to turn off of the features that Codex has listed. If its shell isn't among them, it
/// might keep it, so there is no question without this.
fn unwanted(list: &Output) -> Result<Vec<&'static str>, Trouble> {
    let lines = list.text.lines();
    let names: Vec<&str> = lines.filter_map(|l| l.split_whitespace().next()).collect();
    let known = CODEX_FEATURES.iter().copied();
    let known: Vec<&str> = known.filter(|name| names.contains(name)).collect();
    if !list.is_success || !known.contains(&SHELL) {
        return Err(failed(tr!(
            "Codex의 파일 접근을 막을 수 있는지 확인하지 못해 질문을 보내지 않았습니다. Codex를 업데이트한 뒤 다시 시도해 주세요. 계속되면 터미널에서 codex features list를 실행해 오류를 확인해 주세요."
        )));
    }
    Ok(known)
}

/// What to tell the user about an error text of a tool.
fn explain(tool: AiTool, text: &str) -> Trouble {
    let lower = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if has(&[
        "not logged in",
        "/login",
        "unauthorized",
        "401",
        "authentication",
    ]) {
        return failed(sign_in(tool));
    }
    if has(&[
        "usage limit",
        "rate limit",
        "limit reached",
        "hit your limit",
        "429",
        "quota",
    ]) {
        let name = tool.name();
        return failed(trf!(
            "{name} 사용 한도에 도달했습니다. 한도가 초기화된 뒤 다시 시도해 주세요."
        ));
    }
    if has(&["unknown option", "unexpected argument"]) {
        return failed(trf!(
            "{}가 오래된 버전입니다. 업데이트한 뒤 다시 시도해 주세요.",
            tool.name()
        ));
    }
    if has(&["network", "connect", "offline", "timed out", "dns"]) {
        return failed(tr!(
            "AI 서버에 연결하지 못했습니다. 인터넷 연결을 확인해 주세요."
        ));
    }
    let short: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = short.chars().take(200).collect();
    failed(trf!("{}가 오류로 끝났습니다. {short}", tool.name()))
}

fn claude(output: &Output, asked: &str) -> Result<Reply, Trouble> {
    let Ok(answer) = serde_json::from_str::<Value>(output.text.trim()) else {
        return Err(explain(
            AiTool::Claude,
            &format!("{} {}", output.errors, output.text),
        ));
    };
    let has_failed = answer["is_error"].as_bool().unwrap_or(!output.is_success);
    if has_failed {
        return Err(explain(
            AiTool::Claude,
            answer["result"].as_str().unwrap_or(&output.errors),
        ));
    }
    match &answer["structured_output"] {
        Value::Null => Err(failed(tr!(
            "AI의 답을 읽지 못했습니다. 다시 시도해 주세요."
        ))),
        found => Ok(Reply {
            answer: found.clone(),
            instead: other_than(asked, &answer["modelUsage"]),
        }),
    }
}

/// Who has written the most, if the one that was asked has written nothing. Small models that
/// help out are always in the list, too.
fn other_than(asked: &str, usage: &Value) -> Option<String> {
    let usage = usage.as_object()?;
    if usage.keys().any(|id| id.contains(asked)) {
        return None;
    }
    let written = |usage: &Value| usage["outputTokens"].as_u64();
    let most = usage.iter().max_by_key(|(_, usage)| written(usage))?;
    Some(most.0.clone())
}

fn codex(output: &Output) -> Result<Value, Trouble> {
    let lines = output
        .text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let (mut answer, mut error) = (None, None);
    for line in lines {
        match line["type"].as_str() {
            Some("item.completed") if line["item"]["type"] == "agent_message" => {
                answer = line["item"]["text"].as_str().map(String::from);
            }
            Some("turn.failed") => error = line["error"]["message"].as_str().map(String::from),
            Some("error") => error = line["message"].as_str().map(String::from),
            _ => {}
        }
    }
    if !output.is_success || answer.is_none() {
        return Err(explain(
            AiTool::Codex,
            &error.unwrap_or_else(|| output.errors.clone()),
        ));
    }
    let answer = answer.and_then(|text| serde_json::from_str(&text).ok());
    answer.ok_or_else(|| failed(tr!("AI의 답을 읽지 못했습니다. 다시 시도해 주세요.")))
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::time::SystemTime;

    use serde_json::json;

    use super::*;
    use crate::prompt;

    fn output(is_success: bool, text: &str, errors: &str) -> Output {
        Output {
            is_success,
            text: text.into(),
            errors: errors.into(),
        }
    }

    #[test]
    fn answers_of_both_tools_are_found() {
        let text = json!({ "is_error": false, "structured_output": { "a": 1 } }).to_string();
        let reply = claude(&output(true, &text, ""), "claude-opus-5-6").unwrap();
        assert_eq!((reply.answer, reply.instead), (json!({ "a": 1 }), None));
        let lines = [
            r#"{"type":"thread.started"}"#,
            "WARNING: something",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"{\"a\":1}"}}"#,
        ];
        assert_eq!(
            codex(&output(true, &lines.join("\n"), "")),
            Ok(json!({ "a": 1 }))
        );
    }

    #[test]
    fn failures_say_what_to_do() {
        let text = json!({ "is_error": true, "result": "Not logged in · Please run /login" });
        let Err(Trouble::Failed(why)) = claude(&output(false, &text.to_string(), ""), "opus")
        else {
            panic!();
        };
        assert!(why.contains("claude auth login"));
        let Err(Trouble::Failed(why)) = codex(&output(false, "", "Error: Not logged in.")) else {
            panic!();
        };
        assert!(why.contains("codex login"));
        let line = r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit"}}"#;
        let Err(Trouble::Failed(why)) = codex(&output(false, line, "")) else {
            panic!()
        };
        assert!(why.contains("한도"));
    }

    #[test]
    fn models_are_listed_as_the_tool_offers_them() {
        let list = json!({ "models": [
            { "slug": "b", "display_name": "B", "visibility": "list", "priority": 2 },
            { "slug": "hidden", "display_name": "H", "visibility": "hide", "priority": 1 },
            { "slug": "--yolo", "display_name": "Y", "visibility": "list", "priority": 1 },
            { "slug": "a", "display_name": "A", "visibility": "list", "priority": 1 },
        ] });
        let names = |text: &str| -> Vec<String> {
            catalog(text).into_iter().map(|model| model.name).collect()
        };
        assert_eq!(names(&list.to_string()), ["A", "B"]);
        assert!(names("error: unknown command").is_empty());
    }

    #[test]
    fn a_model_says_how_long_it_can_think() {
        let levels = ["low", "high", "ultra", "persistent"].map(|id| json!({ "effort": id }));
        let list = json!({ "models": [{
            "slug": "a", "display_name": "A", "visibility": "list", "priority": 1,
            "default_reasoning_level": "high", "supported_reasoning_levels": levels,
        }] });
        let model = &catalog(&list.to_string())[0];
        // The others are for work that goes on by itself.
        assert_eq!(model.efforts, [AiEffort::Low, AiEffort::High]);
        assert_eq!(model.effort, Some(AiEffort::High));
    }

    #[test]
    fn names_of_before_become_exact_versions() {
        let of = |id: &str| exact(id.into());
        for model in claude_models() {
            assert!(is_id(&model.id));
            assert_eq!(of(&model.id), model.id);
        }
        assert_eq!(of("opus"), "claude-opus-5-6");
        assert_eq!(of("gpt-6-luna"), "gpt-6-luna");
    }

    #[test]
    fn who_answered_is_told_if_it_was_another_one() {
        let helper = json!({ "outputTokens": 12 });
        let usage = json!({ "claude-haiku-5-5": helper, "claude-opus-5-6": { "outputTokens": 4 } });
        assert_eq!(other_than("claude-opus-5-6", &usage), None);
        let usage =
            json!({ "claude-haiku-5-5": helper, "claude-opus-5-5": { "outputTokens": 40 } });
        let other = other_than("claude-opus-5-6", &usage);
        assert_eq!(other.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(other_than("claude-opus-5-6", &Value::Null), None);
    }

    #[test]
    fn only_features_that_exist_are_turned_off() {
        let list = "shell_tool   stable  true\nnew_thing  stable  true\n";
        assert_eq!(unwanted(&output(true, list, "")), Ok(vec!["shell_tool"]));
    }

    #[test]
    fn codex_is_not_asked_if_it_may_keep_its_shell() {
        for list in [
            output(true, "hooks  stable  true\n", ""),
            output(true, "", ""),
            output(false, "", "error: unrecognized subcommand 'features'"),
            output(false, "shell_tool  stable  true\n", "error"),
        ] {
            let Err(Trouble::Failed(why)) = unwanted(&list) else {
                panic!("{}", list.text);
            };
            assert!(why.contains("codex features list"));
        }
    }

    #[test]
    fn every_shape_of_an_answer_has_its_own_file() {
        let name = format!("value-scope-tools-{}", std::process::id());
        let tools = Tools::new(std::env::temp_dir().join(name));
        std::fs::create_dir_all(&tools.folder).unwrap();
        let all = [
            prompt::text_schema(),
            prompt::rule_schema(),
            prompt::filter_schema(),
        ];
        let keep = || -> Vec<PathBuf> { all.iter().map(|s| tools.keep(s).unwrap()).collect() };
        let files = keep();
        for (file, schema) in files.iter().zip(&all) {
            assert_eq!(std::fs::read_to_string(file).unwrap(), schema.to_string());
            let file = File::options().write(true).open(file).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        }
        // The next questions leave them alone.
        assert_eq!(keep(), files);
        for file in files {
            let written = std::fs::metadata(file).unwrap().modified().unwrap();
            assert_eq!(written, SystemTime::UNIX_EPOCH);
        }
        let _ = std::fs::remove_dir_all(&tools.folder);
    }

    #[cfg(unix)]
    fn shell(tools: &Tools, script: &str) -> Command {
        let mut command = tools.command(Path::new("/bin/sh"));
        command.args(["-c", script]);
        command
    }

    #[cfg(unix)]
    #[test]
    fn a_canceled_tool_ends_at_once() {
        let tools = Tools::new(std::env::temp_dir());
        let started = Instant::now();
        let command = shell(&tools, "exec sleep 30");
        let result = tools.run(command, None, LONGEST, &AtomicBool::new(true));
        assert_eq!(result.err(), Some(Trouble::Canceled));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[cfg(unix)]
    #[test]
    fn closing_ends_what_runs_and_lets_nothing_start() {
        let tools = Tools::new(std::env::temp_dir());
        let run = || {
            let command = shell(&tools, "exec sleep 30");
            let output = tools.run(command, None, LONGEST, &AtomicBool::new(false));
            output.err()
        };
        std::thread::scope(|scope| {
            let running = [scope.spawn(run), scope.spawn(run)];
            while tools.state().running < running.len() {
                std::thread::sleep(Duration::from_millis(5));
            }
            tools.close();
            for running in running {
                assert_eq!(running.join().unwrap(), Some(Trouble::Canceled));
            }
        });
        assert_eq!(run(), Some(Trouble::Canceled));
    }

    #[test]
    fn closing_never_waits_for_long() {
        let tools = Tools::new(std::env::temp_dir());
        // One that can't be ended.
        let _stuck = tools.turn().unwrap();
        let started = Instant::now();
        tools.close();
        tools.close();
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn what_a_tool_leaves_behind_does_not_hold_up_its_answer() {
        let tools = Tools::new(std::env::temp_dir());
        let started = Instant::now();
        let command = shell(&tools, "echo done; sleep 20 &");
        let output = tools.run(command, None, LONGEST, &AtomicBool::new(false));
        let output = output.unwrap();
        assert!(output.is_success && output.text == "done\n");
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
