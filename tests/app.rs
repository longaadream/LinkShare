use linkshare::app::App;
use serde_json::json;
#[cfg(windows)]
#[tokio::test]
async fn protected_config_edit_and_restart() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("profiles.dat");
    let mut app = App::load(path.clone());
    let s=app.handle("profile",json!({"name":"Test endpoint","kind":"http","host":"127.0.0.1","port":8100,"user":"me","password":"secret567","udp":"follow"})).await.unwrap();
    assert!(!s.to_string().contains("secret567"));
    let id = s["settings"]["active"].clone();
    assert_ne!(id, "auto");
    assert!(!String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("secret567"));
    let mut app = App::load(path);
    let session = app.handle("boot", json!(null)).await.unwrap();
    assert_eq!(session["settings"]["active"], id);
    assert_eq!(session["profiles"][2]["hasPassword"], true);
    assert!(app.handle("delete", json!("auto")).await.is_err());
    assert_eq!(
        app.handle("delete", id).await.unwrap()["settings"]["active"],
        "auto"
    );
}
#[cfg(windows)]
#[tokio::test]
async fn gateway_conflicts_do_not_disrupt_old_client() {
    if linkshare::windows::other_gateway() {
        let mut app = App::load(tempfile::tempdir().unwrap().path().join("none"));
        let err = app.handle("start", json!(null)).await.unwrap_err();
        assert!(err.to_string().contains("网关"));
        assert!(linkshare::windows::other_gateway());
    }
}
#[tokio::test]
#[ignore = "at most one paired device, momentary LAN binding; needs current system proxy"]
async fn sharing_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::load(dir.path().join("state"));
    let boot = app.handle("boot", json!(null)).await.unwrap();
    let mut s = boot["settings"].clone();
    s["mode"] = json!("mixed");
    s["port"] = json!(18917);
    app.handle("set", s).await.unwrap();
    let started = app.handle("start", json!(null)).await.unwrap();
    assert_eq!(started["runtime"]["on"], true);
    assert!(app.handle("select", json!("direct")).await.is_err());
    let with_site = app
        .handle("siteSave", json!({"url":"https://www.nintendo.com/"}))
        .await
        .unwrap();
    assert_eq!(with_site["runtime"]["on"], true);
    assert_eq!(with_site["settings"], started["settings"]);
    let without = app
        .handle("siteRemove", with_site["sites"]["active"].clone())
        .await
        .unwrap();
    assert_eq!(without["runtime"]["on"], true);
    let stopped = app.handle("stop", json!(null)).await.unwrap();
    assert_eq!(stopped["runtime"]["on"], false);
    let addr = format!("{}:18917", started["settings"]["ip"].as_str().unwrap());
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(std::net::TcpListener::bind(addr).is_ok());
}
#[tokio::test]
#[ignore = "runs HTTPS and UDP checks through the system proxy"]
async fn diagnostic() {
    let mut app = App::load(tempfile::tempdir().unwrap().path().join("none"));
    let d = app.handle("check", json!(null)).await.unwrap();
    assert_eq!(d["site"], "www.apple.com");
    println!("{d}");
    assert!(d["web"].is_number() && d["dns"].is_number());
}
#[tokio::test]
async fn display_option_is_independent_of_address_policy() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::load(dir.path().join("state"));
    let s = app.handle("boot", json!(null)).await.unwrap();
    let updated = app.handle("pad", json!(true)).await.unwrap();
    assert_eq!(updated["settings"]["pad"], true);
    assert_eq!(updated["plan"], s["plan"]);
}
#[tokio::test]
#[ignore = "real Steam login endpoint over the configured proxy"]
async fn steam_login_support() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::load(dir.path().join("state"));
    let d = app
        .handle("check", json!("steamcommunity.com"))
        .await
        .unwrap();
    println!("{d}");
    assert_eq!(d["site"], "steamcommunity.com");
    assert_eq!(d["path"], "/login/home/");
    assert!(d["web"].is_number() && d["dns"].is_number());
}
#[tokio::test]
async fn password_must_not_travel_to_changed_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::load(dir.path().join("state"));
    let mut original = json!({"name":"Private","kind":"https","host":"one.example","port":8080,"user":"me","password":"test123","udp":"follow"});
    let snap = app.handle("profile", original.clone()).await.unwrap();
    original["id"] = snap["settings"]["active"].clone();
    original["password"] = json!("");
    original["host"] = json!("two.example");
    assert!(app.handle("profile", original).await.is_err());
    let s = app.handle("boot", json!(null)).await.unwrap();
    assert_eq!(s["profiles"][2]["host"], "one.example");
}

#[tokio::test]
#[ignore = "verify a real alternate endpoint reports rejection distinctly from transport failure"]
async fn alternate_site_status_is_reported() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = App::load(folder.path().join("config"));
    let d = app.handle("check", json!("example.com")).await.unwrap();
    println!("{d}");
    assert_eq!(d["site"], "example.com");
    assert!(d["dns"].is_number());
    if d["web"].is_null() {
        assert!(
            d["problem"]
                .as_str()
                .unwrap_or_default()
                .contains("站点返回 HTTP")
        );
    } else {
        assert!(d["web"].is_number());
    }
}
