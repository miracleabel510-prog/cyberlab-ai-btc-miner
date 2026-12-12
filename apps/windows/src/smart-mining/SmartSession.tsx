import { useEffect, useMemo, useState } from "react";
import { api, BACKEND_NAME, type CoinId, type MeasuredHashrate, type PoolRecord, type StartInput, type WalletRecord } from "../api";
import { useAppData } from "../AppData";
import { HashInput } from "../components/HashInput";
import { Banner, Card, Pill, errorText } from "../components/ui";
import { formatMoney, formatRate, formatTime } from "../format";

interface CoinPick {
  enabled: boolean;
  pool_id: number | null;
  wallet_id: number | null;
  hashrate: number;
}

/** Start, watch and stop a Smart Mining session. */
export function SmartSession() {
  const { coins, settings, setSettings, status, setStatus } = useAppData();
  const [pools, setPools] = useState<PoolRecord[]>([]);
  const [wallets, setWallets] = useState<WalletRecord[]>([]);
  const [measured, setMeasured] = useState<MeasuredHashrate[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [picks, setPicks] = useState<Partial<Record<CoinId, CoinPick>>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void Promise.all([api.pools(), api.wallets(), api.measuredHashrates()])
      .then(([p, w, m]) => {
        setPools(p);
        setWallets(w);
        setMeasured(m);
        setLoaded(true);
      })
      .catch((e) => setError(errorText(e)));
  }, []);

  const runnable = useMemo(() => coins.filter((c) => c.runnable), [coins]);

  // Default each runnable coin to its first pool and address, once they
  // have loaded.
  useEffect(() => {
    if (!settings || !loaded) return;
    setPicks((prev) => {
      const next = { ...prev };
      for (const c of runnable) {
        if (next[c.coin]) continue;
        const pool = pools.find((p) => p.coin === c.coin);
        const wallet = wallets.find((w) => w.coin === c.coin);
        next[c.coin] = {
          enabled: !!pool && !!wallet,
          pool_id: pool?.id ?? null,
          wallet_id: wallet?.id ?? null,
          hashrate: settings.smart_hashrates[c.coin] ?? 0,
        };
      }
      return next;
    });
  }, [runnable, pools, wallets, settings, loaded]);

  if (!settings || !status) return null;
  const state = status.state.state;
  const idle = state === "stopped" || state === "failed";
  const smart = status.smart;
  const currency = settings.currency;

  const set = (coin: CoinId, patch: Partial<CoinPick>) =>
    setPicks((p) => ({ ...p, [coin]: { ...(p[coin] as CoinPick), ...patch } }));

  const chosen = runnable.filter((c) => picks[c.coin]?.enabled);
  const ready = chosen.length > 0 && chosen.every((c) => picks[c.coin]?.pool_id && picks[c.coin]?.wallet_id);

  async function start() {
    setBusy(true);
    setError(null);
    try {
      // Keep the hashrates the user typed for next time.
      const hashrates = { ...settings!.smart_hashrates };
      for (const c of chosen) {
        const h = picks[c.coin]?.hashrate ?? 0;
        if (h > 0) hashrates[c.coin] = h;
      }
      const saved = await api.saveSettings({ ...settings!, smart_hashrates: hashrates });
      setSettings(saved);
      const inputs: StartInput[] = chosen.map((c) => ({
        coin: c.coin,
        pool_id: picks[c.coin]!.pool_id!,
        wallet_id: picks[c.coin]!.wallet_id!,
      }));
      setStatus(await api.startSmart(inputs));
    } catch (e) {
      setError(errorText(e));
      try {
        setStatus(await api.status());
      } catch {
        /* keep the last status */
      }
    } finally {
      setBusy(false);
    }
  }

  async function stop() {
    setBusy(true);
    setError(null);
    try {
      setStatus(await api.stop());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Card
      title={
        <span className="actions">
          Smart session {smart && !idle ? <Pill tone="good" big>Running</Pill> : <Pill tone="muted">Off</Pill>}
        </span>
      }
      sub={
        smart && !idle
          ? `Re-checked every 5 minutes with live data. Switches need ${settings.min_improvement_percent}% more profit and ${settings.min_minutes_between_switches} minutes since the last switch.`
          : "Pick the coins Smart Mining may use. It starts the most profitable one and moves only when another is clearly better. Nothing starts until you press the button."
      }
      actions={
        smart && !idle ? (
          <button className="btn danger" disabled={busy} onClick={() => void stop()}>Stop</button>
        ) : (
          <button className="btn primary" disabled={!idle || !ready || busy} onClick={() => void start()}>
            {busy ? "Starting…" : "Start Smart Mining"}
          </button>
        )
      }
    >
      {error && <Banner kind="bad" onClose={() => setError(null)}>{error}</Banner>}

      {smart && !idle ? (
        <>
          <p>
            <strong>Now:</strong> {smart.decision ?? "evaluating"}.{" "}
            <span className="faint">
              Checked {formatTime(smart.evaluated_at)}; next {formatTime(smart.next_evaluation_at)}
              {smart.last_switch_at ? `; last switch ${formatTime(smart.last_switch_at)}` : ""}.
            </span>
          </p>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Coin</th>
                  <th className="num">Revenue / day</th>
                  <th className="num">Electricity / day</th>
                  <th className="num">Net / day</th>
                  <th>Hashrate from</th>
                </tr>
              </thead>
              <tbody>
                {smart.ranking.map((r) => (
                  <tr key={r.coin}>
                    <td><strong>{r.coin}</strong>{status.state.state === "mining" && status.state.coin === r.coin ? " · mining" : ""}</td>
                    <td className="num">{formatMoney(r.gross_per_day, currency)}</td>
                    <td className="num">{formatMoney(r.electricity_per_day, currency)}</td>
                    <td className={`num ${r.net_per_day >= 0 ? "pos" : "neg"}`}>{formatMoney(r.net_per_day, currency)}</td>
                    <td className="faint">{r.hashrate_measured ? "measured here" : "your estimate"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {smart.missing.length > 0 && (
            <ul className="checklist">
              {smart.missing.map((m) => (
                <li key={m.coin}>
                  <span className="mark tone-muted">–</span>
                  <span><strong>{m.coin}</strong> not compared: {m.reason}</span>
                </li>
              ))}
            </ul>
          )}
        </>
      ) : runnable.length === 0 ? (
        <p className="muted">
          No coin can be mined on this computer yet. Allow experimental integrations in Settings, and check the Coins page:
          GPU coins need an NVIDIA or AMD graphics card with 4 GB or more.
        </p>
      ) : (
        <div>
          {runnable.map((c) => {
            const pick = picks[c.coin];
            if (!pick) return null;
            const m = measured.find((x) => x.coin === c.coin);
            const cp = pools.filter((p) => p.coin === c.coin);
            const cw = wallets.filter((w) => w.coin === c.coin);
            const gpu = !c.viable_compute.includes("cpu");
            return (
              <div className="coin-pick" key={c.coin}>
                <input
                  type="checkbox"
                  aria-label={`Use ${c.coin}`}
                  checked={pick.enabled}
                  disabled={!cp.length || !cw.length}
                  onChange={(e) => set(c.coin, { enabled: e.target.checked })}
                />
                <span className="coin">
                  {c.coin}
                  <div className="faint">{c.backend_here ? BACKEND_NAME[c.backend_here] : ""}</div>
                </span>
                <select aria-label={`${c.coin} pool`} value={pick.pool_id ?? ""} disabled={!cp.length} onChange={(e) => set(c.coin, { pool_id: Number(e.target.value) })}>
                  {!cp.length && <option value="">Add a {c.coin} pool first</option>}
                  {cp.map((p) => <option key={p.id} value={p.id}>{p.label}</option>)}
                </select>
                <select aria-label={`${c.coin} payout address`} value={pick.wallet_id ?? ""} disabled={!cw.length} onChange={(e) => set(c.coin, { wallet_id: Number(e.target.value) })}>
                  {!cw.length && <option value="">Add a {c.coin} address first</option>}
                  {cw.map((w) => <option key={w.id} value={w.id}>{w.label}</option>)}
                </select>
                <div title={m ? `Measured here: ${formatRate(m.hashrate)} over ${m.samples} readings; used instead of this figure` : "Your hashrate, until the app has measured one"}>
                  {m && m.samples >= 10 ? (
                    <span className="mono">{formatRate(m.hashrate)} <span className="faint">measured</span></span>
                  ) : (
                    <HashInput value={pick.hashrate} defaultUnit={gpu ? 1e6 : 1e3} onChange={(v) => set(c.coin, { hashrate: v })} />
                  )}
                </div>
              </div>
            );
          })}
          <p className="faint">
            Live prices and network figures are fetched when you start. A coin without a measured or typed hashrate is left
            out. The miner's developer fee and your pool fee are taken off before comparing.
          </p>
        </div>
      )}
    </Card>
  );
}
