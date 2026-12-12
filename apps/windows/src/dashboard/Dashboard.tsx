import { useEffect, useMemo, useState } from "react";
import { api, type CoinId, type PoolRecord, type SystemView, type WalletRecord } from "../api";
import { useAppData } from "../AppData";
import type { PageId } from "../App";
import { Banner, Card, Field, PageHead, Pill, Stat, errorText } from "../components/ui";
import { formatDuration, formatMb, formatMoney, formatRate, stateCoin, stateTone } from "../format";

export function Dashboard({ go }: { go: (p: PageId) => void }) {
  const { status, setStatus, settings, coins, hardware } = useAppData();
  const [pools, setPools] = useState<PoolRecord[]>([]);
  const [wallets, setWallets] = useState<WalletRecord[]>([]);
  const [coin, setCoin] = useState<CoinId>("XMR");
  const [poolId, setPoolId] = useState<number | null>(null);
  const [walletId, setWalletId] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [system, setSystem] = useState<SystemView | null>(null);

  useEffect(() => {
    const load = () => void api.system().then(setSystem).catch(() => undefined);
    load();
    const id = window.setInterval(() => !document.hidden && load(), 10_000);
    return () => window.clearInterval(id);
  }, [settings]);

  useEffect(() => {
    void (async () => {
      const [p, w] = await Promise.all([api.pools(), api.wallets()]);
      setPools(p);
      setWallets(w);
    })().catch((e) => setError(errorText(e)));
  }, []);

  const runnable = useMemo(() => coins.filter((c) => c.runnable), [coins]);
  useEffect(() => {
    if (runnable.length && !runnable.some((c) => c.coin === coin)) setCoin(runnable[0].coin);
  }, [runnable, coin]);

  const coinPools = useMemo(() => pools.filter((p) => p.coin === coin), [pools, coin]);
  const coinWallets = useMemo(() => wallets.filter((w) => w.coin === coin), [wallets, coin]);
  useEffect(() => {
    if (!coinPools.some((p) => p.id === poolId)) setPoolId(coinPools[0]?.id ?? null);
  }, [coinPools, poolId]);
  useEffect(() => {
    if (!coinWallets.some((w) => w.id === walletId)) setWalletId(coinWallets[0]?.id ?? null);
  }, [coinWallets, walletId]);

  async function run(action: () => Promise<typeof status>) {
    setBusy(true);
    setError(null);
    try {
      const s = await action();
      if (s) setStatus(s);
    } catch (e) {
      setError(errorText(e));
      try {
        setStatus(await api.status());
      } catch {
        /* keep the last known status */
      }
    } finally {
      setBusy(false);
    }
  }

  if (!status || !settings) return <PageHead title="Dashboard" intro="Loading…" />;

  const s = status.state;
  const live = status.live;
  const xmr = coins.find((c) => c.coin === "XMR");
  const cpu = hardware?.devices.find((d) => d.compute === "cpu");
  const electricityPerDay = ((settings.cpu_power_watts * 24) / 1000) * settings.electricity_price_per_kwh;

  const checklist: { ok: boolean; text: string; page?: PageId }[] = [
    { ok: !!cpu, text: cpu ? `CPU detected: ${cpu.name}` : "No CPU detected yet", page: "hardware" },
    { ok: !!settings.xmrig_path, text: settings.xmrig_path ? "XMRig executable trusted" : "Choose and trust an XMRig executable", page: "settings" },
    { ok: settings.allow_experimental, text: settings.allow_experimental ? "Experimental integrations allowed" : "XMR is experimental: allow experimental integrations", page: "settings" },
    { ok: pools.some((p) => p.coin === "XMR"), text: "A Monero pool is configured", page: "pools" },
    { ok: wallets.some((w) => w.coin === "XMR"), text: "A Monero payout address is saved", page: "pools" },
  ];
  if (system) {
    const free = system.readings.available_memory_mb;
    checklist.push({
      ok: free == null || free >= system.required_free_mb,
      text:
        free == null
          ? "Free memory could not be read"
          : `Free memory ${formatMb(free)} of ${formatMb(system.readings.total_memory_mb)}; XMRig needs about ${formatMb(system.required_free_mb)} (${system.randomx_mode} mode)`,
      page: "settings",
    });
    if (system.readings.on_ac_power != null) {
      const onBattery = !system.readings.on_ac_power;
      checklist.push({
        ok: !(onBattery && settings.pause_on_battery),
        text: onBattery
          ? `On battery${system.readings.battery_percent != null ? ` (${system.readings.battery_percent}%)` : ""}${settings.pause_on_battery ? ": mining waits for mains power" : ""}`
          : "On mains power",
        page: "settings",
      });
    }
  }

  const canStart = (s.state === "stopped" || s.state === "failed") && !!poolId && !!walletId && runnable.length > 0;

  return (
    <>
      <PageHead
        title="Dashboard"
        intro="Phase 1 mines Monero (XMR) on the CPU through XMRig. Mining begins only when you press Start; every other coin is listed with its real status on the Coins page."
      />

      {status.notice && (
        <Banner kind="warn" onClose={() => void run(api.dismissNotice)}>
          {status.notice}
        </Banner>
      )}
      {error && (
        <Banner kind="bad" onClose={() => setError(null)}>
          {error}
        </Banner>
      )}

      <Card
        title={
          <span className="actions">
            Session <Pill tone={stateTone(s)} big>{status.label}{stateCoin(s) ? ` · ${stateCoin(s)}` : ""}</Pill>
          </span>
        }
        sub={
          s.state === "failed"
            ? s.reason
            : s.state === "mining"
              ? `Session #${status.session_id} · XMRig PID ${status.worker_pid ?? "—"} · ${live?.pool ?? "connecting…"}`
              : s.state === "paused"
                ? s.reason.by === "guard"
                  ? `Paused automatically: ${s.reason.detail}. Mining continues on its own when that changes.`
                  : "Paused: the miner is stopped. Resume re-checks everything before starting again."
                : "Nothing is running."
        }
        actions={
          s.state === "mining" ? (
            <>
              <button className="btn" disabled={busy} onClick={() => void run(api.pause)}>Pause</button>
              <button className="btn danger" disabled={busy} onClick={() => void run(api.stop)}>Stop</button>
            </>
          ) : s.state === "paused" ? (
            <>
              <button className="btn primary" disabled={busy} onClick={() => void run(api.resume)}>Resume</button>
              <button className="btn danger" disabled={busy} onClick={() => void run(api.stop)}>Stop</button>
            </>
          ) : s.state === "stopped" || s.state === "failed" ? null : (
            <button className="btn" disabled>Working…</button>
          )
        }
      >
        {(s.state === "stopped" || s.state === "failed") && (
          <div className="form-row end">
            <Field label="Coin">
              <select value={coin} onChange={(e) => setCoin(e.target.value as CoinId)}>
                {coins.map((c) => (
                  <option key={c.coin} value={c.coin} disabled={!c.runnable}>
                    {c.coin} · {c.name}{c.runnable ? "" : ` (${c.status_label.toLowerCase()})`}
                  </option>
                ))}
              </select>
            </Field>
            <Field label="Pool">
              <select value={poolId ?? ""} onChange={(e) => setPoolId(Number(e.target.value))} disabled={!coinPools.length}>
                {!coinPools.length && <option value="">No {coin} pool yet</option>}
                {coinPools.map((p) => (
                  <option key={p.id} value={p.id}>{p.label}</option>
                ))}
              </select>
            </Field>
            <Field label="Payout address">
              <select value={walletId ?? ""} onChange={(e) => setWalletId(Number(e.target.value))} disabled={!coinWallets.length}>
                {!coinWallets.length && <option value="">No {coin} address yet</option>}
                {coinWallets.map((w) => (
                  <option key={w.id} value={w.id}>{w.label}</option>
                ))}
              </select>
            </Field>
            <div className="actions">
              <button
                className="btn primary"
                disabled={!canStart || busy}
                onClick={() => poolId && walletId && void run(() => api.start({ coin, pool_id: poolId, wallet_id: walletId }))}
              >
                {busy ? "Starting…" : "Start mining"}
              </button>
            </div>
          </div>
        )}

        <div className="grid grid-4">
          <Stat label="Hashrate · 10 s" value={formatRate(live?.hashrate_10s)} />
          <Stat label="Hashrate · 60 s" value={formatRate(live?.hashrate_60s)} hint={live?.hashrate_15m ? `15 min: ${formatRate(live.hashrate_15m)}` : undefined} />
          <Stat label="Shares accepted / rejected" value={live ? `${live.shares_accepted} / ${live.shares_rejected}` : "— / —"} />
          <Stat label="Uptime" value={formatDuration(status.worker_uptime_secs)} hint={live?.backend_version ? `XMRig ${live.backend_version} · ${live.algo ?? ""}` : undefined} />
        </div>
      </Card>

      <div className="grid grid-2">
        <Card title="Ready to mine" sub="Every item is checked again when you press Start.">
          <ul className="checklist">
            {checklist.map((item) => (
              <li key={item.text}>
                <span className={`mark ${item.ok ? "tone-good" : "tone-warn"}`}>{item.ok ? "✓" : "•"}</span>
                <span style={{ flex: 1 }}>{item.text}</span>
                {!item.ok && item.page && (
                  <button className="btn small ghost" onClick={() => go(item.page!)}>Fix</button>
                )}
              </li>
            ))}
          </ul>
        </Card>

        <Card title="Running cost" sub="From your Settings. Compare it with earnings on Smart Mining before mining.">
          <div className="grid grid-2">
            <Stat label="Electricity per day" value={formatMoney(electricityPerDay, settings.currency)} hint={`${settings.cpu_power_watts} W at ${formatMoney(settings.electricity_price_per_kwh, settings.currency)}/kWh`} />
            <Stat label="CPU share" value={`${settings.cpu_threads_percent}%`} hint={`Priority ${settings.cpu_priority} of 5`} />
          </div>
          {xmr && (
            <p className="muted">
              XMR status here: <Pill tone={xmr.runnable ? "warn" : "muted"}>{xmr.status_label}</Pill> XMRig keeps a 1% developer donation.
            </p>
          )}
          <div className="actions">
            <button className="btn small" onClick={() => go("smart")}>Estimate profitability</button>
          </div>
        </Card>
      </div>
    </>
  );
}
