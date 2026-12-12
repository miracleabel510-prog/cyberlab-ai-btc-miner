-- CyberLab AI BTC Miner: initial schema.
--
-- Conventions
--   * Timestamps are Unix seconds (INTEGER).
--   * Money is stored in the user's currency at the time of the record.
--   * Coins and algorithms are synced from the in-code registry at every
--     start; the code is the source of truth for support status.
--   * The app enables `PRAGMA foreign_keys = ON` on every connection.

CREATE TABLE algorithms (
    id              TEXT PRIMARY KEY,               -- e.g. 'randomx'
    name            TEXT NOT NULL,
    hashrate_unit   TEXT NOT NULL,
    version         INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE coins (
    ticker                  TEXT PRIMARY KEY,       -- e.g. 'XMR'
    name                    TEXT NOT NULL,
    algorithm_id            TEXT NOT NULL REFERENCES algorithms(id),
    target_block_time_secs  INTEGER NOT NULL CHECK (target_block_time_secs > 0),
    integration_status      TEXT NOT NULL CHECK (integration_status IN
                                ('supported_tested', 'supported_experimental', 'not_yet_implemented')),
    enabled                 INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    synced_at               INTEGER NOT NULL
);

CREATE TABLE hardware_devices (
    id              INTEGER PRIMARY KEY,
    device_key      TEXT NOT NULL,                  -- 'cpu0', 'nvidia0', ...
    compute_class   TEXT NOT NULL CHECK (compute_class IN ('cpu', 'gpu', 'asic')),
    vendor          TEXT NOT NULL,
    name            TEXT NOT NULL,
    threads         INTEGER,
    memory_mb       INTEGER,
    driver          TEXT,
    first_seen_at   INTEGER NOT NULL,
    last_seen_at    INTEGER NOT NULL,
    UNIQUE (device_key, name)
);

CREATE TABLE mining_pools (
    id                    INTEGER PRIMARY KEY,
    coin                  TEXT NOT NULL REFERENCES coins(ticker),
    label                 TEXT NOT NULL,
    url                   TEXT NOT NULL,            -- normalised stratum URL
    worker_name           TEXT NOT NULL,
    priority              INTEGER NOT NULL DEFAULT 0,  -- lower is tried first
    pool_fee_percent      REAL NOT NULL DEFAULT 1.0
                              CHECK (pool_fee_percent >= 0 AND pool_fee_percent < 100),
    allow_private_host    INTEGER NOT NULL DEFAULT 0 CHECK (allow_private_host IN (0, 1)),
    consecutive_failures  INTEGER NOT NULL DEFAULT 0,
    cooldown_until        INTEGER,
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL
);

-- Public payout addresses only. Seed phrases and private keys are
-- rejected by the wallet manager and never stored.
CREATE TABLE wallet_profiles (
    id              INTEGER PRIMARY KEY,
    coin            TEXT NOT NULL REFERENCES coins(ticker),
    label           TEXT NOT NULL,
    address         TEXT NOT NULL,
    address_kind    TEXT NOT NULL,
    created_at      INTEGER NOT NULL,
    UNIQUE (coin, address)
);

-- Miner programs the user has inspected and trusted. A backend runs only
-- if its file still hashes to the trusted value.
CREATE TABLE backend_binaries (
    id              INTEGER PRIMARY KEY,
    backend         TEXT NOT NULL CHECK (backend IN ('xmrig')),
    path            TEXT NOT NULL,
    sha256          TEXT NOT NULL CHECK (length(sha256) = 64),
    size_bytes      INTEGER NOT NULL CHECK (size_bytes > 0),
    trusted_at      INTEGER NOT NULL,
    UNIQUE (backend, path)
);

CREATE TABLE mining_sessions (
    id               INTEGER PRIMARY KEY,
    coin             TEXT NOT NULL REFERENCES coins(ticker),
    mode             TEXT NOT NULL CHECK (mode IN ('manual', 'smart')),
    pool_id          INTEGER REFERENCES mining_pools(id) ON DELETE SET NULL,
    wallet_id        INTEGER REFERENCES wallet_profiles(id) ON DELETE SET NULL,
    pool_url         TEXT NOT NULL,                 -- copied at start
    backend          TEXT NOT NULL,
    backend_sha256   TEXT NOT NULL,
    worker_pid       INTEGER,
    started_at       INTEGER NOT NULL,
    ended_at         INTEGER,
    end_state        TEXT CHECK (end_state IN ('stopped', 'failed')),
    end_reason       TEXT,
    shares_accepted  INTEGER NOT NULL DEFAULT 0,
    shares_rejected  INTEGER NOT NULL DEFAULT 0,
    CHECK (ended_at IS NULL OR ended_at >= started_at),
    CHECK ((ended_at IS NULL) = (end_state IS NULL))
);

-- At most one open session. Every expression value is 1, so the unique
-- index admits a single row with ended_at IS NULL.
CREATE UNIQUE INDEX mining_sessions_one_open
    ON mining_sessions ((ended_at IS NULL)) WHERE ended_at IS NULL;

-- Cumulative share counts reported by the backend, sampled over time.
CREATE TABLE share_records (
    id              INTEGER PRIMARY KEY,
    session_id      INTEGER NOT NULL REFERENCES mining_sessions(id) ON DELETE CASCADE,
    recorded_at     INTEGER NOT NULL,
    accepted_total  INTEGER NOT NULL CHECK (accepted_total >= 0),
    rejected_total  INTEGER NOT NULL CHECK (rejected_total >= 0)
);

CREATE TABLE performance_metrics (
    id              INTEGER PRIMARY KEY,
    session_id      INTEGER NOT NULL REFERENCES mining_sessions(id) ON DELETE CASCADE,
    recorded_at     INTEGER NOT NULL,
    hashrate_10s    REAL,
    hashrate_60s    REAL,
    hashrate_15m    REAL,
    temperature_c   REAL,
    power_watts     REAL
);

CREATE TABLE profitability_snapshots (
    id                          INTEGER PRIMARY KEY,
    coin                        TEXT NOT NULL REFERENCES coins(ticker),
    recorded_at                 INTEGER NOT NULL,
    source                      TEXT NOT NULL,
    currency                    TEXT NOT NULL,
    network_hashrate            REAL NOT NULL,
    block_reward                REAL NOT NULL,
    block_time_secs             REAL NOT NULL,
    price                       REAL NOT NULL,
    hashrate                    REAL NOT NULL,
    power_watts                 REAL NOT NULL,
    electricity_price_per_kwh   REAL NOT NULL,
    pool_fee_fraction           REAL NOT NULL,
    coins_per_day               REAL NOT NULL,
    gross_revenue_per_day       REAL NOT NULL,
    pool_fees_per_day           REAL NOT NULL,
    electricity_cost_per_day    REAL NOT NULL,
    net_profit_per_day          REAL NOT NULL,
    freshness                   TEXT NOT NULL CHECK (freshness IN ('fresh', 'stale', 'expired')),
    confidence                  TEXT NOT NULL CHECK (confidence IN ('high', 'medium', 'low'))
);

-- Append-only: triggers below block UPDATE and DELETE.
CREATE TABLE audit_logs (
    id      INTEGER PRIMARY KEY,
    at      INTEGER NOT NULL,
    actor   TEXT NOT NULL CHECK (actor IN ('user', 'system')),
    action  TEXT NOT NULL,
    detail  TEXT NOT NULL DEFAULT ''
);

CREATE TRIGGER audit_logs_no_update BEFORE UPDATE ON audit_logs
BEGIN
    SELECT RAISE(ABORT, 'audit log is append-only');
END;

CREATE TRIGGER audit_logs_no_delete BEFORE DELETE ON audit_logs
BEGIN
    SELECT RAISE(ABORT, 'audit log is append-only');
END;

CREATE TABLE app_settings (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL,                      -- JSON
    updated_at  INTEGER NOT NULL
);

CREATE INDEX mining_pools_coin_priority     ON mining_pools (coin, priority);
CREATE INDEX mining_sessions_started        ON mining_sessions (started_at DESC);
CREATE INDEX share_records_session          ON share_records (session_id, recorded_at);
CREATE INDEX performance_metrics_session    ON performance_metrics (session_id, recorded_at);
CREATE INDEX profitability_snapshots_coin   ON profitability_snapshots (coin, recorded_at DESC);
CREATE INDEX audit_logs_at                  ON audit_logs (at DESC);
