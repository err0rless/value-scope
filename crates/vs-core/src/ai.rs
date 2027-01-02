//! What an assistant of the user may explain. It reads and writes text, and never trades.

use serde::{Deserialize, Serialize};

use crate::{Filter, RuleDraft, Symbol, Time, tr};

/// The official command-line tools, with the sign-in the user already has there. That may
/// be a subscription. The app never sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AiTool {
    Claude,
    Codex,
}

impl AiTool {
    pub const ALL: [Self; 2] = [Self::Claude, Self::Codex];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    /// `None` turns everything off, which is how the app starts.
    pub tool: Option<AiTool>,
    /// Whether the quantities, values and profits of the user's holdings are sent, too.
    pub shares_amounts: bool,
    /// The tool of which the user has confirmed that it learns nothing from what it is sent.
    /// Only that one may read what Tiingo knows.
    pub untrained: Option<AiTool>,
}

impl AiSettings {
    pub fn shares_payouts(&self) -> bool {
        self.tool.is_some() && self.tool == self.untrained
    }
}

/// How long a model thinks before it answers. Both tools know more words for it, but those are
/// for work that goes on by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AiEffort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl AiEffort {
    pub const ALL: [Self; 5] = [Self::Low, Self::Medium, Self::High, Self::Xhigh, Self::Max];

    pub fn name(self) -> &'static str {
        match self {
            Self::Low => tr!("낮음", "Low"),
            Self::Medium => tr!("보통", "Medium"),
            Self::High => tr!("높음", "High"),
            Self::Xhigh => tr!("매우 높음", "Very high"),
            Self::Max => tr!("최대", "Max"),
        }
    }

    /// What the tools call it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    /// Answers may take many minutes.
    pub fn is_slow(self) -> bool {
        self >= Self::Xhigh
    }
}

/// One of the models that a tool can answer with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiModel {
    /// What the tool calls it. An exact version, so that the name stays true.
    pub id: String,
    /// For the screen, such as `Opus 5.6`.
    pub name: String,
    /// Empty if it can't be chosen.
    pub efforts: Vec<AiEffort>,
    /// The one it thinks with unless the user has chosen another.
    pub effort: Option<AiEffort>,
}

/// Claude Code doesn't list its models. The default one first, those of before last.
pub fn claude_models() -> Vec<AiModel> {
    use AiEffort::{High, Medium};
    let all = [
        ("claude-sonnet-5-6", "Sonnet 5.6", Medium),
        ("claude-opus-5-6", "Opus 5.6", Medium),
        ("claude-fable-5-2", "Fable 5.2", High),
        ("claude-haiku-5-5", "Haiku 5.5", Medium),
        ("claude-opus-5-5", "Opus 5.5", Medium),
        ("claude-sonnet-5-5", "Sonnet 5.5", High),
    ];
    let model = |(id, name, effort): (&str, &str, AiEffort)| AiModel {
        id: id.into(),
        name: name.into(),
        efforts: AiEffort::ALL.into(),
        effort: Some(effort),
    };
    all.map(model).into()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiModels {
    /// The default one first. Empty until the tool has said which there are.
    pub all: Vec<AiModel>,
    /// The [`AiModel::id`] that the user has chosen.
    pub chosen: Option<String>,
    /// Counts for every model that has it.
    pub chosen_effort: Option<AiEffort>,
}

impl AiModels {
    /// The one that answers: what the user has chosen, as long as there is such a model.
    pub fn current(&self) -> Option<&AiModel> {
        let chosen = self.chosen.as_ref();
        let chosen = chosen.and_then(|id| self.all.iter().find(|model| model.id == *id));
        chosen.or(self.all.first())
    }

    /// How long that one thinks.
    pub fn effort(&self) -> Option<AiEffort> {
        let model = self.current()?;
        let chosen = self.chosen_effort;
        let chosen = chosen.filter(|effort| model.efforts.contains(effort));
        chosen.or(model.effort)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AiTask {
    /// What a company does, how its figures changed, what speaks for it and against it.
    Company(Symbol),
    /// The document of a filing, in short and in the language of the app. By [`crate::Filing::id`].
    Filing(Symbol, String),
    /// What the news and filings of today mean for the stocks the user holds and watches.
    Briefing,
    /// A question, about the stock on screen if there is one. What the user has pointed at there
    /// comes before it, as the screen says it: what it is in the first line, and then the rest.
    Ask(Option<Symbol>, Option<String>, String),
    /// Turns a sentence into a rule. The user checks it in the form and creates it there.
    Rule(Symbol, String),
    /// Turns a sentence into conditions to find stocks by. The user sees and changes them.
    Screen(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiPoint {
    pub text: String,
    /// Positions in [`AiAnswer::sources`]. Empty if nothing backs it.
    pub sources: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiSection {
    pub title: String,
    pub points: Vec<AiPoint>,
}

/// Something the answer is based on. Only what the app itself sent, so links are safe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiSource {
    pub title: String,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiAnswer {
    pub tool: AiTool,
    /// The name of the model, if that is known.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<AiEffort>,
    /// One or two sentences.
    pub summary: String,
    pub sections: Vec<AiSection>,
    pub sources: Vec<AiSource>,
    /// For [`AiTask::Rule`]. Nothing happens until the user creates it.
    pub rule: Option<RuleDraft>,
    /// For [`AiTask::Screen`]. The summary tells what couldn't be turned into one.
    #[serde(default)]
    pub filter: Option<Filter>,
    pub at: Time,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AiState {
    /// Takes from a few seconds to a minute or two.
    Working,
    Done(Box<AiAnswer>),
    /// Why, and what the user can do about it.
    Failed(String),
    Canceled,
}

pub type AiJobId = u64;

/// Something the user asked for, and how far it is.
#[derive(Clone, Debug, PartialEq)]
pub struct AiJob {
    pub id: AiJobId,
    pub task: AiTask,
    pub asked: Time,
    pub state: AiState,
}
