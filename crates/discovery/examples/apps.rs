//! Lists the apps BAIL sees: `cargo run -p bail-discovery --example apps`

fn main() {
    let apps = bail_discovery::running_apps();
    if apps.is_empty() {
        println!("No app with internet connections found (only Windows is supported for now).");
    }
    for app in apps {
        let game = if app.game.is_some() { " [game]" } else { "" };
        println!(
            "{}{game} ({}, pid {:?}, {} UDP sockets)",
            app.name, app.process, app.pids, app.udp_sockets
        );
        for s in app.servers.iter().take(5) {
            println!("    {} x{}", s.addr, s.connections);
        }
    }
}
