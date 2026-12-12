import { useCallback, useEffect, useState } from "react";
import { api, type AsicInput, type AsicView, type CoinId, type FoundMiner } from "../api";
import { useAppData } from "../AppData";
import { Banner, Card, Field, NumberInput, PageHead, Pill, Stat, errorText } from "../components/ui";
import { formatDuration, formatMoney, formatRate, formatTime } from "../format";

const REFRESH_MS = 10_000;
const emptyInput: AsicInput = { label: "", host: "", port: 4028, coin: "BTC", power_watts: null };

function AsicCard({ asic, currency, pricePerKwh, onRemove, onSwitch, busy }: {
  asic: AsicView;
  currency: string;
  pricePerKwh: number;
  onRemove: () => void;
  onSwitch: (pool: number) => void;
  busy: boolean;
}) {
  const s = asic.status;
  const hwRate = s?.hardware_errors != null && s.accepted ? (100 * s.hardware_errors) / (s.accepted + s.hardware_errors) : null;
  const powerCost = asic.power_watts != null ? ((asic.power_watts * 24) / 1000) * pricePerKwh : null;
  return (
    <Card
      title={
        <span className="actions">
          {asic.label} <Pill tone={asic.online ? "good" : "bad"}>{asic.online ? "online" : "offline"}</Pill>
          {(s?.miner ?? asic.last_miner) && <span className="muted">{s?.miner ?? asic.last_miner}</span>}
        </span>
      }
      sub={`${asic.host}:${asic.port}${asic.coin ? ` · mines ${asic.coin}` : ""} · last seen ${formatTime(asic.last_seen_at)}`}
      actions={<button className="btn small danger" disabled={busy} onClick={onRemove}>Remove</button>}
    >
      {!asic.online && <Banner kind="bad">{asic.error}</Banner>}
      {s && (
        <>
          <div className="grid grid-4">
            <Stat label="Hashrate" value={formatRate(s.hashrate_now)} hint={`average ${formatRate(s.hashrate_avg)}`} />
            <Stat label="Shares accepted / rejected" value={`${s.accepted ?? "—"} / ${s.rejected ?? "—"}`} hint={`up ${formatDuration(s.elapsed_secs)}`} />
            <Stat label="Hardware errors" value={s.hardware_errors ?? "—"} hint={hwRate != null ? `${hwRate.toFixed(2)}% of results` : undefined} />
            <Stat
              label="Hottest reading"
              value={s.max_temp_c != null ? `${s.max_temp_c.toFixed(0)} °C` : "—"}
              hint={s.fans_rpm.length ? `fans ${s.fans_rpm.join(" / ")} rpm` : undefined}
            />
          </div>
          {powerCost != null && (
            <p className="muted">
              Electricity: about <strong>{formatMoney(powerCost, currency)}</strong> a day at {asic.power_watts} W.
            </p>
          )}
          {s.pools.length > 0 && (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>#</th>
                    <th>Pool</th>
                    <th>Worker</th>
                    <th>Status</th>
                    <th className="num">Accepted</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {s.pools.map((p) => (
                    <tr key={p.index}>
                      <td className="mono">{p.index}</td>
                      <td className="mono">{p.url}</td>
                      <td className="mono">{p.user}</td>
                      <td>
                        {p.active ? <Pill tone="good">in use</Pill> : <span className="muted">{p.status}</span>}
                      </td>
                      <td className="num">{p.accepted}</td>
                      <td>
                        {!p.active && (
                          <button className="btn small" disabled={busy} onClick={() => onSwitch(p.index)}>
                            Make primary
                          </button>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {s.warnings.length > 0 && <p className="faint">Not reported by this miner: {s.warnings.map((w) => w.split(":")[0]).join(", ")}.</p>}
        </>
      )}
    </Card>
  );
}

export function Asics() {
  const { coins, settings } = useAppData();
  const [asics, setAsics] = useState<AsicView[] | null>(null);
  const [input, setInput] = useState<AsicInput>(emptyInput);
  const [subnet, setSubnet] = useState("");
  const [consent, setConsent] = useState(false);
  const [found, setFound] = useState<FoundMiner[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setAsics(await api.asicStatuses());
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  useEffect(() => {
    void refresh();
    const id = window.setInterval(() => {
      if (!document.hidden) void refresh();
    }, REFRESH_MS);
    return () => window.clearInterval(id);
  }, [refresh]);

  async function act(fn: () => Promise<unknown>, done?: string) {
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      await fn();
      if (done) setMessage(done);
      await refresh();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const asicCoins = coins.filter((c) => c.viable_compute.includes("asic"));
  const currency = settings?.currency ?? "USD";

  return (
    <>
      <PageHead
        title="ASICs"
        intro="ASICs mine on their own firmware and connect to their pools themselves. This page monitors them on your local network through the cgminer API (port 4028), and switches pools where the firmware allows it. Experimental."
        actions={<button className="btn" onClick={() => void refresh()}>Refresh</button>}
      />
      {error && <Banner kind="bad" onClose={() => setError(null)}>{error}</Banner>}
      {message && <Banner kind="info" onClose={() => setMessage(null)}>{message}</Banner>}

      {asics?.length === 0 && (
        <Card title="No ASICs yet">
          <p className="muted">
            You don't need one for CPU mining. Bitcoin, Litecoin and Dogecoin can only be mined competitively with ASIC
            hardware; if you add one later, it will appear here.
          </p>
        </Card>
      )}
      {asics?.map((a) => (
        <AsicCard
          key={a.id}
          asic={a}
          currency={currency}
          pricePerKwh={settings?.electricity_price_per_kwh ?? 0}
          busy={busy}
          onRemove={() => void act(() => api.removeAsic(a.id))}
          onSwitch={(pool) => void act(() => api.switchAsicPool(a.id, pool), `Pool ${pool} is now primary on ${a.label}.`)}
        />
      ))}

      <div className="grid grid-2">
        <Card title="Add a miner" sub="The app checks that a miner answers before adding it.">
          <div className="form-row">
            <Field label="Name">
              <input value={input.label} maxLength={60} placeholder="Garage S9" onChange={(e) => setInput({ ...input, label: e.target.value })} />
            </Field>
            <Field label="IP address or local name">
              <input className="mono" value={input.host} placeholder="192.168.1.50" onChange={(e) => setInput({ ...input, host: e.target.value })} />
            </Field>
            <Field label="API port">
              <NumberInput value={input.port} min={1} max={65535} step={1} onChange={(v) => setInput({ ...input, port: v == null ? null : Math.round(v) })} allowEmpty />
            </Field>
          </div>
          <div className="form-row">
            <Field label="Mines">
              <select value={input.coin ?? ""} onChange={(e) => setInput({ ...input, coin: (e.target.value || null) as CoinId | null })}>
                <option value="">Not specified</option>
                {asicCoins.map((c) => (
                  <option key={c.coin} value={c.coin}>{c.coin} · {c.name}</option>
                ))}
              </select>
            </Field>
            <Field label="Power at the wall (W)" help="For electricity cost">
              <NumberInput value={input.power_watts} min={0} allowEmpty placeholder="Unknown" onChange={(v) => setInput({ ...input, power_watts: v })} />
            </Field>
          </div>
          <div className="actions">
            <button
              className="btn primary"
              disabled={busy || !input.label.trim() || !input.host.trim()}
              onClick={() => void act(async () => { await api.addAsic(input); setInput(emptyInput); }, "Miner added.")}
            >
              {busy ? "Checking…" : "Add miner"}
            </button>
          </div>
        </Card>

        <Card title="Find miners on your network" sub="Checks one local network (up to 254 addresses) for a miner API. Runs only when you press Scan.">
          <div className="form-row end">
            <Field label="Network">
              <input className="mono" value={subnet} placeholder="192.168.1.x" onChange={(e) => setSubnet(e.target.value)} />
            </Field>
            <button
              className="btn"
              disabled={busy || !consent || !subnet.trim()}
              onClick={() => void act(async () => setFound(await api.scanNetwork(subnet, input.port)))}
            >
              {busy ? "Scanning…" : "Scan"}
            </button>
          </div>
          <label className="check">
            <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} />
            <span>
              This is my network, or I have permission to scan it
              <span className="help">Only private addresses (such as 192.168.x.x) can be scanned.</span>
            </span>
          </label>
          {found && (
            <div className="list">
              {found.length === 0 && <p className="empty">No miners answered on that network.</p>}
              {found.map((f) => (
                <div className="list-item" key={f.ip}>
                  <div>
                    <div className="title mono">{f.ip}:{f.port}</div>
                    <div className="meta">{f.miner ?? "miner API"}</div>
                  </div>
                  <button className="btn small" onClick={() => setInput({ ...input, host: f.ip, port: f.port, label: input.label || (f.miner ?? f.ip) })}>
                    Use
                  </button>
                </div>
              ))}
            </div>
          )}
        </Card>
      </div>
    </>
  );
}
