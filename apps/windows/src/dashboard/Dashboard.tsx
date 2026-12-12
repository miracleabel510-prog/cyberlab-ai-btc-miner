import { useEffect, useMemo, useState } from "react";
import { api, BACKEND_NAME, type CoinId, type PoolRecord, type SystemView, type WalletRecord } from "../api";
import { useAppData } from "../AppData";
import type { PageId } from "../App";
import { Banner, Card, Field, PageHead, Pill, Stat, errorText } from "../components/ui";
import { formatDuration, formatMb, formatMoney, formatRate, formatTime, stateCoin, stateTone } from "../format";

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
  const selected = coins.find((c) => c.coin === coin);
  const gpuCoin = !!selected && !selected.viable_compute.includes("cpu");
  const backend = selected?.backend_here ?? (gpuCoin ? null : "xmrig");
  const backendPath =
    backend === "xmrig" ? settings.xmrig_path : backend === "trex" ? settings.trex_path : backend === "teamredminer" ? settings.teamredminer_path : null;
  const cpu = hardware?.devices.find((d) => d.compute === "cpu");
  const gpus = hardware?.devices.filter((d) => d.compute === "gpu" && d.usable_for_mining) ?? [];
  const watts = gpuCoin ? settings.gpu_power_watts : settings.cpu_power_watts;
  const electricityPerDay = ((watts * 24) / 1000) * settings.electricity_price_per_kwh;
  const runningName = status.backend ? BACKEND_NAME[status.backend] : "Miner";

  const checklist: { ok: boolean; text: string; page?: PageId }[] = [
    gpuCoin
      ? {
          ok: gpus.length > 0,
          text: gpus.length
            ? `Graphics card: ${gpus.map((g) => g.name).join(", ")}`
            : "No NVIDIA or AMD graphics card with 4 GB or more on this computer",
          page: "hardware",
        }
      : { ok: !!cpu, text: cpu ? `CPU detected: ${cpu.name}` : "No CPU detected yet", page: "hardware" },
    backend
      ? {
          ok: !!backendPath,
          text: backendPath ? `${BACKEND_NAME[backend]} executable trusted` : `Choose and trust a ${BACKEND_NAME[backend]} executable`,
          page: "settings",
        }
      : { ok: false, text: `No miner can run ${coin} on this computer`, page: "coins" },
    {
      ok: settings.allow_experimental,
      text: settings.allow_experimental ? "Experimental integrations allowed" : `${coin} is experimental: allow experimental integrations`,
      page: "settings",
    },
    { ok: coinPools.length > 0, text: `A ${coin} pool is configured`, page: "pools" },
    { ok: coinWallets.length > 0, text: `A ${coin} payout address is saved`, page: "pools" },
  ];
  if (system) {
    const free = system.readings.available_memory_mb;
    const need = gpuCoin ? system.gpu_required_free_mb : system.required_free_mb;
    checklist.push({
      ok: free == null || free >= need,
      text:
        free == null
          ? "Free memory could not be read"
          : `Free memory ${formatMb(free)} of ${formatMb(system.readings.total_memory_mb)}; the miner needs about ${formatMb(need)}${gpuCoin ? "" : ` (${system.randomx_mode} mode)`}`,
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

  const idle = s.state === "stopped" || s.state === "failed";
  const canStart = idle && !!poolId && !!walletId && runnable.length > 0;

  return (
    <>
      <PageHead
        title="Dashboard"
        intro="Monero on the CPU through XMRig; Ravencoin, Ethereum Classic and Ergo on NVIDIA or AMD graphics cards through T-Rex or TeamRedMiner. Mining begins only when you press Start here or Start Smart Mining."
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
            {status.mode === "smart" && !idle && <Pill tone="good">Smart</Pill>}
          </span>
        }
        sub={
          s.state === "failed"
            ? s.reason
            : s.state === "mining"
              ? `Session #${status.session_id} · ${runningName} PID ${status.worker_pid ?? "—"} · ${live?.pool ?? "connecting…"}`
              : s.state === "paused"
                ? s.reason.by === "guard"
                  ? `Paused automatically: ${s.reason.detail}. Mining continues on its own when that changes.`
                  : "Paused: the miner is stopped. Resume re-checks everything before starting again."
                : s.state === "switching"
                  ? "Smart Mining is moving to a better coin."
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
          ) : idle ? null : (
            <button className="btn" disabled>Working…</button>
          )
        }
      >
        {idle && (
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
              <button className="btn ghost" onClick={() => go("smart")}>Smart Mining…</button>
            </div>
          </div>
        )}

        <div className="grid grid-4">
          <Stat label="Hashrate · now" value={formatRate(live?.hashrate_10s)} />
          <Stat
            label="Hashrate · 1 min"
            value={formatRate(live?.hashrate_60s)}
            hint={live?.hashrate_15m ? `15 min: ${formatRate(live.hashrate_15m)}` : live?.hashrate_long ? `Long average: ${formatRate(live.hashrate_long)}` : undefined}
          />
          <Stat label="Shares accepted / rejected" value={live ? `${live.shares_accepted} / ${live.shares_rejected}` : "— / —"} />
          <Stat
            label="Uptime"
            value={formatDuration(status.worker_uptime_secs)}
            hint={
              status.backend
                ? `${runningName}${live?.backend_version ? ` ${live.backend_version}` : ""}${live?.algo ? ` · ${live.algo}` : ""}${status.backend_fee_percent != null ? ` · ${status.backend_fee_percent}% fee` : ""}`
                : undefined
            }
          />
        </div>

        {live && live.devices.length > 0 && (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>GPU</th>
                  <th className="num">Hashrate</th>
                  <th className="num">Temperature</th>
                  <th className="num">Power</th>
                  <th className="num">Fan</th>
                </tr>
              </thead>
              <tbody>
                {live.devices.map((d) => {
                  const hot = settings.max_temperature_c != null && d.temperature_c != null && d.temperature_c > settings.max_temperature_c - 5;
                  return (
                    <tr key={d.index}>
                      <td>#{d.index} {d.name ?? ""}</td>
                      <td className="num">{formatRate(d.hashrate)}</td>
                      <td className={`num${hot ? " tone-warn" : ""}`}>{d.temperature_c != null ? `${d.temperature_c.toFixed(0)} °C` : "—"}</td>
                      <td className="num">{d.power_w != null ? `${d.power_w.toFixed(0)} W` : "—"}</td>
                      <td className="num">{d.fan_percent != null ? `${d.fan_percent.toFixed(0)}%` : "—"}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
            <p className="faint">
              Limits: {settings.max_temperature_c != null ? `${settings.max_temperature_c} °C` : "no temperature limit"}
              {settings.max_gpu_power_watts != null ? `, ${settings.max_gpu_power_watts} W in total` : ""}. The session stops if a limit is crossed three readings in a row.
            </p>
          </div>
        )}

        {status.smart && (
          <p className="muted">
            Smart Mining over {status.smart.coins.join(", ")}: {status.smart.decision ?? "evaluating"}.
            {status.smart.next_evaluation_at ? ` Next check ${formatTime(status.smart.next_evaluation_at)}.` : ""}
          </p>
        )}
      </Card>

      <div className="grid grid-2">
        <Card title="Ready to mine" sub={`For ${coin}. Every item is checked again when you press Start.`}>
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
            <Stat
              label="Electricity per day"
              value={formatMoney(electricityPerDay, settings.currency)}
              hint={`${watts} W (${gpuCoin ? "GPU" : "CPU"}) at ${formatMoney(settings.electricity_price_per_kwh, settings.currency)}/kWh`}
            />
            {gpuCoin ? (
              <Stat label="Temperature limit" value={settings.max_temperature_c != null ? `${settings.max_temperature_c} °C` : "none"} hint={settings.max_gpu_power_watts != null ? `Power limit ${settings.max_gpu_power_watts} W` : "No power limit"} />
            ) : (
              <Stat label="CPU share" value={`${settings.cpu_threads_percent}%`} hint={`Priority ${settings.cpu_priority} of 5`} />
            )}
          </div>
          {selected && (
            <p className="muted">
              {coin} status here: <Pill tone={selected.runnable ? "warn" : "muted"}>{selected.status_label}</Pill>
              {selected.backend_here && selected.dev_fee_percent != null && (
                <> {BACKEND_NAME[selected.backend_here]} keeps a {selected.dev_fee_percent}% developer fee.</>
              )}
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
