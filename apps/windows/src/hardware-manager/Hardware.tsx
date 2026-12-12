import { useState } from "react";
import { useAppData } from "../AppData";
import { Banner, Card, PageHead, Pill, errorText } from "../components/ui";

export function Hardware() {
  const { hardware, rescanHardware } = useAppData();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function rescan() {
    setBusy(true);
    setError(null);
    try {
      await rescanHardware();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <PageHead
        title="Hardware"
        intro="This computer's processors, detected with Windows' own tools and nvidia-smi. ASICs on your network are separate machines: add and monitor them on the ASICs page."
        actions={
          <button className="btn" disabled={busy} onClick={() => void rescan()}>
            {busy ? "Scanning…" : "Scan again"}
          </button>
        }
      />
      {error && <Banner kind="bad">{error}</Banner>}
      {hardware?.warnings.map((w) => (
        <Banner key={w} kind="warn">{w}</Banner>
      ))}
      <Card title="Devices">
        {!hardware ? (
          <p className="empty">Scanning…</p>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Type</th>
                  <th>Device</th>
                  <th>Vendor</th>
                  <th className="num">Threads</th>
                  <th className="num">Memory</th>
                  <th>Driver</th>
                  <th>Can mine in Phase 1</th>
                </tr>
              </thead>
              <tbody>
                {hardware.devices.map((d) => (
                  <tr key={d.id}>
                    <td>{d.compute.toUpperCase()}</td>
                    <td>{d.name}</td>
                    <td>{d.vendor}</td>
                    <td className="num">{d.threads ?? "—"}</td>
                    <td className="num">{d.memory_mb ? `${(d.memory_mb / 1024).toFixed(1)} GB` : "—"}</td>
                    <td className="mono">{d.driver ?? "—"}</td>
                    <td>
                      {d.compute === "cpu" ? (
                        <Pill tone="warn">XMR (experimental)</Pill>
                      ) : (
                        <Pill tone="muted">GPU backends in Phase 3</Pill>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </>
  );
}
