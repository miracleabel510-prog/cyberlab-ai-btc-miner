//! HTTPS client for live market data (Phase 5) and the update check
//! (Phase 7). Requests go only to fixed public addresses written in the
//! code, never to user input.

use std::time::Duration;

pub struct HttpFetcher {
    agent: ureq::Agent,
}

impl HttpFetcher {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(12))
            .user_agent(concat!("CyberLab-AI-BTC-Miner/", env!("CARGO_PKG_VERSION")))
            .build();
        HttpFetcher { agent }
    }
}

impl market_data::Fetcher for HttpFetcher {
    fn get(&self, url: &str) -> Result<String, String> {
        match self.agent.get(url).set("Accept", "application/json").call() {
            Ok(response) => response.into_string().map_err(|e| e.to_string()),
            Err(ureq::Error::Status(429, _)) => {
                Err("the data source is rate-limiting requests; try again in a few minutes".into())
            }
            Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {code}")),
            Err(e) => Err(format!("no connection to the data source ({e})")),
        }
    }
}
