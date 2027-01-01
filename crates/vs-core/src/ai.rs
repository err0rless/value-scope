//! What an assistant of the user may explain. It reads and writes text, and never trades.

use serde::{Deserialize, Serialize};

use crate::{RuleDraft, Symbol, Time};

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
}

/// One of the models that a tool can answer with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiModel {
    /// What the tool calls it.
    pub id: String,
    /// For the screen, such as `Opus`.
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiModels {
    /// The default one first. Empty until the tool has said which there are.
    pub all: Vec<AiModel>,
    /// The [`AiModel::id`] that the user has chosen.
    pub chosen: Option<String>,
}

impl AiModels {
    /// The one that answers: what the user has chosen, as long as there is such a model.
    pub fn current(&self) -> Option<&AiModel> {
        let chosen = self.chosen.as_ref();
        let chosen = chosen.and_then(|id| self.all.iter().find(|model| model.id == *id));
        chosen.or(self.all.first())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AiTask {
    /// What a company does, how its figures changed, what speaks for it and against it.
    Company(Symbol),
    /// The document of a filing, in short and in Korean. By [`crate::Filing::id`].
    Filing(Symbol, String),
    /// What the news and filings of today mean for the stocks the user holds and watches.
    Briefing,
    /// A question, about the stock on screen if there is one.
    Ask(Option<Symbol>, String),
    /// Turns a sentence into a rule. The user checks it in the form and creates it there.
    Rule(Symbol, String),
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
    /// One or two sentences.
    pub summary: String,
    pub sections: Vec<AiSection>,
    pub sources: Vec<AiSource>,
    /// For [`AiTask::Rule`]. Nothing happens until the user creates it.
    pub rule: Option<RuleDraft>,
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
