import { useState } from "react";
import { DEMO_MODE } from "./api";
import { useAppData } from "./AppData";
import { Banner, Pill } from "./components/ui";
import { stateCoin, stateTone } from "./format";
import { Dashboard } from "./dashboard/Dashboard";
import { Coins } from "./coin-manager/Coins";
import { Hardware } from "./hardware-manager/Hardware";
import { SmartMining } from "./smart-mining/SmartMining";
import { SettingsPage } from "./settings/SettingsPage";
import { PoolsWallets } from "./pages/PoolsWallets";
import { History } from "./pages/History";
import { Asics } from "./pages/Asics";

const PAGES = [
  { id: "dashboard", label: "Dashboard" },
  { id: "pools", label: "Pools & payouts" },
  { id: "smart", label: "Smart Mining" },
  { id: "coins", label: "Coins" },
  { id: "hardware", label: "Hardware" },
  { id: "asics", label: "ASICs" },
  { id: "history", label: "History & audit" },
  { id: "settings", label: "Settings" },
] as const;

export type PageId = (typeof PAGES)[number]["id"];

function Mark() {
  return (
    <svg className="brand-mark" viewBox="0 0 32 32" aria-hidden="true">
      <rect x="1" y="1" width="30" height="30" rx="7" fill="#0b1220" stroke="#1f2a44" />
      <polygon points="16,5.5 25.1,10.75 25.1,21.25 16,26.5 6.9,21.25 6.9,10.75" fill="none" stroke="#2dd4bf" strokeWidth="2.2" />
      <polygon points="16,11.2 20.2,13.6 20.2,18.4 16,20.8 11.8,18.4 11.8,13.6" fill="#fbbf24" />
    </svg>
  );
}

export function App() {
  const [page, setPage] = useState<PageId>("dashboard");
  const { status, overview, loadError } = useAppData();

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand">
          <Mark />
          <div>
            <div className="brand-name">CyberLab AI</div>
            <div className="brand-sub">BTC Miner</div>
          </div>
        </div>
        <nav className="nav" aria-label="Main">
          {PAGES.map((p) => (
            <button key={p.id} aria-current={page === p.id ? "page" : undefined} onClick={() => setPage(p.id)}>
              {p.label}
              {p.id === "dashboard" && status && status.state.state !== "stopped" && (
                <Pill tone={stateTone(status.state)}>{stateCoin(status.state) ?? status.label}</Pill>
              )}
            </button>
          ))}
        </nav>
        <div className="sidebar-foot">
          <span>Mining starts only when you press Start, and stops when you close the app.</span>
          <span className="faint">v{overview?.app_version ?? "…"}</span>
        </div>
      </aside>

      <main className="main">
        {DEMO_MODE && (
          <Banner kind="demo">
            <strong>Demo mode.</strong> This is the interface running in a browser against sample data. Nothing is
            mined and nothing is saved.
          </Banner>
        )}
        {loadError && <Banner kind="bad">Could not load the application state: {loadError}</Banner>}
        {page === "dashboard" && <Dashboard go={setPage} />}
        {page === "pools" && <PoolsWallets />}
        {page === "smart" && <SmartMining />}
        {page === "coins" && <Coins />}
        {page === "hardware" && <Hardware />}
        {page === "asics" && <Asics />}
        {page === "history" && <History />}
        {page === "settings" && <SettingsPage />}
      </main>
    </div>
  );
}
