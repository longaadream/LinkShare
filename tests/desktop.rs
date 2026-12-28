use linkshare::app::App;
use serde_json::json;

#[tokio::test]
async fn compact_default_pin_persists_and_does_not_change_routing() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("profile.dat");
    let mut a = App::load(file.clone());
    let boot = a.handle("boot", json!(null)).await.unwrap();
    assert_eq!(boot["settings"]["pinned"], false);
    assert_eq!(boot["platform"], std::env::consts::OS);
    let s = a.handle("pin", json!(true)).await.unwrap();
    assert_eq!(s["settings"]["pinned"], true);
    assert_eq!(s["plan"], boot["plan"]);
    assert_eq!(s["settings"]["active"], boot["settings"]["active"]);
    let mut b = App::load(file);
    assert_eq!(
        b.handle("boot", json!(null)).await.unwrap()["settings"]["pinned"],
        true
    );
    assert_eq!(
        b.handle("pin", json!(false)).await.unwrap()["settings"]["pinned"],
        false
    );
}

#[cfg(windows)]
#[tokio::test]
async fn version_2_profiles_remain_readable() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("profile.dat");
    let legacy = json!({"settings":{"active":"direct","mode":"mixed","ip":"","count":4,"port":18690,"pins":"","theme":"dark","pad":true},"profiles":[]});
    linkshare::windows::store(&path, &serde_json::to_vec(&legacy).unwrap()).unwrap();
    let mut app = App::load(path);
    let snap = app.handle("boot", json!(null)).await.unwrap();
    assert_eq!(snap["settings"]["active"], "direct");
    assert_eq!(snap["settings"]["theme"], "dark");
    assert_eq!(snap["settings"]["count"], 4);
    assert_eq!(snap["settings"]["pinned"], false);
}

#[cfg(unix)]
#[tokio::test]
async fn non_windows_authenticated_profiles_stay_in_memory() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("profile.dat");
    let mut a = App::load(file.clone());
    let profile = json!({"name":"private","kind":"socks5","host":"127.0.0.1","port":1080,"user":"unique-account","password":"per-session-secret","udp":"follow"});
    let result = a.handle("profile", profile).await.unwrap();
    assert_eq!(result["profiles"][2]["hasPassword"], true);
    a.handle("pin", json!(true)).await.unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("per-session-secret") && !text.contains("unique-account"));
    let mut b = App::load(file);
    let state = b.handle("boot", json!(null)).await.unwrap();
    assert_eq!(state["settings"]["active"], "auto");
    assert_eq!(state["profiles"].as_array().unwrap().len(), 2);
    assert_eq!(state["settings"]["pinned"], true);
}
