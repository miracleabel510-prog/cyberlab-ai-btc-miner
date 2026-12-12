//! Live market and network data for Smart Mining (Phase 5).
//!
//! Free, keyless, first-party sources only:
//! * prices: CoinGecko `/simple/price` (keyless tier, rate-limited per IP);
//! * Monero network: xmrchain.net explorer JSON API (`/api/networkinfo`);
//! * Bitcoin and Litecoin network: mempool.space and litecoinspace.org
//!   (`/api/v1/mining/hashrate/3d`, `/api/blocks/tip/height`);
//! * Ravencoin: its Blockbook explorer status page (difficulty, height);
//! * Ethereum Classic: its Blockscout explorer (latest block difficulty,
//!   average block time);
//! * Ergo: the Ergo Platform explorer API (latest block difficulty and
//!   miner reward).
//!
//! Block rewards come from each chain's published emission schedule
//! (Monero tail emission, Bitcoin, Litecoin and Ravencoin halvings, the
//! ETC ECIP-1017 era reductions) and leave out transaction fees, so
//! estimates err low. Ergo's reward is read from its newest block, which
//! already reflects the EIP-27 re-emission rules. Dogecoin and Zcash have
//! no free source here; the user can still type figures in.
//!
//! A CI job (`live-data` in `.github/workflows/ci.yml`) runs these parsers
//! against the real services, so a changed reply format shows up there.
//!
//! HTTP is behind the [`Fetcher`] trait: the app supplies a real client,
//! tests supply canned replies.

pub mod parse;
pub mod subsidy;

use mining_core::{CoinId, UnixSeconds};
use profitability_engine::MarketSnapshot;

/// Minimal HTTP GET. Returns the body of a successful response.
pub trait Fetcher {
    fn get(&self, url: &str) -> Result<String, String>;
}

impl<F: Fn(&str) -> Result<String, String>> Fetcher for F {
    fn get(&self, url: &str) -> Result<String, String> {
        self(url)
    }
}

pub fn coingecko_id(coin: CoinId) -> &'static str {
    match coin {
        CoinId::Btc => "bitcoin",
        CoinId::Ltc => "litecoin",
        CoinId::Doge => "dogecoin",
        CoinId::Xmr => "monero",
        CoinId::Rvn => "ravencoin",
        CoinId::Etc => "ethereum-classic",
        CoinId::Zec => "zcash",
        CoinId::Erg => "ergo",
    }
}

pub fn price_url(coins: &[CoinId], currency: &str) -> String {
    let ids: Vec<&str> = coins.iter().map(|c| coingecko_id(*c)).collect();
    format!(
        "https://api.coingecko.com/api/v3/simple/price?ids={}&vs_currencies={}",
        ids.join(","),
        currency.trim().to_ascii_lowercase()
    )
}

/// Where a coin's network data comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkSource {
    XmrChain,
    Mempool { base: &'static str, name: &'static str },
    /// Ravencoin's Blockbook explorer.
    Blockbook,
    /// Ethereum Classic's Blockscout explorer.
    Blockscout,
    /// The Ergo Platform explorer API.
    ErgoExplorer,
}

pub const RAVENCOIN_BLOCKBOOK: &str = "https://blockbook.ravencoin.org/api/";
pub const ETC_BLOCKSCOUT_BLOCKS: &str = "https://etc.blockscout.com/api/v2/blocks?type=block";
pub const ETC_BLOCKSCOUT_STATS: &str = "https://etc.blockscout.com/api/v2/stats";
pub const ERGO_EXPLORER_BLOCKS: &str =
    "https://api.ergoplatform.com/api/v1/blocks?offset=0&limit=1&sortBy=height&sortDirection=desc";

impl NetworkSource {
    pub fn for_coin(coin: CoinId) -> Option<NetworkSource> {
        match coin {
            CoinId::Xmr => Some(NetworkSource::XmrChain),
            CoinId::Btc => Some(NetworkSource::Mempool {
                base: "https://mempool.space",
                name: "mempool.space",
            }),
            CoinId::Ltc => Some(NetworkSource::Mempool {
                base: "https://litecoinspace.org",
                name: "litecoinspace.org",
            }),
            CoinId::Rvn => Some(NetworkSource::Blockbook),
            CoinId::Etc => Some(NetworkSource::Blockscout),
            CoinId::Erg => Some(NetworkSource::ErgoExplorer),
            CoinId::Doge | CoinId::Zec => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            NetworkSource::XmrChain => "xmrchain.net",
            NetworkSource::Mempool { name, .. } => name,
            NetworkSource::Blockbook => "blockbook.ravencoin.org",
            NetworkSource::Blockscout => "etc.blockscout.com",
            NetworkSource::ErgoExplorer => "api.ergoplatform.com",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetworkStats {
    pub network_hashrate: f64,
    pub block_reward: f64,
    pub block_time_secs: f64,
    pub height: Option<u64>,
    pub source: &'static str,
}

fn target_block_time(coin: CoinId) -> f64 {
    f64::from(algorithm_registry::coin(coin).target_block_time_secs)
}

pub fn fetch_network(f: &dyn Fetcher, coin: CoinId) -> Result<NetworkStats, String> {
    let source = NetworkSource::for_coin(coin)
        .ok_or_else(|| format!("no free live network source for {coin} yet; enter its figures by hand"))?;
    let block_time = target_block_time(coin);
    match source {
        NetworkSource::XmrChain => {
            let body = f.get("https://xmrchain.net/api/networkinfo")?;
            let (hashrate, height) = parse::xmrchain_networkinfo(&body, block_time)?;
            Ok(NetworkStats {
                network_hashrate: hashrate,
                block_reward: subsidy::MONERO_TAIL_EMISSION,
                block_time_secs: block_time,
                height,
                source: source.name(),
            })
        }
        NetworkSource::Mempool { base, .. } => {
            let hashrate = parse::mempool_hashrate(&f.get(&format!("{base}/api/v1/mining/hashrate/3d"))?, block_time)?;
            let height = parse::tip_height(&f.get(&format!("{base}/api/blocks/tip/height"))?)?;
            let reward = match coin {
                CoinId::Btc => subsidy::bitcoin(height),
                CoinId::Ltc => subsidy::litecoin(height),
                _ => unreachable!("mempool sources exist only for BTC and LTC"),
            };
            Ok(NetworkStats {
                network_hashrate: hashrate,
                block_reward: reward,
                block_time_secs: block_time,
                height: Some(height),
                source: source.name(),
            })
        }
        NetworkSource::Blockbook => {
            // KAWPOW uses Bitcoin-style difficulty.
            let (difficulty, height) = parse::blockbook_status(&f.get(RAVENCOIN_BLOCKBOOK)?)?;
            Ok(NetworkStats {
                network_hashrate: parse::hashrate_from_difficulty(difficulty, block_time),
                block_reward: subsidy::ravencoin(height),
                block_time_secs: block_time,
                height: Some(height),
                source: source.name(),
            })
        }
        NetworkSource::Blockscout => {
            // Etchash difficulty is the expected number of hashes per block.
            let (difficulty, height) = parse::blockscout_latest_block(&f.get(ETC_BLOCKSCOUT_BLOCKS)?)?;
            let block_time = f
                .get(ETC_BLOCKSCOUT_STATS)
                .and_then(|body| parse::blockscout_average_block_time(&body))
                .unwrap_or(block_time);
            Ok(NetworkStats {
                network_hashrate: difficulty / block_time,
                block_reward: subsidy::ethereum_classic(height),
                block_time_secs: block_time,
                height: Some(height),
                source: source.name(),
            })
        }
        NetworkSource::ErgoExplorer => {
            // Autolykos difficulty is also the expected hashes per block.
            let (difficulty, height, reward) = parse::ergo_latest_block(&f.get(ERGO_EXPLORER_BLOCKS)?)?;
            Ok(NetworkStats {
                network_hashrate: difficulty / block_time,
                block_reward: reward,
                block_time_secs: block_time,
                height: Some(height),
                source: source.name(),
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CoinError {
    pub coin: CoinId,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MarketReport {
    pub currency: String,
    pub fetched_at: UnixSeconds,
    pub snapshots: Vec<MarketSnapshot>,
    pub errors: Vec<CoinError>,
}

impl MarketReport {
    pub fn snapshot(&self, coin: CoinId) -> Option<&MarketSnapshot> {
        self.snapshots.iter().find(|s| s.coin == coin)
    }
}

/// Fetch prices for all `coins` in one call, then network data per coin.
pub fn fetch_market(f: &dyn Fetcher, coins: &[CoinId], currency: &str, now: UnixSeconds) -> MarketReport {
    let currency = currency.trim().to_ascii_uppercase();
    let mut report = MarketReport {
        currency: currency.clone(),
        fetched_at: now,
        snapshots: Vec::new(),
        errors: Vec::new(),
    };
    let prices = f
        .get(&price_url(coins, &currency))
        .and_then(|body| parse::coingecko_prices(&body, &currency));
    for &coin in coins {
        let price = match &prices {
            Ok(map) => match map.iter().find(|(c, _)| *c == coin) {
                Some((_, p)) => *p,
                None => {
                    report.errors.push(CoinError {
                        coin,
                        message: format!("CoinGecko has no {currency} price for {coin}"),
                    });
                    continue;
                }
            },
            Err(e) => {
                report.errors.push(CoinError {
                    coin,
                    message: format!("prices unavailable: {e}"),
                });
                continue;
            }
        };
        match fetch_network(f, coin) {
            Ok(n) => report.snapshots.push(MarketSnapshot {
                coin,
                network_hashrate: n.network_hashrate,
                block_reward: n.block_reward,
                block_time_secs: n.block_time_secs,
                price,
                fetched_at: now,
                source: format!("{} · prices CoinGecko", n.source),
            }),
            Err(message) => report.errors.push(CoinError { coin, message }),
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn fake(replies: HashMap<String, String>) -> impl Fn(&str) -> Result<String, String> {
        move |url: &str| replies.get(url).cloned().ok_or_else(|| format!("HTTP 404 for {url}"))
    }

    fn replies() -> HashMap<String, String> {
        let mut m = HashMap::new();
        m.insert(
            price_url(&[CoinId::Xmr, CoinId::Btc, CoinId::Ltc, CoinId::Doge], "NGN"),
            r#"{"monero":{"ngn":512345.5},"bitcoin":{"ngn":150000000},"litecoin":{"ngn":130000},"dogecoin":{"ngn":300}}"#.into(),
        );
        m.insert(
            "https://xmrchain.net/api/networkinfo".into(),
            r#"{"data":{"difficulty":681205290758,"hash_rate":5676710756,"height":3694084,"target":120,"status":"OK"},"status":"success"}"#.into(),
        );
        m.insert(
            "https://mempool.space/api/v1/mining/hashrate/3d".into(),
            r#"{"hashrates":[{"timestamp":1765000000,"avgHashrate":9.1e20}],"difficulty":[],"currentHashrate":9.3e20,"currentDifficulty":1.39e14}"#.into(),
        );
        m.insert("https://mempool.space/api/blocks/tip/height".into(), "953408".into());
        m.insert(
            "https://litecoinspace.org/api/v1/mining/hashrate/3d".into(),
            r#"{"currentDifficulty":8.5e7}"#.into(),
        );
        m.insert("https://litecoinspace.org/api/blocks/tip/height".into(), "3000000".into());
        m
    }

    #[test]
    fn builds_snapshots_from_live_sources() {
        let f = fake(replies());
        let r = fetch_market(&f, &[CoinId::Xmr, CoinId::Btc, CoinId::Ltc, CoinId::Doge], "ngn", 1000);
        assert_eq!(r.currency, "NGN");

        let xmr = r.snapshot(CoinId::Xmr).unwrap();
        assert_eq!(xmr.network_hashrate, 5676710756.0);
        assert_eq!(xmr.block_reward, 0.6);
        assert_eq!(xmr.block_time_secs, 120.0);
        assert_eq!(xmr.price, 512345.5);
        assert_eq!(xmr.fetched_at, 1000);
        assert!(xmr.source.contains("xmrchain.net"));

        let btc = r.snapshot(CoinId::Btc).unwrap();
        assert_eq!(btc.network_hashrate, 9.3e20);
        assert_eq!(btc.block_reward, 3.125);

        // Litecoin: hashrate from difficulty when currentHashrate is absent.
        let ltc = r.snapshot(CoinId::Ltc).unwrap();
        assert!((ltc.network_hashrate - 8.5e7 * 4294967296.0 / 150.0).abs() < 1.0);
        assert_eq!(ltc.block_reward, 6.25);

        // Ravencoin has a price but no free network source.
        assert_eq!(r.errors.len(), 1);
        assert_eq!(r.errors[0].coin, CoinId::Doge);
        assert!(r.errors[0].message.contains("by hand"));
    }

    #[test]
    fn gpu_coins_from_their_explorers() {
        let mut m = HashMap::new();
        m.insert(
            price_url(&[CoinId::Rvn, CoinId::Etc, CoinId::Erg], "USD"),
            r#"{"ravencoin":{"usd":0.0039},"ethereum-classic":{"usd":14.2},"ergo":{"usd":0.5}}"#.to_string(),
        );
        m.insert(
            RAVENCOIN_BLOCKBOOK.to_string(),
            r#"{"blockbook":{"bestHeight":4448019},"backend":{"blocks":4448019,"difficulty":"47124"}}"#.to_string(),
        );
        m.insert(
            ETC_BLOCKSCOUT_BLOCKS.to_string(),
            r#"{"items":[{"height":25210301,"difficulty":"2010000000000000"}]}"#.to_string(),
        );
        m.insert(ETC_BLOCKSCOUT_STATS.to_string(), r#"{"average_block_time":13000}"#.to_string());
        m.insert(
            ERGO_EXPLORER_BLOCKS.to_string(),
            r#"{"items":[{"height":1650000,"difficulty":381780000000000,"minerReward":9000000000}]}"#.to_string(),
        );
        let r = fetch_market(&fake(m), &[CoinId::Rvn, CoinId::Etc, CoinId::Erg], "USD", 7);
        assert!(r.errors.is_empty(), "{:?}", r.errors);

        let rvn = r.snapshot(CoinId::Rvn).unwrap();
        assert!((rvn.network_hashrate - 47124.0 * 4294967296.0 / 60.0).abs() < 1.0);
        assert_eq!(rvn.block_reward, 1250.0);

        let etc = r.snapshot(CoinId::Etc).unwrap();
        assert!((etc.network_hashrate - 2.01e15 / 13.0).abs() < 1.0);
        assert_eq!(etc.block_time_secs, 13.0);
        assert!((etc.block_reward - 1.6384).abs() < 1e-9);

        let erg = r.snapshot(CoinId::Erg).unwrap();
        assert!((erg.network_hashrate - 3.1815e12).abs() < 1e9);
        assert_eq!(erg.block_reward, 9.0);
        assert!(erg.source.contains("api.ergoplatform.com"));
    }

    #[test]
    fn etc_falls_back_to_the_target_block_time() {
        let mut m = HashMap::new();
        m.insert(price_url(&[CoinId::Etc], "USD"), r#"{"ethereum-classic":{"usd":14.2}}"#.to_string());
        m.insert(ETC_BLOCKSCOUT_BLOCKS.to_string(), r#"{"items":[{"height":21000000,"difficulty":"1300000000000000"}]}"#.to_string());
        let r = fetch_market(&fake(m), &[CoinId::Etc], "USD", 7);
        let etc = r.snapshot(CoinId::Etc).unwrap();
        assert_eq!(etc.block_time_secs, 13.0);
        assert!((etc.block_reward - 2.048).abs() < 1e-9);
    }

    #[test]
    fn price_outage_is_reported_per_coin() {
        let mut m = replies();
        m.retain(|k, _| !k.contains("coingecko"));
        let r = fetch_market(&fake(m), &[CoinId::Xmr, CoinId::Btc], "USD", 5);
        assert!(r.snapshots.is_empty());
        assert_eq!(r.errors.len(), 2);
        assert!(r.errors[0].message.starts_with("prices unavailable"));
    }

    #[test]
    fn price_url_shape() {
        assert_eq!(
            price_url(&[CoinId::Xmr, CoinId::Etc], " Usd "),
            "https://api.coingecko.com/api/v3/simple/price?ids=monero,ethereum-classic&vs_currencies=usd"
        );
    }
}
