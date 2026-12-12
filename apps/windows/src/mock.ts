// In-memory demo backend for `npm run dev:demo` (VITE_MOCK=1) only.
// It never mines: it lets the UI be developed and reviewed in a browser.
// The app shows a DEMO banner whenever this is active.

import type {
  AsicRecord,
  AsicView,
  AuditRow,
  CalcInput,
  CalcResult,
  CoinId,
  CoinView,
  DetectionReport,
  PoolRecord,
  ProfitEstimate,
  SessionRecord,
  Settings,
  StatusView,
  WalletRecord,
} from "./api";

const now = () => Math.floor(Date.now() / 1000);

const hardware: DetectionReport = {
  devices: [
    { id: "cpu0", compute: "cpu", vendor: "Intel", name: "11th Gen Intel(R) Core(TM) i9-11900 @ 2.50GHz", threads: 16, memory_mb: null, driver: null },
    { id: "nvidia0", compute: "gpu", vendor: "NVIDIA", name: "NVIDIA GeForce RTX 3060", threads: null, memory_mb: 12288, driver: "551.86" },
  ],
  warnings: [],
};

const coin = (c: Partial<CoinView> & Pick<CoinView, "coin" | "name" | "algorithm_name">): CoinView => ({
  algorithm: c.algorithm_name.toLowerCase(),
  target_block_time_secs: 60,
  viable_compute: ["gpu"],
  integration: "not_yet_implemented",
  backend: null,
  merge_mined_with: null,
  notes: "",
  hashrate_unit: "H/s",
  status_here: "not_yet_implemented",
  status_label: "Not yet implemented",
  runnable: false,
  ...c,
});

const coins: CoinView[] = [
  coin({ coin: "BTC", name: "Bitcoin", algorithm_name: "SHA-256d", target_block_time_secs: 600, viable_compute: ["asic"], status_here: "hardware_incompatible", status_label: "Hardware incompatible", notes: "ASIC only. ASICs connect to the pool themselves; Phase 2 adds discovery, configuration and monitoring of user-owned ASICs." }),
  coin({ coin: "LTC", name: "Litecoin", algorithm_name: "Scrypt", target_block_time_secs: 150, viable_compute: ["asic"], merge_mined_with: "DOGE", status_here: "hardware_incompatible", status_label: "Hardware incompatible", notes: "ASIC only. Scrypt ASICs merge-mine LTC and DOGE together." }),
  coin({ coin: "DOGE", name: "Dogecoin", algorithm_name: "Scrypt", viable_compute: ["asic"], merge_mined_with: "LTC", status_here: "hardware_incompatible", status_label: "Hardware incompatible", notes: "ASIC only. Scrypt ASICs merge-mine LTC and DOGE together." }),
  coin({ coin: "XMR", name: "Monero", algorithm_name: "RandomX", target_block_time_secs: 120, viable_compute: ["cpu"], integration: "supported_experimental", backend: "xmrig", status_here: "supported_experimental", status_label: "Supported but experimental", runnable: true, notes: "CPU via XMRig, run as a separate process. Experimental until verified with accepted shares on reference hardware. XMRig keeps a 1% developer donation by default." }),
  coin({ coin: "RVN", name: "Ravencoin", algorithm_name: "KAWPOW", notes: "GPU. Planned for Phase 3." }),
  coin({ coin: "ETC", name: "Ethereum Classic", algorithm_name: "Etchash", target_block_time_secs: 13, viable_compute: ["gpu", "asic"], notes: "GPU or Etchash ASIC. Planned for Phase 3." }),
  coin({ coin: "ZEC", name: "Zcash", algorithm_name: "Equihash 200,9", target_block_time_secs: 75, viable_compute: ["asic"], hashrate_unit: "Sol/s", status_here: "hardware_incompatible", status_label: "Hardware incompatible", notes: "ASIC only. GPUs can run Equihash 200,9 but have not been competitive on Zcash since Equihash ASICs arrived in 2018." }),
  coin({ coin: "ERG", name: "Ergo", algorithm_name: "Autolykos v2", target_block_time_secs: 120, notes: "GPU. Planned for Phase 3." }),
];

let settings: Settings = {
  currency: "USD",
  electricity_price_per_kwh: 0.15,
  cpu_power_watts: 65,
  cpu_threads_percent: 50,
  cpu_priority: 1,
  allow_experimental: true,
  min_improvement_percent: 5,
  min_minutes_between_switches: 30,
  max_electricity_cost_per_day: null,
  stop_when_unprofitable: true,
  max_temperature_c: 85,
  xmrig_path: "C:\\Tools\\xmrig-6.22.2\\xmrig.exe",
  randomx_mode: "auto",
  pause_on_battery: true,
  mine_only_when_idle: false,
  idle_minutes: 5,
  auto_stop_unprofitable: false,
};

let pools: PoolRecord[] = [
  { id: 1, coin: "XMR", label: "Example XMR pool", url: "stratum+ssl://xmr.pool.example:443", worker_name: "office-pc", priority: 0, pool_fee_percent: 1, allow_private_host: false, consecutive_failures: 0, cooldown_until: null },
];

let wallets: WalletRecord[] = [
  { id: 1, coin: "XMR", label: "Main payout", address: "4DEMOdemoDEMOdemoDEMOdemoDEMOdemoDEMOdemoDEMOdemoDEMOdemoDEMOdemoDEMOdemoDEMOdemoDEMOdemoDEMOde", address_kind: "Monero primary address", created_at: now() - 86400 },
];

const sessions: SessionRecord[] = [
  { id: 1, coin: "XMR", mode: "manual", pool_url: "stratum+ssl://xmr.pool.example:443", backend: "xmrig", started_at: now() - 7200, ended_at: now() - 3600, end_state: "stopped", end_reason: "stopped by user; worker stopped in 84 ms", shares_accepted: 31, shares_rejected: 0, avg_hashrate_60s: 5290 },
];

const audit: AuditRow[] = [
  { at: now() - 3600, actor: "user", action: "session_stopped", detail: "stopped by user; worker stopped in 84 ms" },
  { at: now() - 7200, actor: "user", action: "session_started", detail: "session #1 XMR worker PID 8812" },
  { at: now() - 7300, actor: "user", action: "backend_trusted", detail: "XMRig C:\\Tools\\xmrig-6.22.2\\xmrig.exe sha256 3f5a1c…9b2e" },
];

let asics: AsicRecord[] = [
  { id: 1, label: "Garage S9", host: "192.168.1.50", port: 4028, coin: "BTC", power_watts: 1350, added_at: now() - 86400, last_seen_at: now(), last_miner: "Antminer S9" },
  { id: 2, label: "Spare L3+", host: "192.168.1.51", port: 4028, coin: "LTC", power_watts: 800, added_at: now() - 86400, last_seen_at: now() - 7200, last_miner: "Antminer L3+" },
];

function asicViews(): AsicView[] {
  return asics.map((a) =>
    a.id === 1
      ? {
          ...a,
          last_seen_at: now(),
          online: true,
          error: null,
          status: {
            miner: "Antminer S9",
            hashrate_now: 13.51e12 + Math.random() * 0.1e12,
            hashrate_avg: 13.49e12,
            accepted: 5120,
            rejected: 7,
            hardware_errors: 41,
            elapsed_secs: 7200,
            pools: [
              { index: 0, url: "stratum+tcp://btc.pool.example:3333", user: "demo.s9", status: "Alive", priority: 0, active: true, accepted: 5120, rejected: 7 },
              { index: 1, url: "stratum+tcp://backup.pool.example:443", user: "demo.s9", status: "Alive", priority: 1, active: false, accepted: 0, rejected: 0 },
            ],
            max_temp_c: 81,
            fans_rpm: [5880, 6120],
            warnings: ["Devs: the miner reported an error: Invalid command"],
          },
        }
      : { ...a, online: false, status: null, error: "miner not reachable: connection timed out" },
  );
}

let status: StatusView = {
  state: { state: "stopped" },
  label: "STOPPED",
  session_id: null,
  worker_pid: null,
  worker_uptime_secs: null,
  live: null,
  notice: null,
};
let startedAt = 0;

function log(action: string, detail: string) {
  audit.unshift({ at: now(), actor: "user", action, detail });
}

function liveStatus(): StatusView {
  if (status.state.state !== "mining") return status;
  const up = now() - startedAt;
  const jitter = () => 5200 + Math.random() * 200;
  return {
    ...status,
    worker_uptime_secs: up,
    live: {
      hashrate_10s: up > 10 ? jitter() : null,
      hashrate_60s: up > 60 ? 5290 : null,
      hashrate_15m: up > 900 ? 5285 : null,
      shares_accepted: Math.floor(up / 40),
      shares_rejected: 0,
      pool: "xmr.pool.example:443",
      algo: "rx/0",
      backend_version: "6.22.2",
      uptime_secs: up,
    },
  };
}

function estimateOne(input: CalcInput): ProfitEstimate {
  const coinsPerDay = (input.hashrate / input.network_hashrate) * (86400 / input.block_time_secs) * input.block_reward;
  const gross = coinsPerDay * input.price;
  const fees = gross * (input.pool_fee_percent / 100);
  const kwh = (input.power_watts * 24) / 1000;
  const electricity = kwh * settings.electricity_price_per_kwh;
  const age = input.data_age_minutes * 60;
  const freshness = age <= 600 ? "fresh" : age <= 3600 ? "stale" : "expired";
  return {
    coin: input.coin,
    coins_per_day: coinsPerDay,
    gross_revenue_per_day: gross,
    pool_fees_per_day: fees,
    electricity_kwh_per_day: kwh,
    electricity_cost_per_day: electricity,
    other_costs_per_day: 0,
    net_profit_per_day: gross - fees - electricity,
    data_age_secs: age,
    freshness,
    confidence: freshness === "fresh" ? (input.hashrate_measured ? "high" : "medium") : "low",
  };
}

function estimate(inputs: CalcInput[]): CalcResult {
  const rows = inputs.map((input) => {
    const c = coins.find((x) => x.coin === input.coin)!;
    const e = estimateOne(input);
    const perHs = e.gross_revenue_per_day > 0 ? (e.gross_revenue_per_day - e.pool_fees_per_day) / input.hashrate : 0;
    return { coin: input.coin, status: c.status_here, estimate: e, break_even_hashrate: perHs > 0 ? e.electricity_cost_per_day / perHs : null, error: null };
  });
  const runnable = (id: CoinId) => coins.find((c) => c.coin === id)?.runnable ?? false;
  const eligible = rows.filter((r) => runnable(r.coin) && r.estimate.freshness !== "expired").map((r) => r.estimate);
  eligible.sort((a, b) => b.net_profit_per_day - a.net_profit_per_day);
  const excluded = rows
    .filter((r) => !eligible.includes(r.estimate))
    .map((r) => ({
      coin: r.coin,
      reason:
        r.estimate.freshness === "expired" && runnable(r.coin)
          ? ({ kind: "data_expired" } as const)
          : r.status === "hardware_incompatible"
            ? ({ kind: "hardware_incompatible" } as const)
            : ({ kind: "not_implemented" } as const),
    }));
  const best = eligible[0];
  const decision: CalcResult["decision"] = !best
    ? { action: "stop", cause: { kind: "no_eligible_coin" } }
    : best.net_profit_per_day < 0 && settings.stop_when_unprofitable
      ? { action: "stop", cause: { kind: "unprofitable", best_net_per_day: best.net_profit_per_day } }
      : { action: "start", coin: best.coin };
  return {
    currency: settings.currency,
    rows,
    ranking: { eligible, excluded },
    decision,
    policy: { min_improvement_fraction: settings.min_improvement_percent / 100, min_improvement_per_day: 0, min_secs_between_switches: settings.min_minutes_between_switches * 60 },
  };
}

const delay = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function mockInvoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  await delay(120);
  const a = args as any;
  const result = ((): unknown => {
    switch (cmd) {
      case "get_overview":
        return { app_version: "0.1.0-demo", settings, hardware, status: liveStatus(), log_path: "C:\\Users\\demo\\AppData\\Roaming\\ai.cyberlab.miner\\logs\\cyberlab-miner.log" };
      case "list_coins":
        return coins.map((c) => ({ ...c, runnable: c.status_here === "supported_tested" || (c.status_here === "supported_experimental" && settings.allow_experimental) }));
      case "detect_hardware":
        return hardware;
      case "get_settings":
        return settings;
      case "save_settings":
        settings = { ...a.settings, xmrig_path: settings.xmrig_path };
        log("settings_changed", "settings updated");
        return settings;
      case "list_pools":
        return pools;
      case "save_pool": {
        const input = a.input;
        if (!/^(stratum\+(tcp|ssl|tls):\/\/)?[a-z0-9.-]+:\d+$/i.test(input.url)) throw "pool address needs a host and port, e.g. stratum+tcp://pool.example.com:3333";
        const id = input.id ?? Math.max(0, ...pools.map((p) => p.id)) + 1;
        pools = [...pools.filter((p) => p.id !== id), { ...input, id, consecutive_failures: 0, cooldown_until: null }];
        return pools;
      }
      case "delete_pool":
        pools = pools.filter((p) => p.id !== a.id);
        return pools;
      case "list_wallets":
        return wallets;
      case "save_wallet": {
        const words = String(a.input.address).trim().split(/\s+/);
        if (words.length >= 12) throw "this looks like a seed phrase. Never enter it here: mining only needs a public payout address";
        wallets = [...wallets, { id: Math.max(0, ...wallets.map((w) => w.id)) + 1, ...a.input, address_kind: "Monero primary address", created_at: now() }];
        return wallets;
      }
      case "delete_wallet":
        wallets = wallets.filter((w) => w.id !== a.id);
        return wallets;
      case "inspect_backend":
        return { path: a.path, file_name: String(a.path).split(/[\\/]/).pop(), sha256: "3f5a1c0d9e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b9b2e", size_bytes: 8_734_208, trusted: a.path === settings.xmrig_path, looks_like_xmrig: /xmrig/i.test(a.path) };
      case "trust_backend":
        settings = { ...settings, xmrig_path: a.path };
        log("backend_trusted", `XMRig ${a.path}`);
        return settings;
      case "start_session":
        if (!settings.allow_experimental) throw "XMR support is experimental: turn on experimental integrations in Settings to use it";
        startedAt = now();
        status = { state: { state: "mining", coin: a.input.coin, since: startedAt }, label: "MINING", session_id: 2, worker_pid: 10432, worker_uptime_secs: 0, live: null, notice: null };
        log("session_started", `session #2 ${a.input.coin} worker PID 10432`);
        return liveStatus();
      case "pause_session":
        status = { ...status, state: { state: "paused", coin: "XMR", reason: { by: "user" } }, label: "PAUSED", worker_pid: null, live: null };
        return status;
      case "resume_session":
        startedAt = now();
        status = { ...status, state: { state: "mining", coin: "XMR", since: startedAt }, label: "MINING", worker_pid: 10520 };
        return liveStatus();
      case "stop_session":
        status = { state: { state: "stopped" }, label: "STOPPED", session_id: null, worker_pid: null, worker_uptime_secs: null, live: null, notice: null };
        log("session_stopped", "stopped by user; worker stopped in 91 ms");
        return status;
      case "get_status":
        return liveStatus();
      case "dismiss_notice":
        status = { ...status, notice: null };
        return liveStatus();
      case "list_sessions":
        return sessions;
      case "list_audit":
        return audit;
      case "estimate_profitability":
        return estimate(a.inputs);
      case "get_system": {
        const required = settings.randomx_mode === "light" ? 400 : 2600;
        const free = 410;
        return {
          readings: { total_memory_mb: 3993, available_memory_mb: free, on_ac_power: true, battery_percent: 87, idle_secs: 2 },
          required_free_mb: required,
          randomx_mode: settings.randomx_mode,
          blockers: free < required ? [`only ${free} MB of memory is free and the miner needs about ${(required / 1024).toFixed(1)} GB. Close other programs, or choose light mode in Settings`] : [],
        };
      }
      case "fetch_market_data":
        return {
          currency: settings.currency,
          fetched_at: now(),
          snapshots: [
            { coin: "XMR", network_hashrate: 5.68e9, block_reward: 0.6, block_time_secs: 120, price: 150, fetched_at: now(), source: "xmrchain.net · prices CoinGecko (demo figures)" },
            { coin: "BTC", network_hashrate: 9.3e20, block_reward: 3.125, block_time_secs: 600, price: 100000, fetched_at: now(), source: "mempool.space · prices CoinGecko (demo figures)" },
          ],
          errors: [{ coin: "RVN", message: "no free live network source for RVN yet; enter its figures by hand" }],
        };
      case "list_asics":
        return asics;
      case "asic_statuses":
        return asicViews();
      case "add_asic": {
        if (!/^(10|192\.168|172\.(1[6-9]|2\d|3[01]))\./.test(a.input.host)) throw "only miners on your local network can be added (addresses such as 192.168.x.x or 10.x.x.x)";
        throw `no miner answered at ${a.input.host}:${a.input.port ?? 4028} (demo mode has no network). Check the address and that the miner's API is on.`;
      }
      case "remove_asic":
        asics = asics.filter((x) => x.id !== a.id);
        return asics;
      case "scan_network":
        return [{ ip: "192.168.1.50", port: 4028, miner: "Antminer S9" }];
      case "switch_asic_pool":
        throw "the miner refused this command (Access denied to 'switchpool' command). Its API allows read-only access from this computer; change pools in the miner's web page instead";
      default:
        throw `demo backend has no command ${cmd}`;
    }
  })();
  return structuredClone(result) as T;
}
