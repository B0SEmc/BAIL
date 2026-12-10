<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  type AppInfo = { version: string };

  let target = $state("");
  let version = $state<string | null>(null);

  invoke<AppInfo>("app_info")
    .then((info) => (version = info.version))
    .catch(() => (version = null));
</script>

<main>
  <header class="rise" style="--i: 0">
    <h1 class="type-display">BAIL</h1>
    <p class="type-body-lg lede">Find out whether the lag comes from you or from the server.</p>
  </header>

  <section class="card rise" style="--i: 1">
    <h2 class="type-mid">Pick what to test</h2>
    <p class="type-body muted">
      Running apps will be listed here. For now, type a website or an address.
    </p>
    <form class="row" onsubmit={(e) => e.preventDefault()}>
      <input
        class="field grow"
        placeholder="example.com or 1.1.1.1"
        bind:value={target}
        aria-label="Website or address"
      />
      <button class="btn primary" type="submit" disabled title="Tests arrive in a later version">
        Run a test
      </button>
    </form>
  </section>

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
  footer {
    margin-top: auto;
  }
</style>
