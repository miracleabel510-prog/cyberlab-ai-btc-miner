//! Runs the parsers against the real services. Ignored by default because
//! it needs the internet; CI runs it in the `live-data` job:
//!
//!     cargo test -p market-data --test live -- --ignored --nocapture
//!
//! Uses `curl`, so it needs no HTTP crate. Results are printed as GitHub
//! Actions annotations, so a changed reply format is visible on the run
//! page without downloading logs.

use market_data::{fetch_market, Fetcher};
use mining_core::CoinId;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::process::Command;

struct Curl {
    bodies: RefCell<BTreeMap<String, String>>,
}

impl Fetcher for Curl {
    fn get(&self, url: &str) -> Result<String, String> {
        let out = Command::new("curl")
            .args(["-sS", "-L", "--max-redirs", "3", "--fail-with-body", "--max-time", "25", "-A", "CyberLab-AI-Miner-CI/1.0", url])
            .output()
            .map_err(|e| format!("curl: {e}"))?;
        let body = String::from_utf8_lossy(&out.stdout).to_string();
        self.bodies.borrow_mut().insert(url.to_string(), body.clone());
        if out.status.success() {
            Ok(body)
        } else {
            Err(format!("HTTP error: {}", String::from_utf8_lossy(&out.stderr).trim()))
        }
    }
}

fn one_line(s: &str, max: usize) -> String {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    flat.chars().take(max).collect()
}

#[test]
#[ignore = "needs the internet"]
fn live_sources() {
    let curl = Curl { bodies: RefCell::new(BTreeMap::new()) };
    let coins = [CoinId::Xmr, CoinId::Btc, CoinId::Ltc, CoinId::Rvn, CoinId::Etc, CoinId::Erg];
    let report = fetch_market(&curl, &coins, "USD", mining_core::now_unix());

    for s in &report.snapshots {
        println!(
            "::notice title=live {}::hashrate {:.4e} H/s, reward {}, block time {} s, price {} USD ({})",
            s.coin, s.network_hashrate, s.block_reward, s.block_time_secs, s.price, s.source
        );
    }
    for e in &report.errors {
        println!("::warning title=live {}::{}", e.coin, one_line(&e.message, 300));
    }
    // On any failure, show the start of every reply so the parser can be fixed.
    if !report.errors.is_empty() {
        for (url, body) in curl.bodies.borrow().iter() {
            if !url.contains("coingecko") {
                println!("::warning title=reply {}::{}", one_line(url, 120), one_line(body, 400));
            }
        }
    }
    let failed: Vec<String> = report.errors.iter().map(|e| e.coin.to_string()).collect();
    assert!(failed.is_empty(), "live data failed for {failed:?}");
}
