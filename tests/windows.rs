#![cfg(windows)]
use linkshare::{config::Plan, windows};
#[test]
fn sealed_profile_roundtrip() {
    let plain = b"temporary-test-secret";
    let cipher = windows::seal(plain, true).unwrap();
    assert!(!cipher.windows(plain.len()).any(|b| b == plain));
    assert_eq!(windows::seal(&cipher, false).unwrap(), plain);
}
#[test]
#[ignore = "requires a private adapter and Npcap"]
fn real_adapter_and_standard_profile() {
    let nets = windows::adapters();
    assert!(!nets.is_empty());
    let first = &nets[0];
    assert!(first.ip.is_private() && first.prefix >= 8 && first.prefix <= 30);
    assert!(first.id.contains('{') && first.id.contains('}'));
    println!("Preferred {} {}/{}", first.name, first.ip, first.prefix);
    assert!(windows::auto().validate().is_ok());
    assert!(windows::has_driver());
}
#[test]
#[ignore = "briefly starts a gateway on a non-overlapping test network"]
fn gateway_lifetime_and_multi_address() {
    let networks = windows::adapters();
    let n = &networks[0];
    let mut spans: Vec<_> = networks.iter().map(|a| (a.ip, a.prefix)).collect();
    spans.push(("172.29.0.1".parse().unwrap(), 16));
    let plan = Plan::choose(&spans, 4).unwrap();
    let dummy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut g = windows::Gateway::open(n, &plan, dummy.local_addr().unwrap().port()).unwrap();
    assert!(g.alive());
    assert!(windows::other_gateway());
    println!("{} {}", n.name, plan.source());
    drop(g);
}
