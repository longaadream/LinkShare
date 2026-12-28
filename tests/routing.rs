use linkshare::config::*;
use std::net::Ipv4Addr;
fn ip(x: &str) -> Ipv4Addr {
    x.parse().unwrap()
}
#[test]
fn preserves_the_original_console_address_and_separates_devices() {
    let plan = Plan::choose(&[], 1).unwrap();
    assert_eq!(plan.source(), "172.29.84.2");
    assert_eq!(plan.router.to_string(), "172.29.84.1");
    assert_eq!(Plan::choose(&[], 2).unwrap().source(), "172.29.84.2/31");
    let many = Plan::choose(&[(ip("172.29.1.8"), 16)], 4).unwrap();
    assert_eq!(many.source(), "172.27.84.4/30");
    assert_eq!(many.devices.len(), 4);
    assert_eq!(many.devices[3], ip("172.27.84.7"));
    assert!(Plan::choose(&[(ip("172.16.0.1"), 12)], 1).is_none());
    assert!(Plan::choose(&[], 9).is_none());
}
#[test]
fn supports_non_game_public_destinations_and_denies_internal_targets() {
    for s in [
        "example.org:8443",
        "cdn.rust-lang.org:443",
        "1.1.1.1:53",
        "9.9.9.9:3074",
        "www.wikipedia.org:80",
        "example.org:25",
        "example.org:65535",
    ] {
        assert!(Target::parse(s, None).is_ok(), "{s}");
    }
    for s in [
        "127.0.0.1:443",
        "localhost:8000",
        "host.local:443",
        "169.254.169.254:80",
        "10.4.56.1:80",
        "192.168.1.1:80",
        "224.0.0.2:53",
        "127.1:80",
        "2130706433:80",
        "example.com:0",
        "test@www.steam.com:443",
        "site.com:65536",
        "host.net\r\nX: 1:80",
        "[::1]:443",
        "0x7f000001:80",
    ] {
        assert!(Target::parse(s, None).is_err(), "{s}");
    }
}
#[test]
fn static_windows_proxy_is_interpreted_correctly() {
    let p =
        system_endpoint("http=127.0.0.1:8888;https=127.0.0.1:8888;socks=localhost:10808").unwrap();
    assert_eq!(p.port, 10808);
    assert_eq!(p.kind, "socks5");
    let p = system_endpoint("127.0.0.1:7890").unwrap();
    assert_eq!(p.kind, "auto");
    let p = system_endpoint("https=https://proxy.example.org:4443").unwrap();
    assert_eq!(p.kind, "https");
    assert!(system_endpoint("nonsense").is_none());
}
#[test]
fn profile_checks_prevent_accidental_credential_leakage() {
    let mut p = Profile::local();
    p.kind = "socks5".into();
    p.user = "demo".into();
    assert!(p.validate().is_err());
    p.password = "one-session".into();
    assert!(p.validate().is_ok());
    let text = p.summary().to_string();
    assert!(!text.contains("one-session"));
    p.host = "http://bad.example/a".into();
    assert!(p.validate().is_err());
    p.kind = "http".into();
    p.host = "proxy.example.net".into();
    assert_eq!(p.udp_mode(), "dns");
    p.udp = "local".into();
    assert_eq!(p.udp_mode(), "local");
}
#[test]
fn peer_limit_and_fixed_list_are_enforced() {
    let own = ip("192.168.50.6");
    let mut a = Access::lan(own, 24, Some(ip("192.168.50.1")), 2, "").unwrap();
    for s in [
        "192.168.50.6",
        "192.168.50.0",
        "192.168.50.255",
        "192.168.50.1",
        "192.168.2.4",
        "10.0.1.2",
    ] {
        assert!(!a.allow(ip(s), true));
    }
    assert!(a.allow(ip("192.168.50.21"), false));
    assert!(a.allow(ip("192.168.50.30"), true));
    assert!(a.allow(ip("192.168.50.31"), true));
    assert!(!a.allow(ip("192.168.50.21"), true));
    let mut b = Access::lan(own, 24, None, 1, "192.168.50.8").unwrap();
    assert!(!b.allow(ip("192.168.50.7"), true));
    assert!(b.allow(ip("192.168.50.8"), true));
    assert!(Access::lan(own, 24, None, 1, "192.168.50.7,192.168.50.11").is_err());
}
