//! Newer versions of the app itself.

/// How the app stands against the newest release. Versions are like `1.2.0`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Update {
    /// This build doesn't replace itself.
    #[default]
    Off,
    /// Nobody has been able to tell yet.
    Unknown,
    Looking,
    /// This is the newest version.
    Newest,
    Available(String),
    /// On its way, and how many percent of it are here.
    Loading(String, u8),
    /// In place. It is what the next start opens.
    Ready(String),
    /// Why it didn't work, and for which version if one was on its way.
    Failed(Option<String>, String),
}
