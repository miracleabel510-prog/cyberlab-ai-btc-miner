// Typed wrappers for the Rust commands in src-tauri/src/commands.rs.
// Types mirror the serde output of the Rust structs exactly.

import { invoke } from "@tauri-apps/api/core";
import { mockInvoke } from "./mock";

export const DEMO_MODE = import.meta.env.VITE_MOCK === "1";

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return DEMO_MODE ? await mockInvoke<T>(cmd, args) : await invoke<T>(cmd, args);
  } catch (e) {
    throw new Error(typeof e === "string" ? e : e instanceof Error ? e.message : String(e));
  }
}

// ------------------------------------------------------------------ types

export type CoinId = "BTC" | "LTC" | "DOGE" | "XMR" | "RVN" | "ETC" | "ZEC" | "ERG";
export type ComputeClass = "cpu" | "gpu" | "asic";
export type BackendKind = "xmrig" | "trex" | "teamredminer";

export const BACKEND_NAME: Record<BackendKind, string> = {
  xmrig: "XMRig",
  trex: "T-Rex",
  teamredminer: "TeamRedMiner",
};
export type SupportStatus =
  | "supported_tested"
  | "supported_experimental"
  | "hardware_incompatible"
  | "not_yet_implemented";

export type StopReason =
  | { kind: "user_requested" }
  | { kind: "app_closing" }
  | { kind: "unprofitable" }
  | { kind: "limit_exceeded"; detail: string };

export type PauseReason = { by: "user" } | { by: "guard"; detail: string };

export type SessionState =
  | { state: "stopped" }
  | { state: "start_requested"; coin: CoinId }
  | { state: "mining"; coin: CoinId; since: number }
  | { state: "paused"; coin: CoinId; reason: PauseReason }
  | { state: "switching"; from: CoinId; to: CoinId }
  | { state: "stopping"; reason: StopReason }
  | { state: "failed"; reason: string };

export interface GpuDeviceStats {
  index: number;
  name: string | null;
  hashrate: number | null;
  temperature_c: number | null;
  power_w: number | null;
  fan_percent: number | null;
}

export interface LiveStats {
  hashrate_10s: number | null;
  hashrate_60s: number | null;
  hashrate_15m: number | null;
  hashrate_long: number | null;
  shares_accepted: number;
  shares_rejected: number;
  pool: string | null;
  algo: string | null;
  backend_version: string | null;
  uptime_secs: number | null;
  devices: GpuDeviceStats[];
  max_temperature_c: number | null;
  power_watts: number | null;
}

export interface SmartRow {
  coin: CoinId;
  gross_per_day: number;
  electricity_per_day: number;
  net_per_day: number;
  hashrate_measured: boolean;
}

export interface SmartView {
  coins: CoinId[];
  evaluated_at: number | null;
  next_evaluation_at: number | null;
  last_switch_at: number | null;
  decision: string | null;
  ranking: SmartRow[];
  missing: { coin: CoinId; reason: string }[];
}

export interface StatusView {
  state: SessionState;
  label: string;
  session_id: number | null;
  mode: "manual" | "smart";
  backend: BackendKind | null;
  backend_fee_percent: number | null;
  worker_pid: number | null;
  worker_uptime_secs: number | null;
  live: LiveStats | null;
  smart: SmartView | null;
  notice: string | null;
}

export interface Device {
  id: string;
  compute: ComputeClass;
  vendor: string;
  name: string;
  threads: number | null;
  memory_mb: number | null;
  driver: string | null;
  usable_for_mining: boolean;
  note: string | null;
}

export interface DetectionReport {
  devices: Device[];
  warnings: string[];
}

export interface Settings {
  currency: string;
  electricity_price_per_kwh: number;
  cpu_power_watts: number;
  cpu_threads_percent: number;
  cpu_priority: number;
  allow_experimental: boolean;
  min_improvement_percent: number;
  min_minutes_between_switches: number;
  max_electricity_cost_per_day: number | null;
  stop_when_unprofitable: boolean;
  max_temperature_c: number | null;
  xmrig_path: string | null;
  randomx_mode: "auto" | "fast" | "light";
  pause_on_battery: boolean;
  mine_only_when_idle: boolean;
  idle_minutes: number;
  auto_stop_unprofitable: boolean;
  trex_path: string | null;
  teamredminer_path: string | null;
  gpu_power_watts: number;
  max_gpu_power_watts: number | null;
  smart_hashrates: Partial<Record<CoinId, number>>;
  check_updates_on_start: boolean;
}

export interface UpdateInfo {
  current: string;
  latest: string | null;
  newer: boolean;
  url: string | null;
  published_at: string | null;
  checked_at: number;
  error: string | null;
}

export interface MeasuredHashrate {
  coin: CoinId;
  hashrate: number;
  samples: number;
}

export interface SystemReadings {
  total_memory_mb: number | null;
  available_memory_mb: number | null;
  on_ac_power: boolean | null;
  battery_percent: number | null;
  idle_secs: number | null;
}

export interface SystemView {
  readings: SystemReadings;
  required_free_mb: number;
  gpu_required_free_mb: number;
  randomx_mode: "auto" | "fast" | "light";
  blockers: string[];
}

export interface MarketSnapshot {
  coin: CoinId;
  network_hashrate: number;
  block_reward: number;
  block_time_secs: number;
  price: number;
  fetched_at: number;
  source: string;
}

export interface MarketReport {
  currency: string;
  fetched_at: number;
  snapshots: MarketSnapshot[];
  errors: { coin: CoinId; message: string }[];
}

export interface Overview {
  app_version: string;
  settings: Settings;
  hardware: DetectionReport | null;
  status: StatusView;
  log_path: string;
  update: UpdateInfo | null;
}

export interface CoinView {
  coin: CoinId;
  name: string;
  algorithm: string;
  target_block_time_secs: number;
  viable_compute: ComputeClass[];
  integration: SupportStatus;
  backends: BackendKind[];
  merge_mined_with: CoinId | null;
  notes: string;
  algorithm_name: string;
  hashrate_unit: string;
  status_here: SupportStatus;
  status_label: string;
  runnable: boolean;
  backend_here: BackendKind | null;
  dev_fee_percent: number | null;
}

export interface PoolRecord {
  id: number;
  coin: CoinId;
  label: string;
  url: string;
  worker_name: string;
  priority: number;
  pool_fee_percent: number;
  allow_private_host: boolean;
  consecutive_failures: number;
  cooldown_until: number | null;
  has_password: boolean;
}

export interface PoolInput {
  id: number | null;
  coin: CoinId;
  label: string;
  url: string;
  worker_name: string;
  priority: number;
  pool_fee_percent: number;
  allow_private_host: boolean;
  /** undefined keeps the stored password, "" removes it. */
  password?: string;
}

export interface WalletRecord {
  id: number;
  coin: CoinId;
  label: string;
  address: string;
  address_kind: string;
  created_at: number;
}

export interface BackendInspection {
  backend: BackendKind;
  path: string;
  file_name: string;
  sha256: string;
  size_bytes: number;
  trusted: boolean;
  looks_like_expected: boolean;
}

export interface SessionRecord {
  id: number;
  coin: string;
  mode: string;
  pool_url: string;
  backend: string;
  started_at: number;
  ended_at: number | null;
  end_state: string | null;
  end_reason: string | null;
  shares_accepted: number;
  shares_rejected: number;
  avg_hashrate_60s: number | null;
}

export interface AuditRow {
  at: number;
  actor: string;
  action: string;
  detail: string;
}

export interface CalcInput {
  coin: CoinId;
  hashrate: number;
  power_watts: number;
  hashrate_measured: boolean;
  network_hashrate: number;
  block_reward: number;
  block_time_secs: number;
  price: number;
  pool_fee_percent: number;
  data_age_minutes: number;
  source: string;
}

export interface ProfitEstimate {
  coin: CoinId;
  coins_per_day: number;
  gross_revenue_per_day: number;
  pool_fees_per_day: number;
  electricity_kwh_per_day: number;
  electricity_cost_per_day: number;
  other_costs_per_day: number;
  net_profit_per_day: number;
  data_age_secs: number;
  freshness: "fresh" | "stale" | "expired";
  confidence: "high" | "medium" | "low";
}

export type ExclusionReason =
  | { kind: "not_enabled" }
  | { kind: "not_implemented" }
  | { kind: "hardware_incompatible" }
  | { kind: "experimental_not_allowed" }
  | { kind: "data_expired" }
  | { kind: "pool_cooling_down"; until: number }
  | { kind: "electricity_limit"; cost_per_day: number; limit_per_day: number };

export type StayReason =
  | { kind: "manual_override" }
  | { kind: "already_best" }
  | { kind: "no_alternative" }
  | { kind: "current_data_unavailable" }
  | { kind: "manual_override_not_runnable"; coin: CoinId }
  | { kind: "too_soon"; retry_in_secs: number }
  | { kind: "improvement_too_small"; gain_per_day: number; required_per_day: number };

export type StopCause =
  | { kind: "no_eligible_coin" }
  | { kind: "unprofitable"; best_net_per_day: number }
  | { kind: "electricity_limit"; cost_per_day: number; limit_per_day: number };

export type Decision =
  | { action: "start"; coin: CoinId }
  | { action: "stay"; reason: StayReason }
  | { action: "switch"; from: CoinId; to: CoinId; gain_per_day: number | null }
  | { action: "defer_share_in_flight" }
  | { action: "stop"; cause: StopCause };

export interface CalcRow {
  coin: CoinId;
  status: SupportStatus;
  estimate: ProfitEstimate | null;
  break_even_hashrate: number | null;
  error: string | null;
}

export interface CalcResult {
  currency: string;
  rows: CalcRow[];
  ranking: { eligible: ProfitEstimate[]; excluded: { coin: CoinId; reason: ExclusionReason }[] };
  decision: Decision;
  policy: { min_improvement_fraction: number; min_improvement_per_day: number; min_secs_between_switches: number };
}

export interface AsicPool {
  index: number;
  url: string;
  user: string;
  status: string;
  priority: number;
  active: boolean;
  accepted: number;
  rejected: number;
}

export interface AsicStatus {
  miner: string | null;
  hashrate_now: number | null;
  hashrate_avg: number | null;
  accepted: number | null;
  rejected: number | null;
  hardware_errors: number | null;
  elapsed_secs: number | null;
  pools: AsicPool[];
  max_temp_c: number | null;
  fans_rpm: number[];
  devices: {
    index: number;
    name: string | null;
    hashrate: number | null;
    temperature_c: number | null;
    fan_percent: number | null;
    power_w: number | null;
  }[];
  power_w: number | null;
  warnings: string[];
}

export interface AsicRecord {
  id: number;
  label: string;
  host: string;
  port: number;
  coin: CoinId | null;
  power_watts: number | null;
  added_at: number;
  last_seen_at: number | null;
  last_miner: string | null;
}

export interface AsicView extends AsicRecord {
  online: boolean;
  status: AsicStatus | null;
  error: string | null;
}

export interface AsicInput {
  label: string;
  host: string;
  port: number | null;
  coin: CoinId | null;
  power_watts: number | null;
}

export interface FoundMiner {
  ip: string;
  port: number;
  miner: string | null;
}

export interface StartInput {
  coin: CoinId;
  pool_id: number;
  wallet_id: number;
}

// --------------------------------------------------------------- commands

export const api = {
  overview: () => call<Overview>("get_overview"),
  coins: () => call<CoinView[]>("list_coins"),
  detectHardware: () => call<DetectionReport>("detect_hardware"),
  settings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) => call<Settings>("save_settings", { settings }),
  pools: () => call<PoolRecord[]>("list_pools"),
  savePool: (input: PoolInput) => call<PoolRecord[]>("save_pool", { input }),
  deletePool: (id: number) => call<PoolRecord[]>("delete_pool", { id }),
  wallets: () => call<WalletRecord[]>("list_wallets"),
  saveWallet: (input: { coin: CoinId; label: string; address: string }) =>
    call<WalletRecord[]>("save_wallet", { input }),
  deleteWallet: (id: number) => call<WalletRecord[]>("delete_wallet", { id }),
  inspectBackend: (path: string, backend: BackendKind) =>
    call<BackendInspection>("inspect_backend", { path, backend }),
  trustBackend: (path: string, sha256: string, backend: BackendKind) =>
    call<Settings>("trust_backend", { path, sha256, backend }),
  forgetBackend: (backend: BackendKind) => call<Settings>("forget_backend", { backend }),
  start: (input: StartInput) => call<StatusView>("start_session", { input }),
  startSmart: (coins: StartInput[]) => call<StatusView>("start_smart_session", { input: { coins } }),
  measuredHashrates: () => call<MeasuredHashrate[]>("measured_hashrates"),
  checkForUpdates: () => call<UpdateInfo>("check_for_updates"),
  openReleasePage: (url: string) => call<null>("open_release_page", { url }),
  pause: () => call<StatusView>("pause_session"),
  resume: () => call<StatusView>("resume_session"),
  stop: () => call<StatusView>("stop_session"),
  status: () => call<StatusView>("get_status"),
  dismissNotice: () => call<StatusView>("dismiss_notice"),
  sessions: (limit: number) => call<SessionRecord[]>("list_sessions", { limit }),
  audit: (limit: number) => call<AuditRow[]>("list_audit", { limit }),
  estimate: (inputs: CalcInput[]) => call<CalcResult>("estimate_profitability", { inputs }),
  system: () => call<SystemView>("get_system"),
  fetchMarket: (force: boolean) => call<MarketReport>("fetch_market_data", { force }),
  asics: () => call<AsicRecord[]>("list_asics"),
  addAsic: (input: AsicInput) => call<AsicRecord[]>("add_asic", { input }),
  removeAsic: (id: number) => call<AsicRecord[]>("remove_asic", { id }),
  asicStatuses: () => call<AsicView[]>("asic_statuses"),
  scanNetwork: (subnet: string, port: number | null) => call<FoundMiner[]>("scan_network", { subnet, port }),
  switchAsicPool: (id: number, pool: number) => call<string>("switch_asic_pool", { id, pool }),
};
