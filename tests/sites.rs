use linkshare::app::App;
use serde_json::{Value, json};

fn by_host<'a>(s: &'a Value, prefix: &str) -> &'a Value {
    s["sites"]["list"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["url"].as_str().unwrap().starts_with(prefix))
        .unwrap()
}
#[tokio::test]
async fn legacy_settings_gain_presets_and_keep_their_values() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("state");
    let legacy = json!({"settings":{"active":"direct","mode":"mixed","ip":"","count":4,"port":19201,"pins":"","theme":"dark","pad":true,"pinned":true},"profiles":[]});
    linkshare::platform::store(&path, &serde_json::to_vec(&legacy).unwrap()).unwrap();
    let mut a = App::load(path);
    let boot = a.handle("boot", Value::Null).await.unwrap();
    assert_eq!(boot["settings"]["port"], 19201);
    assert_eq!(boot["settings"]["pinned"], true);
    assert_eq!(boot["sites"]["active"], "https://www.apple.com/");
    let eshop = by_host(&boot, "https://ec.nintendo.com/HK/zh/titles/");
    assert_eq!(eshop["group"], "game");
    assert!(eshop["name"].as_str().unwrap().contains("eShop"));
    assert!(a.handle("siteRemove", eshop["url"].clone()).await.is_err());
    assert!(
        a.handle(
            "siteSave",
            json!({"prior":eshop["url"],"url":"example.org"})
        )
        .await
        .is_err()
    );
    for domain in [
        "https://store-jp.nintendo.com/",
        "https://store.steampowered.com/",
        "https://accounts.nintendo.com/",
        "https://steamcommunity.com/login/home/",
    ] {
        assert!(a.diagnostic(&json!(domain)).is_ok());
    }
    assert!(a.diagnostic(&json!("https://unlisted.example/")).is_err());
}

#[tokio::test]
async fn saved_targets_follow_selection_across_restart_edit_and_delete() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("state");
    let mut a = App::load(path.clone());
    let s = a
        .handle(
            "siteSave",
            json!({"name":"  游戏官网  ","url":"  WWW.Rust-Lang.org:443/learn  "}),
        )
        .await
        .unwrap();
    let url = json!("https://www.rust-lang.org/learn");
    assert_eq!(s["sites"]["active"], url);
    let first = by_host(&s, url.as_str().unwrap());
    assert_eq!(first["name"], "游戏官网");
    assert_eq!(first["group"], "custom");
    assert!(
        a.handle("siteSave", json!({"url":"https://www.rust-lang.org/learn"}))
            .await
            .is_err()
    );
    assert!(
        a.handle("siteSave", json!({"url":"WWW.APPLE.COM"}))
            .await
            .is_err()
    );
    a.handle("siteSave", json!({"url":"www.rust-lang.org/other"}))
        .await
        .unwrap();
    a.handle("siteSelect", url.clone()).await.unwrap();
    let mut b = App::load(path.clone());
    let saved = b.handle("boot", Value::Null).await.unwrap();
    assert_eq!(saved["sites"]["active"], url);
    assert_eq!(
        saved["sites"]["list"].as_array().unwrap().len(),
        s["sites"]["list"].as_array().unwrap().len() + 1
    );
    let updated = b
        .handle(
            "siteSave",
            json!({"prior":url,"url":"https://www.rust-lang.org/tools"}),
        )
        .await
        .unwrap();
    assert_eq!(
        updated["sites"]["active"],
        "https://www.rust-lang.org/tools"
    );
    assert!(b.diagnostic(&url).is_err());
    let active = updated["sites"]["active"].clone();
    assert!(b.handle("siteSelect", url.clone()).await.is_err());
    b.handle("siteRemove", active.clone()).await.unwrap();
    let mut c = App::load(path);
    let s = c.handle("boot", Value::Null).await.unwrap();
    assert_eq!(s["sites"]["active"], "https://www.apple.com/");
    assert!(c.diagnostic(&active).is_err());
    assert_eq!(
        by_host(&s, "https://www.rust-lang.org/other")["name"],
        "www.rust-lang.org"
    );
}

#[tokio::test]
async fn reject_invalid_and_private_addresses_before_saving_or_connecting() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("state");
    let mut a = App::load(path.clone());
    for url in [
        "",
        "http://example.org",
        "https://user:pwd@example.org",
        "https://localhost/",
        "https://router.lan/",
        "192.168.2.3",
        "[::1]",
        "https://127.1",
        "https://0x7f000001/",
        "https://www.apple.com:4444/",
        "mailto:name@example.org",
        "https://foo.test/a?token=test",
        "a.test#private",
        "file:///etc/hosts",
        "example.com/\r\nHost: target.net",
        "https://a.b\\foo",
        "https:///example.net",
    ] {
        assert!(
            a.handle("siteSave", json!({"url":url})).await.is_err(),
            "{url}"
        );
    }
    assert!(
        a.handle(
            "siteSave",
            json!({"name":"a".repeat(100),"url":"example.net"})
        )
        .await
        .is_err()
    );
    assert!(!path.exists());
    let snap = a
        .handle("siteSave", json!({"url":"https://例子.中国/测试"}))
        .await
        .unwrap();
    assert_eq!(
        snap["sites"]["active"],
        "https://xn--fsqu00a.xn--fiqs8s/%E6%B5%8B%E8%AF%95"
    );
}

#[tokio::test]
#[ignore = "uses the chosen real proxy to test eShop and a custom HTTPS path"]
async fn real_nintendo_and_custom_site() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::load(dir.path().join("state"));
    let snap = app.handle("boot", Value::Null).await.unwrap();
    let eshop = by_host(&snap, "https://ec.nintendo.com/");
    app.handle("siteSelect", eshop["url"].clone())
        .await
        .unwrap();
    let result = app.handle("check", Value::Null).await.unwrap();
    println!("{result}");
    assert_eq!(result["site"], "ec.nintendo.com");
    assert_eq!(result["path"], "/HK/zh/titles/70010000009373");
    assert!(result["web"].is_number() && result["dns"].is_number());
    app.handle(
        "siteSave",
        json!({"url":"www.nintendo.com/us/store/games/","name":"美区游戏"}),
    )
    .await
    .unwrap();
    let result = app.handle("check", Value::Null).await.unwrap();
    println!("{result}");
    assert_eq!(result["site"], "www.nintendo.com");
    assert_eq!(result["path"], "/us/store/games/");
    assert!(result["web"].is_number() && result["dns"].is_number());
}
