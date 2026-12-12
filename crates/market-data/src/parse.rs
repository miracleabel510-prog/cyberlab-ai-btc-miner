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
}
