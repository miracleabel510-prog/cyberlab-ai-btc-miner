import { useEffect, useState } from "react";
import { api, type BackendInspection, type Settings } from "../api";
import { useAppData } from "../AppData";
import { Banner, Card, Field, NumberInput, PageHead, Pill, errorText } from "../components/ui";
import { formatMoney } from "../format";

export function SettingsPage() {
  const { settings, setSettings, overview } = useAppData();
  const [draft, setDraft] = useState<Settings | null>(settings);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [path, setPath] = useState(settings?.xmrig_path ?? "");
  const [inspection, setInspection] = useState<BackendInspection | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (settings && !draft) {
      setDraft(settings);
      setPath(settings.xmrig_path ?? "");
    }
  }, [settings, draft]);

  if (!draft) return <PageHead title="Settings" intro="Loading…" />;
  const set = (patch: Partial<Settings>) => {
    setSaved(false);
    setDraft({ ...draft, ...patch });
  };

  async function run(fn: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const perDay = ((draft.cpu_power_watts * 24) / 1000) * draft.electricity_price_per_kwh;

  return (
    <>
      <PageHead
        title="Settings"
        intro="Costs, resource limits and Smart Mining rules. Changes apply the next time a session starts or resumes."
        actions={
          <>
            {saved && <Pill tone="good">Saved</Pill>}
            <button
              className="btn primary"
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  const s = await api.saveSettings(draft);
                  setSettings(s);
                  setDraft(s);
                  setSaved(true);
                })
              }
            >
              Save settings
            </button>
          </>
        }
      />
      {error && <Banner kind="bad" onClose={() => setError(null)}>{error}</Banner>}

      <div className="grid grid-2">
        <Card title="Electricity and costs" sub={`About ${formatMoney(perDay, draft.currency)} a day while CPU mining.`}>
          <div className="form-row">
            <Field label="Currency" help="3-letter code, e.g. USD, NGN, EUR">
              <input value={draft.currency} maxLength={4} onChange={(e) => set({ currency: e.target.value.toUpperCase() })} />
            </Field>
            <Field label="Electricity price per kWh">
              <NumberInput value={draft.electricity_price_per_kwh} min={0} onChange={(v) => set({ electricity_price_per_kwh: v ?? 0 })} />
            </Field>
            <Field label="CPU mining power (W)" help="Measure at the wall if you can">
              <NumberInput value={draft.cpu_power_watts} min={0} max={2000} onChange={(v) => set({ cpu_power_watts: v ?? 0 })} />
            </Field>
          </div>
        </Card>

        <Card title="CPU limits" sub="Keeps the computer usable while mining.">
          <div className="form-row">
            <Field label={`Threads the miner may use: ${draft.cpu_threads_percent}%`}>
              <input type="range" min={1} max={100} value={draft.cpu_threads_percent} onChange={(e) => set({ cpu_threads_percent: Number(e.target.value) })} />
            </Field>
            <Field label="Process priority">
              <select value={draft.cpu_priority} onChange={(e) => set({ cpu_priority: Number(e.target.value) })}>
                {["0 · idle", "1 · below normal (recommended)", "2 · normal", "3 · above normal", "4 · high", "5 · highest"].map((l, i) => (
                  <option key={l} value={i}>{l}</option>
                ))}
              </select>
            </Field>
            <Field label="Temperature limit (°C)" help="Applied to GPU readings once GPU backends land">
              <NumberInput value={draft.max_temperature_c} allowEmpty min={40} max={110} placeholder="No limit" onChange={(v) => set({ max_temperature_c: v })} />
            </Field>
          </div>
        </Card>

        <Card title="Smart Mining rules" sub="Stops the miner hopping between coins over small price moves.">
          <div className="form-row">
            <Field label="Minimum improvement to switch (%)">
              <NumberInput value={draft.min_improvement_percent} min={0} max={100} onChange={(v) => set({ min_improvement_percent: v ?? 0 })} />
            </Field>
            <Field label="Minimum minutes between switches">
              <NumberInput value={draft.min_minutes_between_switches} min={0} step={1} onChange={(v) => set({ min_minutes_between_switches: Math.round(v ?? 0) })} />
            </Field>
            <Field label={`Maximum electricity per day (${draft.currency})`} help="Leave empty for no limit">
              <NumberInput value={draft.max_electricity_cost_per_day} allowEmpty min={0} placeholder="No limit" onChange={(v) => set({ max_electricity_cost_per_day: v })} />
            </Field>
          </div>
          <label className="check">
            <input type="checkbox" checked={draft.stop_when_unprofitable} onChange={(e) => set({ stop_when_unprofitable: e.target.checked })} />
            <span>
              Don't mine when every option loses money
              <span className="help">Smart Mining recommends stopping instead of the least-bad coin.</span>
            </span>
          </label>
          <label className="check">
            <input type="checkbox" checked={draft.auto_stop_unprofitable} onChange={(e) => set({ auto_stop_unprofitable: e.target.checked })} />
            <span>
              Stop automatically when mining loses money
              <span className="help">
                While a session runs, checks live prices every 15 minutes (CoinGecko, xmrchain.net, mempool.space) and stops if
                the coin earns less than its electricity and fees. It never starts or switches mining by itself.
              </span>
            </span>
          </label>
        </Card>

        <Card title="Laptop and resources" sub="Keeps mining from getting in the way of using the computer.">
          <div className="form-row">
            <Field label="Monero memory mode" help={draft.randomx_mode === "light" ? "Needs about 400 MB free, but mines much more slowly" : "Needs about 2.5 GB of free memory"}>
              <select value={draft.randomx_mode} onChange={(e) => set({ randomx_mode: e.target.value as Settings["randomx_mode"] })}>
                <option value="auto">Auto (fast when memory allows)</option>
                <option value="fast">Fast</option>
                <option value="light">Light, for computers with little memory</option>
              </select>
            </Field>
            <Field label="Idle minutes before mining continues">
              <NumberInput value={draft.idle_minutes} min={1} max={240} step={1} onChange={(v) => set({ idle_minutes: Math.round(v ?? 5) })} />
            </Field>
          </div>
          <label className="check">
            <input type="checkbox" checked={draft.pause_on_battery} onChange={(e) => set({ pause_on_battery: e.target.checked })} />
            <span>
              Pause on battery
              <span className="help">Mining pauses when you unplug the laptop and continues when you plug it back in.</span>
            </span>
          </label>
          <label className="check">
            <input type="checkbox" checked={draft.mine_only_when_idle} onChange={(e) => set({ mine_only_when_idle: e.target.checked })} />
            <span>
              Mine only while I'm away
              <span className="help">Pauses as soon as you use the keyboard or mouse, and continues after the idle minutes above.</span>
            </span>
          </label>
        </Card>

        <Card title="Integrations">
          <label className="check">
            <input type="checkbox" checked={draft.allow_experimental} onChange={(e) => set({ allow_experimental: e.target.checked })} />
            <span>
              Allow experimental integrations
              <span className="help">
                Needed for XMR in Phase 1. Experimental means built but not yet verified end to end on reference hardware.
              </span>
            </span>
          </label>
          {overview && <p className="faint">Log file: <span className="mono">{overview.log_path}</span></p>}
        </Card>
      </div>

      <Card
        title="XMRig executable"
        sub="The app never downloads programs. Get XMRig yourself from its official GitHub releases (github.com/xmrig/xmrig), check the published SHA-256, then trust it here."
      >
        <div className="form-row end" style={{ gridTemplateColumns: "1fr auto" }}>
          <Field label="Full path to xmrig.exe">
            <input className="mono" value={path} placeholder="C:\Tools\xmrig\xmrig.exe" onChange={(e) => { setPath(e.target.value); setInspection(null); }} />
          </Field>
          <button className="btn" disabled={busy || !path.trim()} onClick={() => void run(async () => setInspection(await api.inspectBackend(path)))}>
            Inspect
          </button>
        </div>
        <p className="faint">
          Antivirus products usually flag miners as potentially unwanted software and may quarantine XMRig. Allow it only
          for a copy you downloaded yourself and verified.
        </p>
        {settings?.xmrig_path && !inspection && (
          <p className="muted">Trusted now: <span className="mono">{settings.xmrig_path}</span></p>
        )}
        {inspection && (
          <div className="list-item" style={{ alignItems: "flex-start" }}>
            <div style={{ display: "grid", gap: 6 }}>
              <div className="title">
                {inspection.file_name} <span className="muted">· {(inspection.size_bytes / 1_048_576).toFixed(1)} MB</span>{" "}
                {inspection.trusted ? <Pill tone="good">trusted</Pill> : <Pill tone="warn">not trusted yet</Pill>}
              </div>
              <div>
                <span className="faint">SHA-256 </span>
                <span className="hash">{inspection.sha256}</span>
              </div>
              {!inspection.looks_like_xmrig && (
                <span className="tone-warn">This file is not named like XMRig. Make sure it is the program you expect.</span>
              )}
              <span className="faint">Compare this hash with the one published for your download before trusting it.</span>
            </div>
            {!inspection.trusted && (
              <button
                className="btn primary"
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    const s = await api.trustBackend(inspection.path, inspection.sha256);
                    setSettings(s);
                    setDraft({ ...draft, xmrig_path: s.xmrig_path });
                    setInspection({ ...inspection, trusted: true });
                  })
                }
              >
                Trust this file
              </button>
            )}
          </div>
        )}
      </Card>
    </>
  );
}
