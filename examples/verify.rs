use linkshare::{
    config::{Access, Profile},
    dial,
    relay::Relay,
};
#[tokio::main]
async fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let mut p = Profile::local();
    p.kind = args[1].clone();
    p.port = args[2].parse().unwrap();
    p.udp = args[4].clone();
    if args[3] == "1" {
        p.user = "alice".into();
        p.password = "session".into();
    }
    if p.kind == "auto" {
        p = dial::prepare(p).await.unwrap();
    }
    let r = Relay::open(
        std::net::Ipv4Addr::LOCALHOST,
        0,
        p,
        Access::internal(),
        false,
    )
    .await
    .unwrap();
    println!("OK {}", r.port);
    let mut stop = String::new();
    std::io::stdin().read_line(&mut stop).unwrap();
}
