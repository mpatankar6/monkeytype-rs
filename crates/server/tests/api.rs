//! End-to-end checks of the API: sign up, save results, personal bests,
//! config sync.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use server::{api_router, db::Db, AppState};
use tower::ServiceExt;

struct Client {
    app: axum::Router,
    state: Arc<AppState>,
    token: Option<String>,
}

impl Client {
    fn new() -> Self {
        Self::with_state(Arc::new(AppState::new(Db::open_in_memory().unwrap())))
    }

    fn with_state(state: Arc<AppState>) -> Self {
        Self { app: api_router(state.clone()), state, token: None }
    }

    /// Another client on the same server.
    fn other(&self) -> Self {
        Self::with_state(self.state.clone())
    }

    async fn sign_up(&mut self, name: &str) -> String {
        let (s, body) =
            self.call("POST", "/auth/signup", Some(json!({"name": name, "email": format!("{name}@example.com"), "password": "Banana12!"}))).await;
        assert_eq!(s, 200, "{body}");
        self.token = body["data"]["token"].as_str().map(String::from);
        body["data"]["uid"].as_str().unwrap().to_string()
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(path).header("content-type", "application/json");
        if let Some(t) = &self.token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let req = req.body(body.map(|b| Body::from(b.to_string())).unwrap_or_else(Body::empty)).unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }
}

fn result(uid: &str, wpm: f64) -> Value {
    let mut r = json!({
        "wpm": wpm, "rawWpm": wpm + 2.0, "charStats": [100, 2, 0, 1], "charTotal": 103, "acc": 98.06,
        "language": "english", "testDuration": 15.01, "lastKeyToEnd": 12.5, "startToFirstKey": 0,
        "afkDuration": 0, "tags": [], "punctuation": false, "numbers": false, "lazyMode": false,
        "timestamp": 1_700_000_000_000i64, "mode": "time", "mode2": "15", "bailedOut": false, "funbox": [],
        "difficulty": "normal", "blindMode": false, "stopOnLetter": false, "restartCount": 1,
        "incompleteTests": [{"acc": 90, "seconds": 3.5}], "incompleteTestSeconds": 3.5,
        "consistency": 80.12, "wpmConsistency": 90.5, "keyConsistency": 50.25,
        "chartData": {"wpm": [80, 81.5], "burst": [90, 70], "err": [0, 1]},
        "keySpacing": [120.5, 99.25], "keyDuration": [80, 81.75], "keyOverlap": 12.5, "uid": uid,
    });
    let hash = engine::object_hash::object_hash(&r);
    r["hash"] = json!(hash);
    r
}

#[tokio::test]
async fn accounts_results_and_configs() {
    let mut c = Client::new();

    // sign up: validation, then success
    let (s, body) = c.call("POST", "/auth/signup", Some(json!({"name": "monkey", "email": "m@example.com", "password": "weak"}))).await;
    assert_eq!(s, 422, "{body}");
    let (s, body) = c.call("POST", "/auth/signup", Some(json!({"name": "monkey", "email": "m@example.com", "password": "Banana12!"}))).await;
    assert_eq!(s, 200, "{body}");
    let (s, _) = c.call("POST", "/auth/signup", Some(json!({"name": "Monkey", "email": "x@example.com", "password": "Banana12!"}))).await;
    assert_eq!(s, 409, "names are case-insensitive");
    let (s, body) = c.call("GET", "/users/checkName/MONKEY", None).await;
    assert_eq!((s.as_u16(), body["data"]["available"].as_bool()), (200, Some(false)));

    // sign in
    let (s, _) = c.call("POST", "/auth/signin", Some(json!({"email": "m@example.com", "password": "Wrong123!"}))).await;
    assert_eq!(s, 401);
    let (s, body) = c.call("POST", "/auth/signin", Some(json!({"email": "M@example.com", "password": "Banana12!"}))).await;
    assert_eq!(s, 200, "{body}");
    c.token = body["data"]["token"].as_str().map(String::from);
    let uid = body["data"]["uid"].as_str().unwrap().to_string();

    let (s, user) = c.call("GET", "/users", None).await;
    assert_eq!(s, 200);
    assert_eq!(user["data"]["name"], "monkey");
    assert!(user["data"].get("password_hash").is_none());

    // results: a bad hash, then a PB, then a slower one
    let mut bad = result(&uid, 100.0);
    bad["wpm"] = json!(101.0);
    let (s, body) = c.call("POST", "/results", Some(json!({"result": bad}))).await;
    assert_eq!(s, 461, "{body}");

    let (s, body) = c.call("POST", "/results", Some(json!({"result": result(&uid, 100.0)}))).await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(body["data"]["isPb"], true);
    assert_eq!(body["data"]["streak"], 1);
    // first result: incomplete tests are not credited, base 30 * acc modifier
    assert!(body["data"]["xp"].as_f64().unwrap() > 0.0);
    let id = body["data"]["insertedId"].as_str().unwrap().to_string();

    let (s, body) = c.call("POST", "/results", Some(json!({"result": result(&uid, 100.0)}))).await;
    assert_eq!(s, 462, "too soon after the last result: {body}");

    let (s, list) = c.call("GET", "/results", None).await;
    assert_eq!(s, 200);
    let list = list["data"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["_id"], id.as_str());
    assert!(list[0].get("chartData").is_none(), "minified");
    assert!(list[0].get("language").is_none(), "defaults are omitted");
    assert_eq!(list[0]["isPb"], true);

    let (s, last) = c.call("GET", "/results/last", None).await;
    assert_eq!((s.as_u16(), last["data"]["_id"].as_str()), (200, Some(id.as_str())));
    assert_eq!(last["data"]["keySpacingStats"]["average"], 109.88);

    let (_, pbs) = c.call("GET", "/users/personalBests?mode=time&mode2=15", None).await;
    assert_eq!(pbs["data"][0]["wpm"], 100);

    let (_, user) = c.call("GET", "/users", None).await;
    let u = &user["data"];
    assert_eq!((u["completedTests"].as_i64(), u["startedTests"].as_i64()), (Some(1), Some(2)));
    assert_eq!(u["personalBests"]["time"]["15"][0]["wpm"], 100);
    assert!(u["testActivity"]["testsByDays"].as_array().is_some_and(|d| d.len() >= 372));

    // configs merge
    let (s, cfg) = c.call("GET", "/configs", None).await;
    assert_eq!((s.as_u16(), cfg["data"].is_null()), (200, true));
    c.call("PATCH", "/configs", Some(json!({"theme": "dots", "mode": "words"}))).await;
    c.call("PATCH", "/configs", Some(json!({"mode": "time"}))).await;
    let (_, cfg) = c.call("GET", "/configs", None).await;
    assert_eq!(cfg["data"], json!({"theme": "dots", "mode": "time"}));

    // sign out ends the session
    let (s, _) = c.call("POST", "/auth/signout", None).await;
    assert_eq!(s, 200);
    let (s, _) = c.call("GET", "/users", None).await;
    assert_eq!(s, 401);
}

#[tokio::test]
async fn short_tests_are_rejected() {
    let mut c = Client::new();
    let (_, body) = c.call("POST", "/auth/signup", Some(json!({"name": "m2", "email": "m2@example.com", "password": "Banana12!"}))).await;
    c.token = body["data"]["token"].as_str().map(String::from);
    let uid = body["data"]["uid"].as_str().unwrap().to_string();
    let mut r = result(&uid, 90.0);
    r["mode"] = json!("words");
    r["mode2"] = json!("5");
    r.as_object_mut().unwrap().remove("hash");
    r["hash"] = json!(engine::object_hash::object_hash(&r));
    let (s, body) = c.call("POST", "/results", Some(json!({"result": r}))).await;
    assert_eq!(s, 460, "{body}");
}

#[tokio::test]
async fn tags_and_presets() {
    let mut c = Client::new();
    let uid = c.sign_up("tagger").await;

    let (s, _) = c.call("POST", "/users/tags", Some(json!({"tagName": "-bad"}))).await;
    assert_eq!(s, 422);
    let (s, body) = c.call("POST", "/users/tags", Some(json!({"tagName": "home_kb"}))).await;
    assert_eq!(s, 200, "{body}");
    let tag_id = body["data"]["_id"].as_str().unwrap().to_string();
    let (s, _) = c.call("PATCH", "/users/tags", Some(json!({"tagId": tag_id, "newName": "work-kb"}))).await;
    assert_eq!(s, 200);
    let (_, tags) = c.call("GET", "/users/tags", None).await;
    assert_eq!(tags["data"][0]["name"], "work-kb");

    // a tagged result is a tag PB
    let mut r = result(&uid, 100.0);
    r["tags"] = json!([tag_id]);
    r.as_object_mut().unwrap().remove("hash");
    r["hash"] = json!(engine::object_hash::object_hash(&r));
    let (s, body) = c.call("POST", "/results", Some(json!({"result": r}))).await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(body["data"]["tagPbs"], json!([tag_id]));
    let result_id = body["data"]["insertedId"].as_str().unwrap().to_string();

    // clearing the tag PB, then re-tagging the result makes it a PB again
    c.call("DELETE", &format!("/users/tags/{tag_id}/personalBest"), None).await;
    let (s, body) = c.call("PATCH", "/results/tags", Some(json!({"tagIds": [tag_id], "resultId": result_id}))).await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(body["data"]["tagPbs"], json!([tag_id]));
    let (s, _) = c.call("PATCH", "/results/tags", Some(json!({"tagIds": ["nope"], "resultId": result_id}))).await;
    assert_eq!(s, 422);

    let (s, _) = c.call("DELETE", &format!("/users/tags/{tag_id}"), None).await;
    assert_eq!(s, 200);
    let (s, _) = c.call("DELETE", &format!("/users/tags/{tag_id}"), None).await;
    assert_eq!(s, 404);

    // presets
    let (s, body) = c.call("POST", "/presets", Some(json!({"name": "fast", "config": {"mode": "time", "time": 15}}))).await;
    assert_eq!(s, 200, "{body}");
    let preset_id = body["data"]["presetId"].as_str().unwrap().to_string();
    let (s, _) = c
        .call("PATCH", "/presets", Some(json!({"_id": preset_id, "name": "faster", "config": {}, "settingGroups": ["test", "test"]})))
        .await;
    assert_eq!(s, 422, "duplicate setting groups");
    c.call("PATCH", "/presets", Some(json!({"_id": preset_id, "name": "faster", "config": {}}))).await;
    let (_, presets) = c.call("GET", "/presets", None).await;
    assert_eq!(presets["data"], json!([{"_id": preset_id, "name": "faster", "config": {"mode": "time", "time": 15}}]));
    let (s, _) = c.call("DELETE", &format!("/presets/{preset_id}"), None).await;
    assert_eq!(s, 200);
    let (_, presets) = c.call("GET", "/presets", None).await;
    assert_eq!(presets["data"], json!([]));
}

#[tokio::test]
async fn profiles_and_leaderboards() {
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["leaderboards"]["minTimeTyping"] = json!(0);
    let mut a = Client::with_state(Arc::new(state));
    let uid_a = a.sign_up("alpha").await;
    let mut b = a.other();
    let uid_b = b.sign_up("bravo").await;

    let (s, body) = a.call("POST", "/results", Some(json!({"result": result(&uid_a, 100.0)}))).await;
    assert_eq!(s, 200, "{body}");
    // no time typed yet before the first result: not eligible
    assert!(body["data"].get("dailyLeaderboardRank").is_none());
    let (s, body) = b.call("POST", "/results", Some(json!({"result": result(&uid_b, 120.0)}))).await;
    assert_eq!(s, 200, "{body}");

    // all-time: rebuilt by the update job
    server::leaderboards::rebuild_all(&a.state);
    let (s, lb) = a.call("GET", "/leaderboards?language=english&mode=time&mode2=15", None).await;
    assert_eq!(s, 200, "{lb}");
    assert_eq!(lb["data"]["count"], 2);
    assert_eq!(lb["data"]["entries"][0]["name"], "bravo");
    assert_eq!(lb["data"]["entries"][0]["rank"], 1);
    assert_eq!(lb["data"]["entries"][1]["wpm"], 100);
    let (s, _) = a.call("GET", "/leaderboards?language=english&mode=time&mode2=30", None).await;
    assert_eq!(s, 404);
    let (s, _) = a.call("GET", "/leaderboards?language=english&mode=time&mode2=15&pageSize=5", None).await;
    assert_eq!(s, 422);
    let (_, rank) = a.call("GET", "/leaderboards/rank?language=english&mode=time&mode2=15", None).await;
    assert_eq!(rank["data"]["rank"], 2);

    // daily and weekly need a result after the user has typed for a while
    let mut later = result(&uid_a, 110.0);
    later.as_object_mut().unwrap().remove("hash");
    later["restartCount"] = json!(2);
    later["hash"] = json!(engine::object_hash::object_hash(&later));
    // results need spacing: pretend the last one was long ago
    a.state.db.conn().execute("UPDATE results SET timestamp = timestamp - 600000", []).unwrap();
    let (s, body) = a.call("POST", "/results", Some(json!({"result": later}))).await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(body["data"]["dailyLeaderboardRank"], 1);
    assert_eq!(body["data"]["weeklyXpLeaderboardRank"], 1);
    let (_, daily) = b.call("GET", "/leaderboards/daily?language=english&mode=time&mode2=15", None).await;
    assert_eq!(daily["data"]["count"], 1);
    assert_eq!(daily["data"]["entries"][0]["wpm"], 110);
    assert_eq!(daily["data"]["minWpm"], 110);
    let (_, rank) = b.call("GET", "/leaderboards/daily/rank?language=english&mode=time&mode2=15", None).await;
    assert!(rank["data"].is_null());
    let (s, _) = b.call("GET", "/leaderboards/daily?language=english&mode=words&mode2=10", None).await;
    assert_eq!(s, 404);
    let (_, weekly) = b.call("GET", "/leaderboards/xp/weekly", None).await;
    assert_eq!(weekly["data"]["entries"][0]["uid"], uid_a.as_str());
    assert!(weekly["data"]["entries"][0]["totalXp"].as_i64().unwrap() > 0);
    let (s, _) = b.call("GET", "/leaderboards/xp/weekly?friendsOnly=true", None).await;
    assert_eq!(s, 503, "friends lists are not available");

    // profiles
    let (s, _) = a
        .call("PATCH", "/users/profile", Some(json!({"bio": "  hi   there  ", "socialProfiles": {"github": "alpha"}, "showActivityOnPublicProfile": true})))
        .await;
    assert_eq!(s, 200);
    let (s, p) = b.call("GET", "/users/ALPHA/profile", None).await;
    assert_eq!(s, 200, "{p}");
    let p = &p["data"];
    assert_eq!(p["details"]["bio"], "hi  there");
    assert_eq!(p["details"]["socialProfiles"]["github"], "alpha");
    assert_eq!(p["allTimeLbs"]["time"]["15"]["english"], json!({"rank": 2, "count": 2}));
    assert_eq!(p["personalBests"]["time"]["15"][0]["wpm"], 110);
    assert!(p["testActivity"]["testsByDays"].is_array());
    let (s, _) = b.call("GET", &format!("/users/{uid_a}/profile?isUid"), None).await;
    assert_eq!(s, 200);
    let (s, _) = b.call("GET", "/users/nobody/profile", None).await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn account_settings() {
    let mut c = Client::new();
    let uid = c.sign_up("settings").await;
    let mut other = c.other();
    other.sign_up("taken").await;

    // a session older than a minute is not fresh
    let stale = |c: &Client| {
        c.state.db.conn().execute("UPDATE sessions SET created_at = 0 WHERE token = ?1", [c.token.clone().unwrap()]).unwrap();
    };
    stale(&c);
    let (s, body) = c.call("PATCH", "/users/name", Some(json!({"name": "renamed"}))).await;
    assert_eq!(s, 401, "{body}");
    assert_eq!(body["message"], "Unauthorized\nStack: This endpoint requires a fresh token");
    let (s, _) = c.call("POST", "/auth/reauthenticate", Some(json!({"password": "Wrong123!"}))).await;
    assert_eq!(s, 401);
    let (s, _) = c.call("POST", "/auth/reauthenticate", Some(json!({"password": "Banana12!"}))).await;
    assert_eq!(s, 200);

    // name: taken, same, then changed once every 30 days
    let (s, _) = c.call("PATCH", "/users/name", Some(json!({"name": "TAKEN"}))).await;
    assert_eq!(s, 409);
    let (s, _) = c.call("PATCH", "/users/name", Some(json!({"name": "settings"}))).await;
    assert_eq!(s, 400);
    let (s, body) = c.call("PATCH", "/users/name", Some(json!({"name": "renamed"}))).await;
    assert_eq!(s, 200, "{body}");
    let (s, body) = c.call("PATCH", "/users/name", Some(json!({"name": "again"}))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (409, Some("You can change your name once every 30 days")));
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["name"], "renamed");

    // streak hour offset: validated, then only once
    let (s, _) = c.call("POST", "/users/setStreakHourOffset", Some(json!({"hourOffset": 1.25}))).await;
    assert_eq!(s, 422);
    let (s, _) = c.call("POST", "/users/setStreakHourOffset", Some(json!({"hourOffset": -2.5}))).await;
    assert_eq!(s, 200);
    let (s, _) = c.call("POST", "/users/setStreakHourOffset", Some(json!({"hourOffset": 3}))).await;
    assert_eq!(s, 403);
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["streak"]["hourOffset"], -2.5);

    // a PB, then clear PBs and opt out
    let (s, body) = c.call("POST", "/results", Some(json!({"result": result(&uid, 100.0)}))).await;
    assert_eq!(s, 200, "{body}");
    let (s, _) = c.call("DELETE", "/users/personalBests", None).await;
    assert_eq!(s, 200);
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["personalBests"]["time"], json!({}));
    let (s, _) = c.call("POST", "/users/optOutOfLeaderboards", None).await;
    assert_eq!(s, 200);
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["lbOptOut"], true);

    // ape keys: created disabled, enabled, then used on endpoints that take them
    let (s, body) = c.call("POST", "/ape-keys", Some(json!({"name": "my_key", "enabled": false}))).await;
    assert_eq!(s, 200, "{body}");
    let key = body["data"]["apeKey"].as_str().unwrap().to_string();
    let key_id = body["data"]["apeKeyId"].as_str().unwrap().to_string();
    let mut ape = c.other();
    let with_key = |ape: &Client, path: &'static str, key: String| {
        let app = ape.app.clone();
        async move {
            let req = Request::builder().uri(path).header("authorization", format!("ApeKey {key}")).body(Body::empty()).unwrap();
            let res = app.oneshot(req).await.unwrap();
            res.status().as_u16()
        }
    };
    assert_eq!(with_key(&ape, "/results", key.clone()).await, 471, "inactive");
    let (s, _) = c.call("PATCH", &format!("/ape-keys/{key_id}"), Some(json!({"enabled": true}))).await;
    assert_eq!(s, 200);
    assert_eq!(with_key(&ape, "/results", key.clone()).await, 200);
    assert_eq!(with_key(&ape, "/users", key.clone()).await, 401, "getUser does not accept ape keys");
    assert_eq!(with_key(&ape, "/results", "bm9wZQ".into()).await, 400, "no dot");
    let (_, keys) = c.call("GET", "/ape-keys", None).await;
    assert!(keys["data"][&key_id]["lastUsedOn"].as_i64().unwrap() > 0);
    ape.token = None;

    // email and password; a new password ends every session
    let (s, _) = c.call("PATCH", "/users/email", Some(json!({"newEmail": "taken@example.com", "previousEmail": "settings@example.com"}))).await;
    assert_eq!(s, 409);
    let (s, _) = c.call("PATCH", "/users/email", Some(json!({"newEmail": "New@Example.com", "previousEmail": "settings@example.com"}))).await;
    assert_eq!(s, 200);
    let (s, _) = c.call("PATCH", "/users/password", Some(json!({"newPassword": "Coconut34!"}))).await;
    assert_eq!(s, 200);
    let (s, _) = c.call("GET", "/users", None).await;
    assert_eq!(s, 401);
    let (s, body) = c.call("POST", "/auth/signin", Some(json!({"email": "new@example.com", "password": "Coconut34!"}))).await;
    assert_eq!(s, 200, "{body}");
    c.token = body["data"]["token"].as_str().map(String::from);

    // reset keeps the account but drops its data
    let (s, _) = c.call("PATCH", "/users/reset", None).await;
    assert_eq!(s, 200);
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["name"], "renamed");
    assert!(user["data"].get("lbOptOut").is_none());
    let (_, results) = c.call("GET", "/results", None).await;
    assert_eq!(results["data"], json!([]));
    let (_, keys) = c.call("GET", "/ape-keys", None).await;
    assert_eq!(keys["data"], json!({}));

    // revoke all tokens, then delete
    let (s, _) = c.call("POST", "/users/revokeAllTokens", None).await;
    assert_eq!(s, 200);
    let (s, _) = c.call("GET", "/users", None).await;
    assert_eq!(s, 401);
    let (_, body) = c.call("POST", "/auth/signin", Some(json!({"email": "new@example.com", "password": "Coconut34!"}))).await;
    c.token = body["data"]["token"].as_str().map(String::from);
    let (s, _) = c.call("DELETE", "/users", None).await;
    assert_eq!(s, 200);
    let (s, _) = c.call("POST", "/auth/signin", Some(json!({"email": "new@example.com", "password": "Coconut34!"}))).await;
    assert_eq!(s, 401);
}
