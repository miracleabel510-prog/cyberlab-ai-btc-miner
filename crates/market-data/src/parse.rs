//! Parsers for each source. Every function validates what it returns:
//! a usable value or an error message, never a silent zero.

use json_lite::Json;
use mining_core::CoinId;

fn parse(body: &str) -> Result<Json, String> {
    json_lite::parse(body).map_err(|e| format!("unreadable reply: {e}"))
}

fn positive(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite() && *x > 0.0)
}

/// Bitcoin-style difficulty to hashrate: D × 2³² / block time.
pub fn hashrate_from_difficulty(difficulty: f64, block_time_secs: f64) -> f64 {
    difficulty * 4_294_967_296.0 / block_time_secs
}

/// CoinGecko `/simple/price`: `{"monero":{"usd":150.1},...}`.
pub fn coingecko_prices(body: &str, currency: &str) -> Result<Vec<(CoinId, f64)>, String> {
    let root = parse(body)?;
    if let Some(msg) = root.get("status").and_then(|s| s.get("error_message")).and_then(Json::as_str) {
        return Err(format!("CoinGecko: {msg}"));
    }
    let key = currency.trim().to_ascii_lowercase();
    let prices: Vec<(CoinId, f64)> = CoinId::ALL
        .into_iter()
        .filter_map(|coin| {
            let price = root.get(crate::coingecko_id(coin))?.get(&key).and_then(Json::as_f64);
            positive(price).map(|p| (coin, p))
        })
        .collect();
    if prices.is_empty() && !root.as_object().is_empty() {
        return Err(format!("CoinGecko returned no prices in {}", key.to_ascii_uppercase()));
    }
    Ok(prices)
}

/// xmrchain.net `/api/networkinfo` (JSend). Prefers `hash_rate`, falls
/// back to difficulty / block time.
pub fn xmrchain_networkinfo(body: &str, block_time_secs: f64) -> Result<(f64, Option<u64>), String> {
    let root = parse(body)?;
    if let Some(status) = root.get("status").and_then(Json::as_str) {
        if status != "success" {
            return Err(format!("xmrchain.net returned status {status}"));
        }
    }
    let data = root.get("data").ok_or("xmrchain.net reply has no data")?;
    let target = positive(data.get("target").and_then(Json::as_f64)).unwrap_or(block_time_secs);
    let hashrate = positive(data.get("hash_rate").and_then(Json::as_f64))
        .or_else(|| positive(data.get("difficulty").and_then(Json::as_f64)).map(|d| d / target))
        .ok_or("xmrchain.net reply has no hash rate or difficulty")?;
    Ok((hashrate, data.get("height").and_then(Json::as_u64)))
}

/// mempool.space-style `/api/v1/mining/hashrate/:period`. Prefers
/// `currentHashrate`, falls back to `currentDifficulty`.
pub fn mempool_hashrate(body: &str, block_time_secs: f64) -> Result<f64, String> {
    let root = parse(body)?;
    positive(root.get("currentHashrate").and_then(Json::as_f64))
        .or_else(|| {
            positive(root.get("currentDifficulty").and_then(Json::as_f64))
                .map(|d| hashrate_from_difficulty(d, block_time_secs))
        })
        .ok_or_else(|| "network hashrate missing from the reply".to_string())
}

/// `/api/blocks/tip/height`: a bare integer.
pub fn tip_height(body: &str) -> Result<u64, String> {
    body.trim()
        .parse::<u64>()
        .ok()
        .filter(|h| *h > 0)
        .ok_or_else(|| "block height missing from the reply".to_string())
}

/// Number that may be sent as a JSON number or a decimal string.
fn number(v: Option<&Json>) -> Option<f64> {
    v.and_then(Json::as_f64)
}

/// Blockbook status (`GET /api`): `backend.difficulty` (often a string)
/// and `backend.blocks`. Returns (difficulty, height).
pub fn blockbook_status(body: &str) -> Result<(f64, u64), String> {
    let root = parse(body)?;
    let backend = root.get("backend").ok_or("Blockbook reply has no backend section")?;
    let difficulty = positive(number(backend.get("difficulty"))).ok_or("Blockbook reply has no difficulty")?;
    let height = backend
        .get("blocks")
        .and_then(Json::as_u64)
        .or_else(|| root.get("blockbook").and_then(|b| b.get("bestHeight")).and_then(Json::as_u64))
        .filter(|h| *h > 0)
        .ok_or("Blockbook reply has no block height")?;
    Ok((difficulty, height))
}

/// The newest block from a list reply: `{"items":[...]}` or a bare array.
fn newest_block(root: &Json) -> Option<&Json> {
    let items = root.get("items").map(Json::as_array).unwrap_or_else(|| root.as_array());
    items
        .iter()
        .max_by_key(|b| b.get("height").and_then(Json::as_u64).unwrap_or(0))
}

/// Blockscout v2 `GET /api/v2/blocks?type=block`: newest block's
/// `difficulty` and `height`. Returns (difficulty, height).
pub fn blockscout_latest_block(body: &str) -> Result<(f64, u64), String> {
    let root = parse(body)?;
    let block = newest_block(&root).ok_or("Blockscout returned no blocks")?;
    let difficulty = positive(number(block.get("difficulty"))).ok_or("Blockscout block has no difficulty")?;
    let height = block
        .get("height")
        .and_then(Json::as_u64)
        .filter(|h| *h > 0)
        .ok_or("Blockscout block has no height")?;
    Ok((difficulty, height))
}

/// Blockscout v2 `GET /api/v2/stats`: `average_block_time` in milliseconds,
/// returned in seconds. Only plausible values (1 s to 10 min) are used.
pub fn blockscout_average_block_time(body: &str) -> Result<f64, String> {
    let root = parse(body)?;
    let ms = positive(number(root.get("average_block_time"))).ok_or("Blockscout stats have no average block time")?;
    let secs = ms / 1000.0;
    if (1.0..=600.0).contains(&secs) {
        Ok(secs)
    } else {
        Err(format!("implausible average block time {secs} s"))
    }
}

/// Ergo explorer `GET /api/v1/blocks?limit=1…`: newest block's
/// `difficulty`, `height` and `minerReward` (nanoERG). Returns
/// (difficulty, height, reward in ERG).
pub fn ergo_latest_block(body: &str) -> Result<(f64, u64, f64), String> {
    let root = parse(body)?;
    let block = newest_block(&root).ok_or("the Ergo explorer returned no blocks")?;
    let difficulty = positive(number(block.get("difficulty"))).ok_or("Ergo block has no difficulty")?;
    let height = block
        .get("height")
        .and_then(Json::as_u64)
        .filter(|h| *h > 0)
        .ok_or("Ergo block has no height")?;
    let nano = positive(number(block.get("minerReward"))).ok_or("Ergo block has no miner reward")?;
    let reward = nano / 1e9;
    if !(0.01..=1000.0).contains(&reward) {
        return Err(format!("implausible Ergo miner reward {reward} ERG"));
    }
    Ok((difficulty, height, reward))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coingecko() {
        let p = coingecko_prices(r#"{"monero":{"usd":150.5},"bitcoin":{"usd":0}}"#, "USD").unwrap();
        assert_eq!(p, vec![(CoinId::Xmr, 150.5)]);
        assert!(coingecko_prices(r#"{"monero":{"eur":1}}"#, "usd").is_err());
        let limited = r#"{"status":{"error_code":429,"error_message":"You've exceeded the Rate Limit."}}"#;
        assert!(coingecko_prices(limited, "usd").unwrap_err().contains("Rate Limit"));
        assert!(coingecko_prices("<html>", "usd").is_err());
    }

    #[test]
    fn xmrchain() {
        let (h, height) = xmrchain_networkinfo(
            r#"{"data":{"difficulty":600000000000,"target":120,"height":3600000},"status":"success"}"#,
            120.0,
        )
        .unwrap();
        assert_eq!(h, 5e9);
        assert_eq!(height, Some(3600000));
        assert!(xmrchain_networkinfo(r#"{"status":"fail","data":{}}"#, 120.0).is_err());
        assert!(xmrchain_networkinfo(r#"{"status":"success","data":{}}"#, 120.0).is_err());
    }

    #[test]
    fn mempool() {
        assert_eq!(mempool_hashrate(r#"{"currentHashrate":9.3e20}"#, 600.0).unwrap(), 9.3e20);
        let from_diff = mempool_hashrate(r#"{"currentDifficulty":1.0}"#, 600.0).unwrap();
        assert!((from_diff - 4294967296.0 / 600.0).abs() < 1e-6);
        assert!(mempool_hashrate("{}", 600.0).is_err());
        assert_eq!(tip_height(" 953408\n").unwrap(), 953408);
        assert!(tip_height("Too many requests").is_err());
    }

    #[test]
    fn blockbook() {
        // Shaped like Blockbook's documented status page.
        let body = r#"{"blockbook":{"coin":"Ravencoin","bestHeight":4448019,"inSync":true},
            "backend":{"chain":"main","blocks":4448019,"headers":4448019,"difficulty":"47124.00512","version":"4060100"}}"#;
        assert_eq!(blockbook_status(body).unwrap(), (47124.00512, 4448019));
        assert!(blockbook_status(r#"{"backend":{"blocks":1}}"#).is_err());
        assert!(blockbook_status("<html>").is_err());
    }

    #[test]
    fn blockscout() {
        let blocks = r#"{"items":[
            {"height":25210301,"difficulty":"2010000000000000","timestamp":"2026-12-01T00:00:13.000000Z",
             "rewards":[{"reward":"1638400000000000000","type":"Miner Reward"}]},
            {"height":25210300,"difficulty":"2009000000000000"}],"next_page_params":null}"#;
        assert_eq!(blockscout_latest_block(blocks).unwrap(), (2.01e15, 25210301));
        assert!(blockscout_latest_block(r#"{"items":[]}"#).is_err());
        assert_eq!(blockscout_average_block_time(r#"{"average_block_time":13123.0,"total_blocks":"25210301"}"#).unwrap(), 13.123);
        assert!(blockscout_average_block_time(r#"{"average_block_time":0}"#).is_err());
        assert!(blockscout_average_block_time(r#"{"average_block_time":9000000}"#).is_err());
    }

    #[test]
    fn ergo() {
        let body = r#"{"items":[{"id":"ab","height":1650000,"timestamp":1765000000000,
            "difficulty":381780000000000,"minerReward":9000000000,"size":1200}],"total":1650000}"#;
        let (d, h, r) = ergo_latest_block(body).unwrap();
        assert_eq!((d, h, r), (3.8178e14, 1650000, 9.0));
        assert!(ergo_latest_block(r#"{"items":[{"height":5,"difficulty":10}]}"#).is_err());
    }
}
