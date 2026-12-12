-- Phase 2: network ASICs, monitored over the cgminer-compatible API.

CREATE TABLE asic_devices (
    id              INTEGER PRIMARY KEY,
    label           TEXT NOT NULL,
    host            TEXT NOT NULL,                  -- private IPv4 or local host name
    port            INTEGER NOT NULL DEFAULT 4028 CHECK (port BETWEEN 1 AND 65535),
    coin            TEXT REFERENCES coins(ticker),  -- what it mines, for profitability
    power_watts     REAL CHECK (power_watts IS NULL OR power_watts >= 0),
    added_at        INTEGER NOT NULL,
    last_seen_at    INTEGER,
    last_miner      TEXT,                           -- model or software last reported
    UNIQUE (host, port)
);

CREATE TABLE asic_samples (
    id               INTEGER PRIMARY KEY,
    asic_id          INTEGER NOT NULL REFERENCES asic_devices(id) ON DELETE CASCADE,
    recorded_at      INTEGER NOT NULL,
    hashrate         REAL,                          -- H/s
    accepted         INTEGER,
    rejected         INTEGER,
    hardware_errors  INTEGER,
    max_temp_c       REAL
);

CREATE INDEX asic_samples_device ON asic_samples (asic_id, recorded_at);
