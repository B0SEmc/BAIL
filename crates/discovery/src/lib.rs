//! Finds the apps running on this PC and the servers they talk to, and
//! recognises known games.
//!
//! Windows shows which remote address each TCP connection goes to, per process,
//! without admin rights. For UDP it only shows that a process has sockets open,
//! not where they send, so a game that plays over UDP is matched through its
//! TCP sessions and the known-games list (`data/games.toml`).

mod games;
mod net;
#[cfg(windows)]
mod windows;

use std::collections::HashMap;
use std::net::SocketAddr;

use serde::Serialize;

pub use games::{Game, known_games};
pub use net::is_public;

/// A running app that BAIL can test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct App {
    /// Every process with this executable name.
    pub pids: Vec<u32>,
    /// Executable name, such as `Overwatch.exe`.
    pub process: String,
    /// Friendly name: the known game's, else the executable's description, else its name.
    pub name: String,
    /// The known game, when the executable is in the list.
    pub game: Option<Game>,
    /// Public servers it has TCP connections to, most used first.
    pub servers: Vec<Server>,
    /// Open UDP sockets: a sign of game or voice traffic BAIL cannot see the far end of.
    pub udp_sockets: u32,
}

/// One remote address and how many connections go to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Server {
    pub addr: SocketAddr,
    pub connections: u32,
}

/// What the system reports for one process: its executable and its sockets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawProcess {
    pub pid: u32,
    pub exe: String,
    pub description: Option<String>,
    pub tcp_remotes: Vec<SocketAddr>,
    pub udp_sockets: u32,
}

/// Lists the apps that use the network, known games first, then by number of servers.
/// Empty on systems other than Windows for now.
pub fn running_apps() -> Vec<App> {
    #[cfg(windows)]
    {
        group(windows::processes())
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Groups processes by executable, keeps those with public servers or UDP
/// sockets, and sorts them.
pub fn group(processes: Vec<RawProcess>) -> Vec<App> {
    let mut by_exe: HashMap<String, App> = HashMap::new();
    let mut counts: HashMap<String, HashMap<SocketAddr, u32>> = HashMap::new();
    for p in processes {
        let key = p.exe.to_ascii_lowercase();
        let app = by_exe.entry(key.clone()).or_insert_with(|| {
            let game = games::find(&p.exe);
            App {
                pids: Vec::new(),
                name: game
                    .as_ref()
                    .map(|g| g.name.clone())
                    .or_else(|| p.description.clone().filter(|d| !d.trim().is_empty()))
                    .unwrap_or_else(|| p.exe.trim_end_matches(".exe").to_string()),
                process: p.exe.clone(),
                game,
                servers: Vec::new(),
                udp_sockets: 0,
            }
        });
        app.pids.push(p.pid);
        app.udp_sockets += p.udp_sockets;
        let c = counts.entry(key).or_default();
        for r in p.tcp_remotes.into_iter().filter(|r| is_public(r.ip())) {
            *c.entry(r).or_default() += 1;
        }
    }
    let mut apps: Vec<App> = by_exe
        .into_iter()
        .map(|(key, mut app)| {
            let mut servers: Vec<Server> = counts
                .remove(&key)
                .unwrap_or_default()
                .into_iter()
                .map(|(addr, connections)| Server { addr, connections })
                .collect();
            servers.sort_by(|a, b| b.connections.cmp(&a.connections).then(a.addr.cmp(&b.addr)));
            app.servers = servers;
            app.pids.sort_unstable();
            app
        })
        .filter(|a| !a.servers.is_empty() || (a.game.is_some() && a.udp_sockets > 0))
        .collect();
    apps.sort_by(|a, b| {
        b.game
            .is_some()
            .cmp(&a.game.is_some())
            .then(b.servers.len().cmp(&a.servers.len()))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, exe: &str, remotes: &[&str], udp: u32) -> RawProcess {
        RawProcess {
            pid,
            exe: exe.into(),
            description: None,
            tcp_remotes: remotes.iter().map(|r| r.parse().unwrap()).collect(),
            udp_sockets: udp,
        }
    }

    #[test]
    fn groups_filters_and_sorts() {
        let apps = group(vec![
            p(10, "chrome.exe", &["142.250.1.1:443", "142.250.1.1:443"], 0),
            p(
                11,
                "chrome.exe",
                &["151.101.1.1:443", "192.168.1.10:8009"],
                0,
            ),
            p(20, "Overwatch.exe", &[], 3),
            p(30, "svchost.exe", &["127.0.0.1:5000", "10.0.0.2:445"], 0),
            p(40, "Discord.exe", &["162.159.1.1:443"], 2),
        ]);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        // The known game comes first even without TCP servers; private-only apps are dropped.
        assert_eq!(names, ["Overwatch 2", "chrome", "Discord"]);
        let chrome = &apps[1];
        assert_eq!(chrome.pids, [10, 11]);
        assert_eq!(chrome.servers[0].addr.to_string(), "142.250.1.1:443");
        assert_eq!(chrome.servers[0].connections, 2);
        assert_eq!(chrome.servers.len(), 2);
    }

    /// Exercises the Windows tables on the CI runner: this test's own
    /// connection must show up under its executable.
    #[cfg(windows)]
    #[test]
    fn sees_its_own_connection() {
        let _conn = std::net::TcpStream::connect(("1.1.1.1", 443)).unwrap();
        let me = std::env::current_exe().unwrap();
        let exe = me.file_name().unwrap().to_string_lossy().to_string();
        let apps = running_apps();
        let app = apps
            .iter()
            .find(|a| a.process.eq_ignore_ascii_case(&exe))
            .expect("this test is listed");
        assert!(app.pids.contains(&std::process::id()));
        assert!(
            app.servers
                .iter()
                .any(|s| s.addr.to_string() == "1.1.1.1:443")
        );
    }

    #[test]
    fn description_names_unknown_apps() {
        let mut raw = p(1, "obs64.exe", &["8.8.8.8:443"], 0);
        raw.description = Some("OBS Studio".into());
        assert_eq!(group(vec![raw])[0].name, "OBS Studio");
    }
}
