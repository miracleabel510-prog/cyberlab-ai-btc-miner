import { BACKEND_NAME } from "../api";
import { useAppData } from "../AppData";
import { Card, PageHead, Pill } from "../components/ui";
import { STATUS_TEXT, STATUS_TONE } from "../format";

export function Coins() {
  const { coins } = useAppData();
  return (
    <>
      <PageHead
        title="Coins"
        intro="The integration registry. A coin is marked tested only after it has mined accepted shares on reference hardware, so this page never claims more than the app can do."
      />
      <Card title="Integration registry" sub="Status on this computer accounts for the hardware that was detected.">
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Coin</th>
                <th>Algorithm</th>
                <th>Viable hardware</th>
                <th>Our integration</th>
                <th>On this computer</th>
                <th>Notes</th>
              </tr>
            </thead>
            <tbody>
              {coins.map((c) => (
                <tr key={c.coin}>
                  <td>
                    <strong>{c.coin}</strong> <span className="muted">{c.name}</span>
                  </td>
                  <td>{c.algorithm_name}</td>
                  <td>{c.viable_compute.map((v) => v.toUpperCase()).join(" / ")}</td>
                  <td>
                    <Pill tone={STATUS_TONE[c.integration]}>{STATUS_TEXT[c.integration]}</Pill>
                  </td>
                  <td>
                    <Pill tone={STATUS_TONE[c.status_here]}>{STATUS_TEXT[c.status_here]}</Pill>
                    {c.backend_here && (
                      <div className="faint">
                        with {BACKEND_NAME[c.backend_here]}
                        {c.dev_fee_percent != null ? ` (${c.dev_fee_percent}% fee)` : ""}
                      </div>
                    )}
                  </td>
                  <td className="notes">
                    {c.notes}
                    {c.merge_mined_with && <div className="faint">Merge-mined with {c.merge_mined_with}.</div>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Card>
    </>
  );
}
