//! Finds the apps running on this PC, the servers they talk to, and matches
//! them against the known-games list (M2).

/// A running app that BAIL can test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub pid: u32,
    /// Executable name, such as `Overwatch.exe`.
    pub process: String,
    /// Friendly name: from the known-games list, else the executable's description.
    pub name: String,
}
