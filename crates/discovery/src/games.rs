//! The known-games list, compiled in from `data/games.toml`.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub name: String,
    pub process: Vec<String>,
    /// Networks the publisher's servers are announced from.
    pub asns: Vec<u32>,
    /// Ports to try with TCP when the server ignores pings.
    #[serde(default)]
    pub tcp_ports: Vec<u16>,
}

#[derive(Deserialize)]
struct File {
    game: Vec<Game>,
}

pub fn known_games() -> &'static [Game] {
    static GAMES: OnceLock<Vec<Game>> = OnceLock::new();
    GAMES.get_or_init(|| {
        toml::from_str::<File>(include_str!("../../../data/games.toml"))
            .expect("data/games.toml is valid")
            .game
    })
}

pub(crate) fn find(exe: &str) -> Option<Game> {
    known_games()
        .iter()
        .find(|g| g.process.iter().any(|p| p.eq_ignore_ascii_case(exe)))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_parses_and_matches_case_insensitively() {
        assert!(known_games().len() >= 5);
        assert_eq!(find("overwatch.EXE").unwrap().name, "Overwatch 2");
        assert_eq!(find("notepad.exe"), None);
    }
}
