<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type Stats = {
    sent: number;
    received: number;
    loss_pct: number;
    median_ms: number;
    p95_ms: number;
    jitter_ms: number;
  };
  type Report = {
    addr: string;
    protocol: "icmp" | "tcp" | "udp";
    stats: Stats | null;
    refused: number;
    errors: string[];
  };
  type LocalTest = { target: string; ip: string; icmp: Report; tcp: Report | null };

  let input = $state("");
  let running = $state(false);
  let result = $state<LocalTest | null>(null);
  let error = $state<string | null>(null);
  let version = $state<string | null>(null);

  invoke<{ version: string }>("app_info")
    .then((info) => (version = info.version))
    .catch(() => (version = null));

  async function test(e: SubmitEvent) {
    e.preventDefault();
    if (!input.trim() || running) return;
    running = true;
    error = null;
    try {
      result = await invoke<LocalTest>("local_test", { input });
    } catch (err) {
      result = null;
      error = String(err);
    } finally {
      running = false;
    }
  }

  const label = { icmp: "Ping (ICMP)", tcp: "TCP connect", udp: "UDP" };
  const ms = (v: number) => (v < 10 ? v.toFixed(1) : Math.round(v).toString());
</script>

<main>
  <header class="rise" style="--i: 0">
    <h1 class="type-display">BAIL</h1>
    <p class="type-body-lg lede">Find out whether the lag comes from you or from the server.</p>
  </header>

  <section class="card rise" style="--i: 1">
    <h2 class="type-mid">Pick what to test</h2>
    <p class="type-body muted">
      Running apps will be listed here. For now, type a website or an address. Add a port, such
      as <span class="kbd">:443</span>, to test TCP too.
    </p>
    <form class="row" onsubmit={test}>
      <input
        class="field grow"
        placeholder="example.com:443 or 1.1.1.1"
        bind:value={input}
        aria-label="Website or address"
        spellcheck="false"
        autocomplete="off"
      />
      <button class="btn primary" type="submit" disabled={running || !input.trim()}>
        {#if running}<span class="spinner" aria-hidden="true"></span> Testing…{:else}Run a test{/if}
      </button>
    </form>
    {#if error}
      <p class="type-body bad" role="alert">{error}.</p>
    {/if}
  </section>

  {#if result}
    <section class="card rise" style="--i: 0">
      <h2 class="type-mid">Your PC</h2>
      <p class="type-small muted">{result.target} · {result.ip}</p>
      {#each [result.icmp, result.tcp] as report (report?.protocol)}
        {#if report}
          <div class="lane">
            <span class="type-label">{label[report.protocol]}</span>
            {#if report.stats && report.stats.received > 0}
              <span class="figures type-body">
                <span><b>{ms(report.stats.median_ms)}</b> ms</span>
                <span>jitter <b>{ms(report.stats.jitter_ms)}</b> ms</span>
                <span class:bad={report.stats.loss_pct > 0}>
                  loss <b>{Math.round(report.stats.loss_pct)}</b> %
                </span>
              </span>
            {:else if report.refused > 0}
              <span class="type-body muted">Port closed, but the host answers.</span>
            {:else}
              <span class="type-body muted">No answer.</span>
            {/if}
          </div>
        {/if}
      {/each}
    </section>
  {/if}

  <footer class="type-small muted">
    {#if version}Version {version}{:else}Preview in a browser{/if}
  </footer>
</main>

<style>
  main {
    max-width: 640px;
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
  .btn .spinner {
    width: 14px;
    height: 14px;
    border-width: 2px;
  }
  .lane {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 16px;
    padding-top: 12px;
    border-top: 1px solid var(--line);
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
  footer {
    margin-top: auto;
  }
</style>
