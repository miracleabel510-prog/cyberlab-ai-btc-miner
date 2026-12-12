//! ASIC management (Phase 2).
//!
//! ASICs run their own firmware and connect to their pools themselves:
//! this app does not mine on them, it monitors them and, where the
//! firmware allows, switches their pools. It speaks the cgminer RPC API
//! (default port 4028), which cgminer and most cgminer-derived ASIC
//! firmware expose.
//!
//! * [`json`]: forgiving JSON reader for firmware quirks.
//! * [`api`]: one-request-per-connection client, NUL-terminated replies,
//!   read-only queries plus privileged pool actions.
//! * [`status`]: normalised status (hashrate in H/s, shares, errors,
//!   temperatures, fans, pools).
//! * [`network`]: local-network-only addressing and the opt-in /24 scan.

pub mod api;
pub use json_lite as json;
pub mod network;
pub mod status;

pub use api::{ApiError, PoolAction, DEFAULT_PORT};
pub use network::{parse_subnet, resolve_local, scan, Found};
pub use status::{read_status, AsicPool, AsicStatus, DeviceReading};

#[cfg(test)]
mod tests {
    //! End-to-end tests against a simulated miner on 127.0.0.1. The
    //! replies are synthetic, modelled on cgminer's API-README and on
    //! quirks seen in ASIC firmware (numbers as strings, `}{` in stats).

    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, SocketAddr, TcpListener};
    use std::time::Duration;

    const T: Duration = Duration::from_secs(2);

    fn fake_miner(replies: HashMap<&'static str, String>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut buf = [0u8; 512];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let cmd = req
                    .split("\"command\":\"")
                    .nth(1)
                    .and_then(|r| r.split('"').next())
                    .unwrap_or("")
                    .to_string();
                let body = replies.get(cmd.as_str()).cloned().unwrap_or_else(|| {
                    r#"{"STATUS":[{"STATUS":"E","Code":14,"Msg":"Invalid command"}],"id":1}"#.to_string()
                });
                let _ = s.write_all(body.as_bytes());
                let _ = s.write_all(&[0]);
            }
        });
        addr
    }

    fn cgminer_replies() -> HashMap<&'static str, String> {
        let mut m = HashMap::new();
        m.insert("summary", r#"{"STATUS":[{"STATUS":"S","When":1700000000,"Code":11,"Msg":"Summary","Description":"cgminer 4.11.1"}],"SUMMARY":[{"Elapsed":3600,"MHS av":14000000.00,"MHS 5s":14100000.50,"MHS 1m":14050000.00,"Accepted":980,"Rejected":3,"Hardware Errors":12,"Best Share":3456789}],"id":1}"#.to_string());
        m.insert("version", r#"{"STATUS":[{"STATUS":"S","Msg":"CGMiner versions"}],"VERSION":[{"CGMiner":"4.11.1","API":"3.7"}],"id":1}"#.to_string());
        m.insert("pools", r#"{"STATUS":[{"STATUS":"S","Msg":"2 Pool(s)"}],"POOLS":[{"POOL":1,"URL":"stratum+tcp://backup.example:3333","Status":"Alive","Priority":1,"User":"me.rig","Accepted":0,"Rejected":0,"Stratum Active":false},{"POOL":0,"URL":"stratum+tcp://main.example:3333","Status":"Alive","Priority":0,"User":"me.rig","Accepted":980,"Rejected":3,"Stratum Active":true}],"id":1}"#.to_string());
        m.insert("devs", r#"{"STATUS":[{"STATUS":"S","Msg":"1 ASC(s)"}],"DEVS":[{"ASC":0,"Name":"AVA","Temperature":71.5}],"id":1}"#.to_string());
        m
    }

    fn firmware_replies() -> HashMap<&'static str, String> {
        let mut m = HashMap::new();
        m.insert("summary", r#"{"STATUS":[{"STATUS":"S","Msg":"Summary","Description":"cgminer 1.0.0"}],"SUMMARY":[{"Elapsed":7200,"GHS 5s":"13,512.43","GHS av":13498.12,"Accepted":5120,"Rejected":7,"Hardware Errors":41}],"id":1}"#.to_string());
        m.insert("version", r#"{"STATUS":[{"STATUS":"S","Msg":"BMMiner versions"}],"VERSION":[{"BMMiner":"2.0.0","API":"3.1","Type":"Antminer S9"}],"id":1}"#.to_string());
        m.insert("stats", "{\"STATUS\":[{\"STATUS\":\"S\",\"Msg\":\"CGMiner stats\"}],\"STATS\":[{\"BMMiner\":\"2.0.0\",\"Type\":\"Antminer S9\"}{\"STATS\":0,\"fan_num\":2,\"fan3\":5880,\"fan6\":6120,\"temp_num\":3,\"temp6\":62,\"temp2_6\":78,\"temp2_7\":81,\"temp_max\":81}],\"id\":1}".to_string());
        m.insert("switchpool", r#"{"STATUS":[{"STATUS":"E","Code":45,"Msg":"Access denied to 'switchpool' command"}],"id":1}"#.to_string());
        m
    }

    #[test]
    fn reads_a_cgminer_status() {
        let addr = fake_miner(cgminer_replies());
        let s = read_status(addr, T).unwrap();
        assert_eq!(s.miner.as_deref(), Some("cgminer 4.11.1"));
        assert_eq!(s.hashrate_now, Some(14100000.50e6));
        assert_eq!(s.hashrate_avg, Some(14e12));
        assert_eq!((s.accepted, s.rejected, s.hardware_errors), (Some(980), Some(3), Some(12)));
        assert_eq!(s.elapsed_secs, Some(3600));
        assert_eq!(s.pools.len(), 2);
        assert_eq!(s.pools[0].url, "stratum+tcp://main.example:3333");
        assert!(s.pools[0].active);
        assert_eq!(s.max_temp_c, Some(71.5));
        // `stats` is unsupported by this fake: reported, not fatal.
        assert_eq!(s.warnings.len(), 1);
    }

    #[test]
    fn reads_firmware_with_quirks() {
        let addr = fake_miner(firmware_replies());
        let s = read_status(addr, T).unwrap();
        assert_eq!(s.miner.as_deref(), Some("Antminer S9"));
        assert_eq!(s.hashrate_now, Some(13512.43e9));
        assert_eq!(s.hashrate_avg, Some(13498.12e9));
        assert_eq!(s.max_temp_c, Some(81.0));
        assert_eq!(s.fans_rpm, vec![5880, 6120]);
        assert_eq!(s.accepted, Some(5120));
    }

    #[test]
    fn privileged_actions_report_access_denied() {
        let addr = fake_miner(firmware_replies());
        let e = api::pool_action(addr, PoolAction::SwitchTo(1), T).unwrap_err();
        assert!(matches!(e, ApiError::AccessDenied(_)));
        assert!(e.to_string().contains("web page"));
    }

    #[test]
    fn unreachable_miner_is_an_error() {
        let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        // Listener dropped: nothing listens on that port now.
        assert!(matches!(read_status(free, Duration::from_millis(300)), Err(ApiError::Unreachable(_))));
    }

    #[test]
    fn scan_finds_only_the_miner() {
        let addr = fake_miner(firmware_replies());
        let base = parse_subnet("127.0.0.x", true).unwrap();
        let found = scan(base, addr.port(), Duration::from_millis(300), 32);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].ip, Ipv4Addr::LOCALHOST);
        assert_eq!(found[0].miner.as_deref(), Some("Antminer S9"));
    }

    #[test]
    fn only_local_networks() {
        assert_eq!(parse_subnet("192.168.1.0/24", false).unwrap(), Ipv4Addr::new(192, 168, 1, 0));
        assert_eq!(parse_subnet("10.0.5", false).unwrap(), Ipv4Addr::new(10, 0, 5, 0));
        assert!(parse_subnet("8.8.8.x", false).is_err());
        assert!(parse_subnet("127.0.0.x", false).is_err());
        assert!(parse_subnet("192.168.1.0/16", false).is_err());
        assert!(parse_subnet("not a net", false).is_err());
        assert_eq!(parse_subnet("192.168.1.37", false).unwrap(), Ipv4Addr::new(192, 168, 1, 0));

        assert!(resolve_local("192.168.1.50", 4028, false).is_ok());
        assert!(resolve_local("8.8.8.8", 4028, false).is_err());
        assert!(resolve_local("127.0.0.1", 4028, false).is_err());
        assert!(resolve_local("127.0.0.1", 4028, true).is_ok());
        assert!(resolve_local("192.168.1.50:80", 4028, false).is_err());
    }
}
