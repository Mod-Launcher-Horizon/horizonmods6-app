//! What to tell the person while the launcher runs without its window: the unread alerts they have not been told about yet.

use serde_json::Value;

use super::Backend;

const KEY: &str = "news.told";
/// The server sends at most 150 at once; a few older ones are remembered so nothing is told twice.
const REMEMBERED: usize = 400;
const SHOWN: usize = 3;

/// (title, text) of the system notifications to show for one answer of `me/notifications`, and the ids now told.
fn fresh(answer: &Value, told: &[String], quiet: bool) -> (Vec<(String, String)>, Vec<String>) {
    let unread = |list: &str| answer.get(list).and_then(Value::as_array).into_iter().flatten().filter(|n| n.get("read").and_then(Value::as_bool) == Some(false)).cloned().collect::<Vec<_>>();
    let mut ids = Vec::new();
    let mut news = Vec::new();
    for (list, release) in [("notices", false), ("items", true)] {
        for n in unread(list) {
            let Some(id) = n.get("id").and_then(Value::as_str) else { continue };
            if told.iter().any(|t| t == id) {
                continue;
            }
            ids.push(id.to_owned());
            let text = |key: &str| n.get(key).and_then(Value::as_str).unwrap_or_default().chars().take(160).collect::<String>();
            news.push(if release { (format!("New release: {}", text("title")), format!("{} {} by {}", text("title"), text("rev"), text("creator"))) } else { (text("title"), text("body")) });
        }
    }
    // streamer mode: nothing that names a mod or a person appears on the screen
    if !news.is_empty() && (quiet || news.len() > SHOWN) {
        let many = if news.len() == 1 { "There is something new".to_owned() } else { format!("{} new things", news.len()) };
        news = vec![("HorizonMods".to_owned(), format!("{many}. Open the launcher to read."))];
    }
    (news, ids)
}

impl Backend {
    /// What to show now. Empty when signed out, offline, or the server does not answer.
    pub(crate) fn background_news(&self) -> Vec<(String, String)> {
        let Ok(answer) = self.catalog_notes() else { return Vec::new() };
        let mut told: Vec<String> = self.kv_json(KEY).unwrap_or_default();
        let (news, ids) = fresh(&answer, &told, self.stored_settings().streamer_mode);
        if !ids.is_empty() {
            told.extend(ids);
            told.drain(..told.len().saturating_sub(REMEMBERED));
            let _ = self.set_kv_json(KEY, &told);
        }
        news
    }
}

#[cfg(test)]
mod tests {
    use super::fresh;
    use serde_json::json;

    #[test]
    fn each_unread_alert_is_told_once_and_a_pile_or_a_stream_says_no_names() {
        let answer = json!({ "items": [{ "id": "r1", "title": "Rain", "rev": "1.1.0", "creator": "ann", "read": false }, { "id": "r0", "title": "Old", "read": true }],
            "notices": [{ "id": "n1", "title": "Ann replied", "body": "thanks", "read": false }] });
        let (news, ids) = fresh(&answer, &[], false);
        assert_eq!(news, [("Ann replied".into(), "thanks".into()), ("New release: Rain".into(), "Rain 1.1.0 by ann".into())]);
        assert_eq!(ids, ["n1", "r1"]);
        assert_eq!(fresh(&answer, &ids, false).0, []);
        assert_eq!(fresh(&answer, &[], true).0, [("HorizonMods".into(), "2 new things. Open the launcher to read.".into())]);
    }
}
