# BAIL

**B0SE's Am I Lagging**: find out whether the lag comes from you or from the game, website or service.

BAIL measures latency from your PC and from public [Globalping](https://globalping.io) probes near
you, compares your path with the best path available from your area, and answers in green
("Connection seems fine") or red ("Problem detected", with the likely cause).

Status: early development, Windows first. See [PLAN.md](PLAN.md).

## Layout

| Path | What |
| --- | --- |
| `crates/probe` | Local ICMP / TCP / UDP probes and their statistics |
| `crates/discovery` | Running apps and the servers they talk to |
| `crates/remote` | Globalping client |
| `crates/verdict` | Green / red decision |
| `app/` | Tauri 2 desktop app with a Svelte UI (`app/src-tauri` is the Rust side) |
| `design/` | Vendored Zéro design tokens |

## Develop

Needs Rust (stable) and Node 22. BAIL ships as a single portable `bail.exe`; it needs WebView2, which
Windows 10 and 11 already include.

```sh
cd app
npm install
npm run tauri dev     # run the app with hot reload
npm run tauri build   # portable app: target/release/bail.exe
npm run tokens        # regenerate src/styles/tokens.css after updating design/tokens.json
```

From the repository root:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

On Linux, Tauri also needs `libwebkit2gtk-4.1-dev`, `librsvg2-dev` and `libxdo-dev`.

## Release

Push a tag such as `v0.1.0`: the Release workflow builds the portable `bail.exe` on Windows
and publishes it as a GitHub Release.

## Licence

GPL-3.0-or-later, as BAIL reuses code from [GeoPing](https://github.com/B0SEmc/GeoPing).
