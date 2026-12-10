<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type Measure = { rtt_ms: number; loss_pct: number; jitter_ms: number };
  type ProbeResult = {
    city: string;
    country: string;
    network: string;
    rtt_ms: number | null;
    loss_pct: number;
  };
  type TestResult = {
    target: string;
    ip: string;
    protocol: "icmp" | "tcp";
    verdict: { verdict: "fine" } | { verdict: "problem"; cause: string };
    headline: string;
    cause: string | null;
    lanes: {
      you: Measure;
      best: Measure | null;
      neighbours: Measure | null;
      gateway: Measure | null;
      anchor: Measure | null;
    };
    location: { city: string | null; country: string; isp: string | null } | null;
    outside_note: string | null;
    neighbour_probes: ProbeResult[];
    optimal_probes: ProbeResult[];
  };
  type Entry = {
    at: number;
    target: string;
    fine: boolean;
    cause: string | null;
    you_ms: number;
    best_ms: number | null;
  };

  type AppRow = { process: string; name: string; game: boolean; servers: number };
  type ServerRow = {
    addr: string;
    connections: number;
    network: { asn: number; holder: string } | null;
    publisher: boolean;
  };
  type AppServers = { name: string; servers: ServerRow[]; note: string | null };

  let apps = $state<AppRow[]>([]);
  let appsLoaded = $state(false);
  let filter = $state("");
  let picked = $state<AppRow | null>(null);
  let pickedServers = $state<AppServers | null>(null);
  let loadingServers = $state(false);
  let chosen = $state<string | null>(null);

  let input = $state("");
  let running = $state(false);
  let result = $state<TestResult | null>(null);
  let error = $state<string | null>(null);
  let history = $state<Entry[]>([]);
  let details = $state(false);
  let version = $state<string | null>(null);

  invoke<{ version: string }>("app_info")
    .then((info) => (version = info.version))
    .catch(() => (version = null));
  invoke<Entry[]>("history")
    .then((h) => (history = h))
    .catch(() => {});

  async function loadApps() {
    try {
      apps = await invoke<AppRow[]>("list_apps");
    } catch {
      apps = [];
    }
    appsLoaded = true;
  }
  loadApps();

  async function pick(app: AppRow) {
    if (picked?.process === app.process) {
      picked = null;
      pickedServers = null;
      return;
    }
    picked = app;
    pickedServers = null;
    chosen = null;
    loadingServers = true;
    try {
      pickedServers = await invoke<AppServers>("app_servers", { process: app.process });
      chosen = pickedServers.servers[0]?.addr ?? null;
    } catch (err) {
      pickedServers = { name: app.name, servers: [], note: String(err) };
    } finally {
      loadingServers = false;
    }
  }

  const shown = $derived(
    apps.filter((a) => !filter.trim() || `${a.name} ${a.process}`.toLowerCase().includes(filter.trim().toLowerCase())),
  );

  async function test(e?: SubmitEvent, fromApp = false) {
    e?.preventDefault();
    const target = fromApp ? chosen : input.trim();
    if (!target || running) return;
    running = true;
    error = null;
    details = false;
    try {
      result = await invoke<TestResult>("run_test", {
        input: target,
        label: fromApp ? picked?.name : null,
      });
      history = await invoke<Entry[]>("history");
    } catch (err) {
      result = null;
      error = String(err);
    } finally {
      running = false;
    }
  }

  function again(target: string) {
    input = target;
    test();
  }

  const ms = (v: number) => (v < 10 ? v.toFixed(1) : Math.round(v).toString());
  const pct = (v: number) => Math.round(v).toString();

  // The bars share one scale: the slowest lane fills the track.
  const rows = $derived.by(() => {
    if (!result) return [];
    const l = result.lanes;
    const list: { label: string; hint: string; m: Measure; you?: boolean }[] = [
      { label: "Your PC", hint: `${result.protocol.toUpperCase()} to ${result.ip}`, m: l.you, you: true },
    ];
    if (l.best)
      list.push({ label: "Best path near you", hint: "Your line to 1.1.1.1, plus datacenters near you", m: l.best });
    if (l.neighbours)
      list.push({ label: "Others on your ISP", hint: result.location?.isp ?? "Same network as you", m: l.neighbours });
    const max = Math.max(...list.map((r) => r.m.rtt_ms), 1);
    return list.map((r) => ({ ...r, width: Math.max(2, (r.m.rtt_ms / max) * 100) }));
  });

  function ago(at: number) {
    const s = Date.now() / 1000 - at;
    if (s < 60) return "Just now";
    if (s < 3600) return `${Math.floor(s / 60)} min ago`;
    const d = new Date(at * 1000);
    const today = new Date().toDateString() === d.toDateString();
    const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    return today ? `Today at ${time}` : `${d.toLocaleDateString()} at ${time}`;
  }
</script>

<main>
  <header class="rise" style="--i: 0">
    <h1 class="type-display">BAIL</h1>
    <p class="type-body-lg lede">Find out whether the lag comes from you or from the server.</p>
  </header>

  <section class="card rise" style="--i: 1">
    <div class="title-row">
      <h2 class="type-mid">Pick what to test</h2>
      <button class="btn ghost small" onclick={loadApps} disabled={running}>Refresh</button>
    </div>

    {#if apps.length > 6}
      <input class="field" placeholder="Search apps" bind:value={filter} aria-label="Search apps" />
    {/if}
    {#if appsLoaded && apps.length === 0}
      <p class="type-body muted">No app with internet connections was found. Type a website or an address below.</p>
    {/if}
    {#if shown.length}
      <ul class="apps">
        {#each shown.slice(0, 8) as a (a.process)}
          <li>
            <button class="app-row" class:picked={picked?.process === a.process} onclick={() => pick(a)} disabled={running}>
              <span class="type-label grow ellipsis">{a.name}</span>
              {#if a.game}<span class="st" style="--c: var(--accent-2)">Game</span>{/if}
              <span class="type-small muted">
                {a.servers === 0 ? "UDP only" : a.servers === 1 ? "1 server" : `${a.servers} servers`}
              </span>
            </button>
            {#if picked?.process === a.process}
              <div class="servers">
                {#if loadingServers}
                  <p class="type-small muted"><span class="spinner small-spin" aria-hidden="true"></span> Looking up its servers…</p>
                {:else if pickedServers}
                  {#each pickedServers.servers as srv (srv.addr)}
                    <label class="server-row">
                      <input type="radio" name="server" value={srv.addr} bind:group={chosen} />
                      <span class="type-body grow ellipsis">{srv.addr}</span>
                      <span class="type-small muted ellipsis holder">{srv.network?.holder ?? "Unknown network"}</span>
                      {#if srv.publisher}<span class="st" style="--c: var(--good)">Publisher</span>{/if}
                    </label>
                  {/each}
                  {#if pickedServers.note}<p class="type-small muted">{pickedServers.note}</p>{/if}
                  {#if pickedServers.servers.length}
                    <button class="btn primary run-app" onclick={() => test(undefined, true)} disabled={running || !chosen}>
                      {#if running}<span class="spinner" aria-hidden="true"></span> Testing…{:else}Test {a.name}{/if}
                    </button>
                  {/if}
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    <p class="type-small muted or">Or type a website or an address. Add a port, such as <span class="kbd">:443</span>, for servers that ignore pings.</p>
    <form class="row" onsubmit={(e) => test(e)}>
      <input
        class="field grow"
        placeholder="example.com or 1.1.1.1"
        bind:value={input}
        aria-label="Website or address"
        spellcheck="false"
        autocomplete="off"
      />
      <button class="btn primary" type="submit" disabled={running || !input.trim()}>
        {#if running}<span class="spinner" aria-hidden="true"></span> Testing…{:else}Run a test{/if}
      </button>
    </form>
    {#if running}
      <p class="type-small muted">Measuring from your PC and from probes near you. This takes about 10 seconds.</p>
    {/if}
    {#if error}
      <p class="type-body bad" role="alert">{error}</p>
    {/if}
  </section>

  {#if result && !running}
    <section class="card verdict rise" class:fine={!result.cause} style="--i: 0">
      <div class="headline">
        <span class="dot" aria-hidden="true"></span>
        <h2 class="type-title-lg">{result.headline}</h2>
      </div>
      {#if result.cause}
        <p class="type-body-lg cause">Likely cause: {result.cause}.</p>
      {:else}
        <p class="type-body-lg cause">You reach {result.target} about as fast as the best path from your area.</p>
      {/if}

      <div class="bars">
        {#each rows as r (r.label)}
          <div class="bar-row">
            <div class="bar-label">
              <span class="type-label">{r.label}</span>
              <span class="type-small muted">{r.hint}</span>
            </div>
            <div class="track" aria-hidden="true">
              <div class="fill" class:you={r.you} style="width: {r.width}%"></div>
            </div>
            <div class="figures type-body">
              <span><b>{ms(r.m.rtt_ms)}</b> ms</span>
              <span class:bad={r.m.loss_pct > 2}>loss <b>{pct(r.m.loss_pct)}</b> %</span>
              <span class:bad={r.m.jitter_ms > 15}>jitter <b>{ms(r.m.jitter_ms)}</b> ms</span>
            </div>
          </div>
        {/each}
      </div>

      <p class="type-small muted">
        {#if result.lanes.gateway}Your router {ms(result.lanes.gateway.rtt_ms)} ms
          {#if result.lanes.gateway.loss_pct > 0}({pct(result.lanes.gateway.loss_pct)} % loss){/if} ·
        {/if}
        {#if result.lanes.anchor}1.1.1.1 {ms(result.lanes.anchor.rtt_ms)} ms ·
        {/if}
        {#if result.location}From {result.location.city ?? result.location.country}{/if}
      </p>
      {#if result.outside_note}
        <p class="type-small muted">{result.outside_note}</p>
      {/if}

      {#if result.optimal_probes.length || result.neighbour_probes.length}
        <button class="btn ghost small details-toggle" onclick={() => (details = !details)}>
          {details ? "Hide the probes" : "Show the probes"}
        </button>
        {#if details}
          <div class="probes type-small">
            {#each [["Datacenters near you", result.optimal_probes], ["Others on your ISP", result.neighbour_probes]] as const as [title, probes] (title)}
              {#if probes.length}
                <span class="eyebrow">{title}</span>
                {#each probes as p, i (i)}
                  <div class="probe">
                    <span>{p.city}, {p.country} · {p.network}</span>
                    <span>{p.rtt_ms === null ? "No answer" : `${ms(p.rtt_ms)} ms`}{p.loss_pct > 0 ? ` · ${pct(p.loss_pct)} % loss` : ""}</span>
                  </div>
                {/each}
              {/if}
            {/each}
          </div>
        {/if}
      {/if}
    </section>
  {/if}

  {#if history.length}
    <section class="card rise" style="--i: 2">
      <h2 class="type-mid">Recent tests</h2>
      <ul class="history">
        {#each history.slice(0, 8) as h (h.at + h.target)}
          <li>
            <button class="history-row" onclick={() => again(h.target)} title="Test {h.target} again">
              <span class="st" style="--c: var({h.fine ? '--good' : '--bad'})">{h.fine ? "Fine" : "Problem"}</span>
              <span class="type-body grow ellipsis">{h.target}</span>
              <span class="type-small muted">{ms(h.you_ms)} ms{#if h.best_ms !== null} / best {ms(h.best_ms)} ms{/if}</span>
              <span class="type-small muted when">{ago(h.at)}</span>
            </button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  <footer class="type-small muted">
    {#if version}Version {version}{:else}Preview in a browser{/if}
  </footer>
</main>

<style>
  main {
    max-width: 680px;
    margin: 0 auto;
    padding: 48px 24px 24px;
    display: flex;
    flex-direction: column;
    gap: 28px;
    min-height: 100vh;
  }
  .lede {
    color: var(--fg-2);
    margin: 8px 0 0;
  }
  .card {
    background: var(--surface);
    box-shadow: var(--shadow-card);
    border-radius: var(--radius);
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .card p {
    margin: 0;
  }
  .row {
    display: flex;
    gap: 8px;
    margin-top: 4px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .title-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .apps {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .app-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    height: var(--ctl-md);
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    text-align: left;
    transition: background var(--t-fast);
  }
  .app-row:hover:not(:disabled),
  .app-row.picked {
    background: var(--surface-2);
  }
  .servers {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 12px 12px;
  }
  .server-row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: var(--ctl-sm);
    cursor: pointer;
  }
  .server-row input {
    margin: 0;
  }
  .holder {
    max-width: 45%;
  }
  .run-app {
    align-self: flex-start;
    margin-top: 6px;
  }
  .small-spin {
    display: inline-block;
    width: 12px;
    height: 12px;
    border-width: 2px;
    vertical-align: -2px;
  }
  .or {
    margin-top: 4px;
  }
  .btn .spinner {
    width: 14px;
    height: 14px;
    border-width: 2px;
  }

  /* The verdict: one colour for the whole card, a dot and the words. */
  .verdict {
    --c: var(--bad);
    background: color-mix(in srgb, var(--c) 8%, var(--surface));
    box-shadow:
      var(--shadow-card),
      inset 0 0 0 1px color-mix(in srgb, var(--c) 30%, transparent);
  }
  .verdict.fine {
    --c: var(--good);
  }
  .headline {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .headline h2 {
    color: var(--c);
  }
  .dot {
    width: 12px;
    height: 12px;
    border-radius: var(--radius-dot);
    background: var(--c);
  }
  .cause {
    color: var(--fg);
  }

  .bars {
    display: flex;
    flex-direction: column;
    gap: 14px;
    margin: 8px 0 4px;
  }
  .bar-row {
    display: grid;
    grid-template-columns: 1fr;
    gap: 6px;
  }
  .bar-label {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }
  .track {
    height: 8px;
    border-radius: var(--radius-mark);
    background: var(--surface-3);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    border-radius: var(--radius-mark);
    background: var(--fg-4);
    transition: width var(--t-slow) var(--ease-out);
  }
  .fill.you {
    background: var(--accent);
  }

  /* Summary figures sit in a line, separated by a hairline. */
  .figures {
    display: flex;
    color: var(--fg-2);
  }
  .figures > span + span {
    margin-left: 12px;
    padding-left: 12px;
    border-left: 1px solid var(--line-2);
  }
  .figures b {
    color: var(--fg);
    font-weight: 600;
  }
  .bad,
  .bad b {
    color: var(--bad);
  }

  .details-toggle {
    align-self: flex-start;
  }
  .probes {
    display: flex;
    flex-direction: column;
    gap: 6px;
    color: var(--fg-2);
  }
  .probes .eyebrow {
    margin-top: 6px;
  }
  .probe {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }

  .history {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }
  .history-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 10px;
    margin: 0 -10px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    text-align: left;
    transition: background var(--t-fast);
  }
  .history-row:hover {
    background: var(--surface-2);
  }
  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .when {
    min-width: 92px;
    text-align: right;
  }
  footer {
    margin-top: auto;
  }
</style>
