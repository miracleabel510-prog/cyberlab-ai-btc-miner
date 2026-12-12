import { useState } from "react";
import {
  api,
  type MarketReport,
  type CalcInput,
  type CalcResult,
  type CoinId,
  type Decision,
  type ExclusionReason,
} from "../api";
import { useAppData } from "../AppData";
import { Banner, Card, Field, NumberInput, PageHead, Pill, errorText } from "../components/ui";
import { STATUS_TEXT, STATUS_TONE, formatMoney, formatNumber, formatRate, formatTime } from "../format";

const UNITS = [
  { label: "H/s", factor: 1 },
  { label: "kH/s", factor: 1e3 },
  { label: "MH/s", factor: 1e6 },
  { label: "GH/s", factor: 1e9 },
  { label: "TH/s", factor: 1e12 },
  { label: "PH/s", factor: 1e15 },
  { label: "EH/s", factor: 1e18 },
];

function HashInput(props: { value: number; onChange: (hs: number) => void; defaultUnit?: number }) {
  const [unit, setUnit] = useState(props.defaultUnit ?? 1e3);
  return (
    <div style={{ display: "grid", gridTemplateColumns: "1fr 84px", gap: 6 }}>
      <NumberInput value={props.value ? props.value / unit : 0} onChange={(v) => props.onChange((v ?? 0) * unit)} min={0} />
      <select value={unit} onChange={(e) => setUnit(Number(e.target.value))} aria-label="Unit">
        {UNITS.map((u) => (
          <option key={u.label} value={u.factor}>{u.label}</option>
        ))}
      </select>
    </div>
  );
}

const ACTION_LABEL: Record<Decision["action"], string> = {
  start: "Mine",
  switch: "Switch",
  stay: "Stay",
  defer_share_in_flight: "Wait",
  stop: "Don't mine",
};

function exclusionText(r: ExclusionReason, currency: string): string {
  switch (r.kind) {
    case "not_enabled": return "disabled in your preferences";
    case "not_implemented": return "integration not built yet";
    case "hardware_incompatible": return "your hardware cannot mine it";
    case "experimental_not_allowed": return "experimental; allow it in Settings";
    case "data_expired": return "market data is too old to trust";
    case "pool_cooling_down": return "its pool failed recently and is cooling down";
    case "electricity_limit": return `electricity ${formatMoney(r.cost_per_day, currency)}/day is over your ${formatMoney(r.limit_per_day, currency)} limit`;
  }
}

function decisionText(d: Decision, currency: string, pct: number): { tone: "good" | "warn" | "bad" | "muted"; text: string } {
  switch (d.action) {
    case "start":
      return { tone: "good", text: `${d.coin} has the highest net profit of the coins that can run here.` };
    case "switch":
      return { tone: "good", text: `${d.from} → ${d.to}${d.gain_per_day != null ? `: ${formatMoney(d.gain_per_day, currency)}/day more, which clears your ${pct}% threshold` : ""}.` };
    case "defer_share_in_flight":
      return { tone: "muted", text: "A share is being submitted. The decision will be made again in a moment." };
    case "stay": {
      const r = d.reason;
      const why =
        r.kind === "already_best" ? "the current coin is already the best option"
        : r.kind === "manual_override" ? "you pinned this coin"
        : r.kind === "manual_override_not_runnable" ? `the pinned coin ${r.coin} cannot run here`
        : r.kind === "no_alternative" ? "there is no eligible alternative"
        : r.kind === "current_data_unavailable" ? "there is no trustworthy data for the current coin to compare against"
        : r.kind === "too_soon" ? `the last switch was too recent; next check allowed in ${Math.ceil(r.retry_in_secs / 60)} min`
        : `the gain of ${formatMoney(r.gain_per_day, currency)}/day is below the ${formatMoney(r.required_per_day, currency)}/day needed`;
      return { tone: "muted", text: `Keep the current coin: ${why}.` };
    }
    case "stop": {
      const c = d.cause;
      if (c.kind === "unprofitable")
        return { tone: "bad", text: `The best option loses ${formatMoney(Math.abs(c.best_net_per_day), currency)} a day after electricity and fees.` };
      if (c.kind === "electricity_limit")
        return { tone: "bad", text: `Electricity would cost ${formatMoney(c.cost_per_day, currency)} a day, over your ${formatMoney(c.limit_per_day, currency)} limit.` };
      return { tone: "warn", text: "No coin can be mined on this computer with the figures given." };
    }
  }
}

export function SmartMining() {
  const { coins, settings, status } = useAppData();
  const liveHash = status?.live?.hashrate_60s ?? null;
  const blockTime = (c: CoinId) => coins.find((x) => x.coin === c)?.target_block_time_secs ?? 60;

  const blank = (coin: CoinId): CalcInput => ({
    coin,
    hashrate: coin === "XMR" && liveHash ? liveHash : 0,
    power_watts: coin === "XMR" ? settings?.cpu_power_watts ?? 65 : 150,
    hashrate_measured: coin === "XMR" && !!liveHash,
    network_hashrate: 0,
    block_reward: 0,
    block_time_secs: blockTime(coin),
    price: 0,
    pool_fee_percent: 1,
    data_age_minutes: 0,
    source: "",
  });

  const [rows, setRows] = useState<CalcInput[]>(() => [blank("XMR")]);
  const [result, setResult] = useState<CalcResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [market, setMarket] = useState<MarketReport | null>(null);
  const currency = settings?.currency ?? "USD";

  async function fillLive() {
    setBusy(true);
    setError(null);
    try {
      const report = await api.fetchMarket(false);
      setMarket(report);
      const now = Math.floor(Date.now() / 1000);
      setRows((rs) =>
        rs.map((r) => {
          const s = report.snapshots.find((x) => x.coin === r.coin);
          return s
            ? {
                ...r,
                network_hashrate: s.network_hashrate,
                block_reward: s.block_reward,
                block_time_secs: s.block_time_secs,
                price: s.price,
                data_age_minutes: Math.max(0, Math.round((now - s.fetched_at) / 60)),
                source: s.source,
              }
            : r;
        }),
      );
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const update = (i: number, patch: Partial<CalcInput>) =>
    setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...patch } : r)));

  async function calculate() {
    setBusy(true);
    setError(null);
    try {
      setResult(await api.estimate(rows));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const unused = coins.map((c) => c.coin).filter((c) => !rows.some((r) => r.coin === c));
  const pct = settings?.min_improvement_percent ?? 5;

  return (
    <>
      <PageHead
        title="Smart Mining"
        intro="Compares coins by net profit after electricity and pool fees, using the same engine and switching rules that will drive automatic switching. Hashrate alone never decides."
      />
      <Banner kind="info">
        Press <strong>Fill with live data</strong> to load prices from CoinGecko and network figures from xmrchain.net (Monero),
        mempool.space (Bitcoin) and litecoinspace.org (Litecoin). Other coins have no free source yet, so type their figures
        in. Block rewards leave out transaction fees, so estimates err low. Electricity uses your price from Settings:{" "}
        <strong>{formatMoney(settings?.electricity_price_per_kwh ?? 0, currency)}/kWh</strong>.
      </Banner>
      {market && (
        <p className="faint">
          Live data from {formatTime(market.fetched_at)} in {market.currency}.
          {market.errors
            .filter((e) => rows.some((r) => r.coin === e.coin))
            .map((e) => ` ${e.coin}: ${e.message}.`)
            .join("")}
        </p>
      )}
      {error && <Banner kind="bad" onClose={() => setError(null)}>{error}</Banner>}

      {rows.map((r, i) => {
        const c = coins.find((x) => x.coin === r.coin);
        return (
          <Card
            key={`${r.coin}-${i}`}
            title={
              <span className="actions">
                {r.coin} {c && <Pill tone={STATUS_TONE[c.status_here]}>{STATUS_TEXT[c.status_here]}</Pill>}
              </span>
            }
            sub={c ? `${c.name} · ${c.algorithm_name} · ${c.hashrate_unit}` : undefined}
            actions={rows.length > 1 && (
              <button className="btn small ghost" onClick={() => setRows((rs) => rs.filter((_, j) => j !== i))}>Remove</button>
            )}
          >
            <div className="form-row">
              <Field label="Your hashrate" help={r.hashrate_measured ? "From the running miner" : "Benchmark or published figure"}>
                <HashInput value={r.hashrate} onChange={(v) => update(i, { hashrate: v, hashrate_measured: false })} />
              </Field>
              <Field label="Power at the wall (W)">
                <NumberInput value={r.power_watts} min={0} onChange={(v) => update(i, { power_watts: v ?? 0 })} />
              </Field>
              <Field label="Network hashrate">
                <HashInput value={r.network_hashrate} defaultUnit={1e9} onChange={(v) => update(i, { network_hashrate: v })} />
              </Field>
              <Field label="Block reward (coins)">
                <NumberInput value={r.block_reward} min={0} onChange={(v) => update(i, { block_reward: v ?? 0 })} />
              </Field>
              <Field label="Block time (s)">
                <NumberInput value={r.block_time_secs} min={1} onChange={(v) => update(i, { block_time_secs: v ?? 0 })} />
              </Field>
              <Field label={`Price (${currency})`}>
                <NumberInput value={r.price} min={0} onChange={(v) => update(i, { price: v ?? 0 })} />
              </Field>
              <Field label="Pool fee (%)">
                <NumberInput value={r.pool_fee_percent} min={0} max={99} onChange={(v) => update(i, { pool_fee_percent: v ?? 0 })} />
              </Field>
              <Field label="Data age (min)" help="Over 60 min is treated as expired">
                <NumberInput value={r.data_age_minutes} min={0} onChange={(v) => update(i, { data_age_minutes: v ?? 0 })} />
              </Field>
              <Field label="Source">
                <input value={r.source} placeholder="e.g. explorer name" onChange={(e) => update(i, { source: e.target.value })} />
              </Field>
            </div>
          </Card>
        );
      })}

      <div className="actions">
        <select
          aria-label="Add coin"
          value=""
          onChange={(e) => e.target.value && setRows((rs) => [...rs, blank(e.target.value as CoinId)])}
        >
          <option value="">Add a coin to compare…</option>
          {unused.map((c) => (
            <option key={c} value={c}>{c}</option>
          ))}
        </select>
        <button className="btn" disabled={busy} onClick={() => void fillLive()}>
          Fill with live data
        </button>
        <button className="btn primary" disabled={busy} onClick={() => void calculate()}>
          {busy ? "Calculating…" : "Calculate"}
        </button>
      </div>

      {result && (
        <>
          <Card title="Recommendation">
            {(() => {
              const d = decisionText(result.decision, result.currency, pct);
              return (
                <p className="decision">
                  <Pill tone={d.tone}>{ACTION_LABEL[result.decision.action]}</Pill> {d.text}
                </p>
              );
            })()}
            {result.ranking.excluded.length > 0 && (
              <ul className="checklist">
                {result.ranking.excluded.map((x) => (
                  <li key={x.coin}>
                    <span className="mark tone-muted">–</span>
                    <span><strong>{x.coin}</strong> left out: {exclusionText(x.reason, result.currency)}</span>
                  </li>
                ))}
              </ul>
            )}
          </Card>

          <Card title="Estimates per day" sub={`In ${result.currency}. Net = revenue − electricity − pool fees.`}>
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Coin</th>
                    <th className="num">Coins</th>
                    <th className="num">Revenue</th>
                    <th className="num">Pool fees</th>
                    <th className="num">Electricity</th>
                    <th className="num">Net</th>
                    <th className="num">Break-even hashrate</th>
                    <th>Confidence</th>
                  </tr>
                </thead>
                <tbody>
                  {result.rows.map((row) =>
                    row.estimate ? (
                      <tr key={row.coin}>
                        <td><strong>{row.coin}</strong></td>
                        <td className="num">{formatNumber(row.estimate.coins_per_day, 8)}</td>
                        <td className="num">{formatMoney(row.estimate.gross_revenue_per_day, result.currency)}</td>
                        <td className="num">{formatMoney(row.estimate.pool_fees_per_day, result.currency)}</td>
                        <td className="num">
                          {formatMoney(row.estimate.electricity_cost_per_day, result.currency)}
                          <div className="faint">{formatNumber(row.estimate.electricity_kwh_per_day, 2)} kWh</div>
                        </td>
                        <td className={`num ${row.estimate.net_profit_per_day >= 0 ? "pos" : "neg"}`}>
                          {formatMoney(row.estimate.net_profit_per_day, result.currency)}
                        </td>
                        <td className="num">{formatRate(row.break_even_hashrate)}</td>
                        <td>
                          <Pill tone={row.estimate.confidence === "high" ? "good" : row.estimate.confidence === "medium" ? "warn" : "bad"}>
                            {row.estimate.confidence}
                          </Pill>{" "}
                          <span className="faint">{row.estimate.freshness}</span>
                        </td>
                      </tr>
                    ) : (
                      <tr key={row.coin}>
                        <td><strong>{row.coin}</strong></td>
                        <td colSpan={7} className="neg">{row.error}</td>
                      </tr>
                    ),
                  )}
                </tbody>
              </table>
            </div>
          </Card>
        </>
      )}
    </>
  );
}
