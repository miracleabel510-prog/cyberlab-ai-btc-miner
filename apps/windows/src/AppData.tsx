import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { api, type CoinView, type DetectionReport, type Overview, type Settings, type StatusView } from "./api";

interface AppDataValue {
  overview: Overview | null;
  settings: Settings | null;
  status: StatusView | null;
  coins: CoinView[];
  hardware: DetectionReport | null;
  loadError: string | null;
  setStatus: (s: StatusView) => void;
  setSettings: (s: Settings) => void;
  refreshCoins: () => Promise<void>;
  rescanHardware: () => Promise<void>;
}

const Ctx = createContext<AppDataValue | null>(null);

export function useAppData(): AppDataValue {
  const v = useContext(Ctx);
  if (!v) throw new Error("useAppData outside provider");
  return v;
}

const POLL_MS = 2000;

export function AppDataProvider({ children }: { children: ReactNode }) {
  const [overview, setOverview] = useState<Overview | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [status, setStatus] = useState<StatusView | null>(null);
  const [coins, setCoins] = useState<CoinView[]>([]);
  const [hardware, setHardware] = useState<DetectionReport | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const polling = useRef(false);

  const refreshCoins = useCallback(async () => {
    setCoins(await api.coins());
  }, []);

  const rescanHardware = useCallback(async () => {
    setHardware(await api.detectHardware());
    await refreshCoins();
  }, [refreshCoins]);

  useEffect(() => {
    (async () => {
      try {
        const o = await api.overview();
        setOverview(o);
        setSettings(o.settings);
        setStatus(o.status);
        setHardware(o.hardware);
        if (!o.hardware) setHardware(await api.detectHardware());
        await refreshCoins();
      } catch (e) {
        setLoadError(e instanceof Error ? e.message : String(e));
      }
    })();
  }, [refreshCoins]);

  // Poll session status; skip while hidden or while a poll is in flight.
  useEffect(() => {
    const id = window.setInterval(async () => {
      if (document.hidden || polling.current) return;
      polling.current = true;
      try {
        setStatus(await api.status());
      } catch {
        /* transient; the next poll retries */
      } finally {
        polling.current = false;
      }
    }, POLL_MS);
    return () => window.clearInterval(id);
  }, []);

  const value: AppDataValue = {
    overview,
    settings,
    status,
    coins,
    hardware,
    loadError,
    setStatus,
    setSettings: (s) => {
      setSettings(s);
      void refreshCoins();
    },
    refreshCoins,
    rescanHardware,
  };
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}
