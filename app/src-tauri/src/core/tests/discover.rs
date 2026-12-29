//! Reading mod pages from the server.
use super::*;

#[test]
fn older_comments_come_a_page_at_a_time() {
    let e = Env::new();
    let fifty: Vec<Value> = (0..50).map(|i| json!({"id": i.to_string()})).collect();
    e.api.on("comments", Ok(json!({"items": fifty, "next": 2}).to_string()));
    let first = e.b.catalog_comments("ann/one", 1, false).unwrap();
    assert_eq!((first["items"].as_array().unwrap().len(), &first["next"]), (50, &json!(2)));
    e.api.on("comments?page=2", Ok(json!({"items": [{"id": "50"}], "next": null}).to_string()));
    let last = e.b.catalog_comments("ann/one", 2, false).unwrap();
    assert_eq!((last["items"][0]["id"].as_str(), &last["next"]), (Some("50"), &Value::Null));
    assert!(e.b.catalog_comments("ann/one", 0, false).is_err());

    // a server from before `next`: a full page may have more after it
    let e = Env::new();
    e.api.on("comments", Ok(json!({"items": fifty}).to_string()));
    assert_eq!(e.b.catalog_comments("ann/one", 1, false).unwrap()["next"], json!(2));
    let e = Env::new();
    e.api.on("comments", Ok(json!({"items": [{"id": "1"}]}).to_string()));
    assert_eq!(e.b.catalog_comments("ann/one", 1, false).unwrap()["next"], Value::Null);
}
