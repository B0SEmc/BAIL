//! Running apps and the servers to test for each.

use bail_discovery::App;
use bail_remote::{Globalping, Network};
use serde::Serialize;

/// One row of the app list.
#[derive(Debug, Clone, Serialize)]
pub struct AppRow {
    pub process: String,
    pub name: String,
    pub game: bool,
    pub servers: usize,
}

/// A server an app talks to, with who runs it.
#[derive(Debug, Clone, Serialize)]
pub struct ServerRow {
    /// `ip:port`, ready to test.
    pub addr: String,
    pub connections: u32,
    pub network: Option<Network>,
    /// Announced by the game's publisher.
    pub publisher: bool,
}

/// What BAIL knows about an app's servers.
#[derive(Debug, Clone, Serialize)]
pub struct AppServers {
    pub name: String,
    pub servers: Vec<ServerRow>,
    /// Why there is nothing to test, in words.
    pub note: Option<String>,
}

pub async fn list() -> Vec<AppRow> {
    scan()
        .await
        .into_iter()
        .map(|a| AppRow {
            servers: a.servers.len(),
            game: a.game.is_some(),
            process: a.process,
            name: a.name,
        })
        .collect()
}

async fn scan() -> Vec<App> {
    tokio::task::spawn_blocking(bail_discovery::running_apps)
        .await
        .unwrap_or_default()
}

/// The app's servers, the publisher's first, then the most used.
pub async fn servers(process: &str) -> Result<AppServers, String> {
    let app = scan()
        .await
        .into_iter()
        .find(|a| a.process.eq_ignore_ascii_case(process))
        .ok_or_else(|| format!("{process} is no longer running."))?;
    let gp = Globalping::new(None).map_err(|e| e.to_string())?;
    let candidates: Vec<_> = app.servers.iter().take(8).collect();
    // All lookups at once, in order.
    let lookups: Vec<_> = candidates
        .iter()
        .map(|s| {
            let (gp, ip) = (gp.clone(), s.addr.ip());
            tokio::spawn(async move { gp.network_of(ip).await })
        })
        .collect();
    let mut networks = Vec::with_capacity(lookups.len());
    for l in lookups {
        networks.push(
            l.await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string())),
        );
    }
    let asns = app
        .game
        .as_ref()
        .map(|g| g.asns.clone())
        .unwrap_or_default();

    let mut servers: Vec<ServerRow> = candidates
        .into_iter()
        .zip(networks)
        .map(|(s, n)| {
            let network = n.ok().flatten();
            ServerRow {
                addr: s.addr.to_string(),
                connections: s.connections,
                publisher: network.as_ref().is_some_and(|n| asns.contains(&n.asn)),
                network,
            }
        })
        .collect();
    servers.sort_by(|a, b| {
        b.publisher
            .cmp(&a.publisher)
            .then(b.connections.cmp(&a.connections))
    });

    let note = if servers.is_empty() {
        Some(format!(
            "{} plays over UDP, and Windows only shows where UDP traffic goes to admins. Type the server address below instead.",
            app.name
        ))
    } else if app.game.is_some() && !servers.iter().any(|s| s.publisher) {
        Some(format!(
            "None of these servers belongs to {}'s publisher, so the game server itself may not be listed.",
            app.name
        ))
    } else {
        None
    };
    Ok(AppServers {
        name: app.name,
        servers,
        note,
    })
}
