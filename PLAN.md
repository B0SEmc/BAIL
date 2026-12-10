# BAIL plan

**BAIL (B0SE's Am I Lagging)** answers one question: *is the lag me, or is it the game / website / service?*
It measures latency from your PC and from public probes near you, compares your path with the best
path available from your area, and gives a green or red verdict.

Status: drafted with Marcel on 2026-12-10. v1 targets Windows. M0 to M6 have a first version
(branches `m0-scaffold` to `m2-apps`); game data and anchors still need checking on real games.

---

## 1. Decisions

| Topic | Decision |
| --- | --- |
| Form | Lightweight desktop app |
| Language | Rust |
| UI | Tauri 2 + Svelte, styled with the Zéro / anib0se design system (`B0SEmc/design-system`) |
| Platforms | Windows first; macOS and Linux later if cheap |
| Target selection | Pick a running app (e.g. Overwatch) from a list BAIL builds, or type a website / host / IP |
| Admin rights | Never required. BAIL sees TCP connections and uses a built-in list of known game server ranges for UDP games |
| Outside vantage points | [Globalping](https://globalping.io) public probe network (ICMP and TCP ping, UDP via MTR) |
| "Routing" | Latency comparison, not hops: your path vs the best path from your area |
| Test mode | One-shot test with a few probes (about 10 s). A longer stability / jitter test comes later |
| Verdict | Green "Connection seems fine" or red "Problem detected", with a one-line likely cause |
| History | Last 50 results kept locally (cheap, optional to show) |
| Distribution | Portable `bail.exe` on GitHub Releases, no installer |
| Probe code | Reuse protocols from `B0SEmc/GeoPing` (ICMP, TCP, UDP). GeoPing relay servers are **not** used |

Why not Cloudflare Workers: Workers can only open outbound TCP (no ICMP, no UDP) and cannot reach
Cloudflare IPs, which rules out most game servers. Cloudflare Containers can run real probes but
need a paid plan, cold-start, and do not run in every Cloudflare site.

---

## 2. How a test works

1. **Pick a target.**
   - *App:* BAIL lists running processes that have network connections, with icon and friendly name.
     When you pick one, BAIL resolves its server(s) (section 4).
   - *Address:* a hostname, URL or IP. URLs are reduced to host + port (443 for `https`).
2. **Measure locally** (in parallel, ~10 s):
   - Your default gateway (ICMP): is your LAN / Wi-Fi fine?
   - A nearby anycast anchor, `1.1.1.1` (ICMP): what does your access line add?
   - The target: ICMP first, then TCP connect to the known port (see section 8, open point 5 for
     closed ports). 10 probes each, 100 ms apart.
3. **Measure from outside** with Globalping (started at the same time as step 2):
   - **Neighbours:** up to 3 probes on *your ISP* (your ASN) in your country, tag `eyeball-network`.
   - **Optimal:** up to 3 probes on `datacenter-network` in your city, falling back to your country.
   - Same protocol as the local check that worked (ICMP or TCP + port), 8 packets each.
4. **Compare and decide** (section 5), show the verdict, save the result.

Your own location (public IP, ASN, city) comes from a single lookup at the start of the test
(see section 8, open point 2). It is only used to choose probes.

---

## 3. Architecture

Cargo workspace plus a Tauri app:

```
BAIL/
├─ crates/
│  ├─ probe/       ICMP, TCP and UDP probes (from GeoPing), stats: min/median/p95, loss, jitter
│  ├─ discovery/   running apps, their connections, icons, known-games matching
│  ├─ remote/      Globalping client: create measurement, poll results, probe selection
│  └─ verdict/     pure comparison logic, heavily unit-tested
├─ app/            Tauri 2 shell (src-tauri) + Svelte UI using Zéro tokens and CSS
├─ data/
│  └─ games.toml   known games: process names, publisher ASNs, ports, regional anchors
└─ .github/workflows/  CI (fmt, clippy, tests) and release (tauri-action)
```

Key Windows APIs and crates (no admin needed for any of them):

| Need | How |
| --- | --- |
| ICMP ping | `IcmpSendEcho2` / `Icmp6SendEcho2` from `iphlpapi` (raw sockets would need admin) |
| TCP ping | `tokio::net::TcpStream::connect` with timeout, timing SYN → SYN/ACK or RST |
| Connections per process | `GetExtendedTcpTable` (`TCP_TABLE_OWNER_PID_ALL`), `GetExtendedUdpTable` (local side only) |
| Process names and icons | `sysinfo` + `SHGetFileInfoW` / `ExtractIconExW` |
| Default gateway | `GetBestRoute2` |
| HTTP (Globalping) | `reqwest` with rustls |
| UI | Tauri 2, Svelte 5, Zéro tokens generated as in `B0SEmc/eq` (`gen-tokens.mjs`) |

Example of the local probe API:

```rust
let target = Target::parse("overwatch.example.net:443")?;
let stats = probe::run(&target, Protocol::Icmp, ProbeOpts { count: 10, interval_ms: 100 }).await?;
// stats.median_ms, stats.p95_ms, stats.loss_pct, stats.jitter_ms
```

---

## 4. Finding a game's servers without admin

Windows shows the remote address of TCP connections per process, but **not** of UDP traffic.
Most games play over UDP, so BAIL combines:

1. **TCP connections of the process**, filtered to the publisher's networks. Example: Overwatch's
   TCP sessions to Blizzard (AS57976) usually point to the same region as the game server.
2. **`data/games.toml`**, a curated list per game:

```toml
[[game]]
name = "Overwatch 2"
process = ["Overwatch.exe"]
asns = [57976]               # Blizzard
tcp_ports = [1119]           # to verify
[game.anchors]               # one stable host per region, used when the game server stays silent
eu = "203.0.113.10"          # placeholder
na = "198.51.100.10"         # placeholder
```

3. **IP → ASN lookup** for connections not in the list, so CDNs (Akamai, Cloudflare...) can be hidden
   and the publisher's own servers shown first.

When the exact game server cannot be pinged, BAIL tests the regional anchor and labels the result
"approximate". The anchor IPs above are placeholders to verify during M2.

---

## 5. Verdict logic

Inputs (medians over the probes):
- `G` gateway RTT and loss, `A` RTT to `1.1.1.1`, `L` your RTT / loss / jitter to the target
- `N` neighbours' RTT to the target (same ISP), `O` datacenter probes' RTT to the target
- Optimal path estimate: `P = A + O`

Rules (first match wins, thresholds tunable in a config file):

| Condition | Verdict | Likely cause shown |
| --- | --- | --- |
| `G` loss > 1 % or `G` > 15 ms | 🔴 Problem detected | Your local network (Wi-Fi, router, cable) |
| `L` loss > 2 % or `L` jitter > 15 ms, and outside probes are clean | 🔴 Problem detected | Your connection |
| Same, and every outside lane (N, O) is lossy or jittery too | 🔴 Problem detected | The server / service itself |
| `L > P + max(20 ms, 30 % of P)` and `N` is close to `L`, or no neighbours answered | 🔴 Problem detected | Your ISP's route to this server |
| `L > P + max(20 ms, 30 % of P)` and `N` is close to `O` | 🔴 Problem detected | Your connection |
| Otherwise | 🟢 Connection seems fine | – |

Example: you see 68 ms to an Overwatch EU server, `1.1.1.1` answers in 9 ms, Paris datacenter probes
see 14 ms, and Orange probes see 65 ms. `P = 23 ms`, so you are 45 ms over and your ISP's other users
are too → red, "Your ISP's route to this server".

"Close" means within 10 ms or 20 %, whichever is larger. A far server that you reach as fast as a
datacenter next to you is green: the distance is nobody's fault.

The `verdict` crate takes these numbers as plain structs, so every row above gets unit tests with
fixtures.

---

## 6. UI (v1)

One window, Zéro styling, light and dark from the system:

1. **Pick:** search box + list of running apps (icon, name, "game" badge for known games) and a
   "Type an address" field.
2. **Testing:** progress for each lane: Your PC, Your ISP (neighbours), Optimal (datacenter).
3. **Result:** big green / red card with the verdict line, then a small bar chart:
   Your path `L` vs Optimal `P` vs Neighbours `N`, with loss and jitter underneath.
   "Details" expands the raw numbers and which probes were used (city, network).
4. **History:** a compact list of past results (target, time, verdict). Stored as JSON in
   `%LOCALAPPDATA%\dev.b0se.bail\history.json`, capped at 50 entries. The portable exe keeps it
   there, next to the WebView2 data Windows already stores for the app.

---

## 7. Milestones

| # | Milestone | Done when |
| --- | --- | --- |
| M0 | Scaffold | Workspace + Tauri app builds on Windows in CI; Zéro tokens and fonts wired in |
| M1 | Local probes | `probe` crate pings ICMP (IcmpSendEcho2) and TCP with stats; ported from GeoPing; tests |
| M2 | App discovery | List of running apps with icons, TCP connections per app, `games.toml` with 5 games, IP → ASN |
| M3 | Globalping | `remote` crate selects neighbours / optimal probes and returns stats; handles 429 and empty probe sets |
| M4 | Verdict | `verdict` crate with the rules in section 5 and fixture tests |
| M5 | UI | Pick → testing → result → history screens in Svelte with Zéro |
| M6 | Release | A tag push builds the portable `bail.exe` and attaches it to a GitHub Release |

**Later (not v1):** stability / jitter mode (minutes-long test, GeoPing-style), macOS and Linux,
live mode with a tray icon, own probes (Fly.io or Cloudflare Containers) if Globalping coverage is
too thin, more games in `games.toml`.

## 8. Open points

1. Globalping's anonymous limit is 250 measurements per hour per IP. One BAIL test creates two
   (neighbours and optimal), three or four when the area has to widen, so a user gets about 60
   tests per hour.
2. The user's location comes from `https://ipinfo.io/json` (no key; IP, city, region, country,
   ASN). Probes: neighbours = same ASN + country on `eyeball-network`; optimal =
   `datacenter-network` in the same city, then the US state, then the country.
3. Verify each game's anchors and ports in `games.toml` (M2).
4. Releases are unsigned at first, so Windows SmartScreen will warn on first run.
5. On Windows a TCP connect to a closed port retries the SYN several times after the reset, so it
   takes seconds and gives no usable RTT. There, a refused port counts as "reachable", not as a
   latency sample, and BAIL falls back to ICMP or the regional anchor.
