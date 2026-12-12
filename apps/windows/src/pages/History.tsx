import { useEffect, useState } from "react";
import { api, type AuditRow, type SessionRecord } from "../api";
import { Banner, Card, PageHead, Pill, errorText } from "../components/ui";
import { formatDuration, formatRate, formatTime } from "../format";

export function History() {
  const [sessions, setSessions] = useState<SessionRecord[]>([]);
  const [audit, setAudit] = useState<AuditRow[]>([]);
  const [error, setError] = useState<string | null>(null);

  const load = () =>
    Promise.all([api.sessions(50), api.audit(200)])
      .then(([s, a]) => {
        setSessions(s);
        setAudit(a);
      })
      .catch((e) => setError(errorText(e)));

  useEffect(() => {
    void load();
  }, []);

  return (
    <>
      <PageHead
        title="History & audit"
        intro="Every session, and every action that changes what the app can do. The audit log is append-only."
        actions={<button className="btn" onClick={() => void load()}>Refresh</button>}
      />
      {error && <Banner kind="bad">{error}</Banner>}

      <Card title="Sessions">
        {sessions.length === 0 ? (
          <p className="empty">No sessions yet.</p>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>#</th>
                  <th>Coin</th>
                  <th>Started</th>
                  <th className="num">Duration</th>
                  <th className="num">Avg hashrate</th>
                  <th className="num">Shares</th>
                  <th>Result</th>
                </tr>
              </thead>
              <tbody>
                {sessions.map((s) => (
                  <tr key={s.id}>
                    <td className="mono">{s.id}</td>
                    <td>
                      <strong>{s.coin}</strong> <span className="faint">{s.mode}</span>
                      <div className="faint mono">{s.pool_url}</div>
                    </td>
                    <td>{formatTime(s.started_at)}</td>
                    <td className="num">{s.ended_at ? formatDuration(s.ended_at - s.started_at) : "running"}</td>
                    <td className="num">{formatRate(s.avg_hashrate_60s)}</td>
                    <td className="num">{s.shares_accepted} / {s.shares_rejected}</td>
                    <td>
                      {s.end_state ? (
                        <Pill tone={s.end_state === "stopped" ? "muted" : "bad"}>{s.end_state}</Pill>
                      ) : (
                        <Pill tone="good">open</Pill>
                      )}
                      {s.end_reason && <div className="faint">{s.end_reason}</div>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      <Card title="Audit log" sub="Most recent first. Long addresses and tokens are shortened before they are written.">
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>When</th>
                <th>Who</th>
                <th>Action</th>
                <th>Detail</th>
              </tr>
            </thead>
            <tbody>
              {audit.map((a, i) => (
                <tr key={`${a.at}-${i}`}>
                  <td>{formatTime(a.at)}</td>
                  <td>{a.actor}</td>
                  <td className="mono">{a.action}</td>
                  <td className="notes">{a.detail}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Card>
    </>
  );
}
