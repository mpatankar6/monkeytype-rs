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
    let (s, _) = a.call("GET", "/public/typingStats", None).await;
    assert_eq!(s, 404, "no tests yet");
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

    // the about page's stats: every saved test, and the rebuilt leaderboard's speeds
    let (s, stats) = b.call("GET", "/public/typingStats", None).await;
    assert_eq!(s, 200, "{stats}");
    // restartCount 1: two started per completed; the same seconds as the users' timeTyping
    assert_eq!(stats["data"], json!({"testsCompleted": 2, "testsStarted": 4, "timeTyping": 30.02}));
    let (s, h) = b.call("GET", "/public/speedHistogram?language=english&mode=time&mode2=15", None).await;
    assert_eq!(s, 200, "{h}");
    assert_eq!(h["data"], json!({"100": 1, "120": 1}));
    let (_, h) = b.call("GET", "/public/speedHistogram?language=english&mode=time&mode2=60", None).await;
    assert_eq!(h["data"], json!({}));
    let (s, _) = b.call("GET", "/public/speedHistogram?language=english&mode=time", None).await;
    assert_eq!(s, 422);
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
    // friends only, without accepted connections: nothing
    let (s, weekly) = b.call("GET", "/leaderboards/xp/weekly?friendsOnly=true", None).await;
    assert_eq!(s, 200, "{weekly}");
    assert_eq!((weekly["data"]["count"].as_i64(), weekly["data"]["entries"].clone()), (Some(0), json!([])));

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

#[tokio::test]
async fn custom_themes() {
    let mut c = Client::new();
    c.sign_up("themer").await;
    let colors = json!(["#111", "#222222", "#333", "#444", "#555", "#666", "#777", "#888", "#999", "#AbCdEf"]);
    let (s, body) = c.call("POST", "/users/customThemes", Some(json!({"name": "bad name", "colors": colors}))).await;
    assert_eq!(s, 422, "{body}");
    let (s, body) = c.call("POST", "/users/customThemes", Some(json!({"name": "mine", "colors": ["#fff"]}))).await;
    assert_eq!(s, 422, "{body}");
    let (s, body) = c.call("POST", "/users/customThemes", Some(json!({"name": "mine", "colors": colors}))).await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(body["data"]["name"], "mine");
    let id = body["data"]["_id"].as_str().unwrap().to_string();

    let mut edited = colors.clone();
    edited[0] = json!("#000000");
    let (s, body) = c.call("PATCH", "/users/customThemes", Some(json!({"themeId": id, "theme": {"name": "renamed", "colors": edited}}))).await;
    assert_eq!(s, 200, "{body}");
    let (_, list) = c.call("GET", "/users/customThemes", None).await;
    assert_eq!(list["data"][0]["name"], "renamed");
    assert_eq!(list["data"][0]["colors"][0], "#000000");
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["customThemes"][0]["_id"], id.as_str());

    for i in 1..20 {
        let (s, _) = c.call("POST", "/users/customThemes", Some(json!({"name": format!("t{i}"), "colors": colors}))).await;
        assert_eq!(s, 200);
    }
    let (s, body) = c.call("POST", "/users/customThemes", Some(json!({"name": "too_many", "colors": colors}))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (409, Some("Maximum number of custom themes reached")));

    let (s, _) = c.call("DELETE", "/users/customThemes", Some(json!({"themeId": id}))).await;
    assert_eq!(s, 200);
    let (s, _) = c.call("DELETE", "/users/customThemes", Some(json!({"themeId": id}))).await;
    assert_eq!(s, 404);
}

/// A second result, after the user has typed for a while (the daily and
/// weekly leaderboards need some time typed before the result).
fn later_result(uid: &str, wpm: f64) -> Value {
    let mut r = result(uid, wpm);
    r.as_object_mut().unwrap().remove("hash");
    r["restartCount"] = json!(2);
    r["hash"] = json!(engine::object_hash::object_hash(&r));
    r
}

#[tokio::test]
async fn connections() {
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["leaderboards"]["minTimeTyping"] = json!(0);
    let mut a = Client::with_state(Arc::new(state));
    let (s, _) = a.call("GET", "/connections", None).await;
    assert_eq!(s, 401);
    let uid_a = a.sign_up("alpha").await;
    let mut b = a.other();
    let uid_b = b.sign_up("bravo").await;
    let mut c = a.other();
    let uid_c = c.sign_up("charlie").await;

    // create: validation, unknown user, yourself, then a request
    let (s, body) = a.call("POST", "/connections", Some(json!({}))).await;
    assert_eq!((s.as_u16(), body["validationErrors"].clone()), (422, json!(["\"receiverName\" Required"])));
    let (s, body) = a.call("POST", "/connections", Some(json!({"receiverName": "bravo", "x": 1}))).await;
    assert_eq!((s.as_u16(), body["validationErrors"].clone()), (422, json!(["Unrecognized key(s) in object: 'x'"])));
    let (s, body) = a.call("POST", "/connections", Some(json!({"receiverName": "nobody"}))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (404, Some("User not found")));
    let (s, body) = a.call("POST", "/connections", Some(json!({"receiverName": "ALPHA"}))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (400, Some("You cannot be your own friend, sorry.")));
    let (s, body) = a.call("POST", "/connections", Some(json!({"receiverName": "BRAVO"}))).await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(body["message"], "Connection created");
    let ab = body["data"].clone();
    let ab_id = ab["_id"].as_str().unwrap().to_string();
    assert_eq!(ab_id.len(), 24);
    assert!(ab["lastModified"].as_i64().unwrap() > 0);
    assert_eq!(
        ab,
        json!({"_id": ab_id, "initiatorUid": uid_a, "initiatorName": "alpha", "receiverUid": uid_b, "receiverName": "bravo",
               "lastModified": ab["lastModified"], "status": "pending"})
    );
    // one connection per pair, whoever asks
    for (client, name) in [(&a, "bravo"), (&b, "alpha")] {
        let (s, body) = client.call("POST", "/connections", Some(json!({"receiverName": name}))).await;
        assert_eq!((s.as_u16(), body["message"].as_str()), (409, Some("Connection request already sent")));
    }

    // list with filters
    let (s, list) = b.call("GET", "/connections", None).await;
    assert_eq!(s, 200, "{list}");
    assert_eq!(list["message"], "Connections retrieved");
    assert_eq!(list["data"], json!([ab]));
    assert!(list["data"][0].get("key").is_none());
    let (_, list) = b.call("GET", "/connections?type=outgoing", None).await;
    assert_eq!(list["data"], json!([]));
    let (_, list) = b.call("GET", "/connections?type=incoming&type=outgoing", None).await;
    assert_eq!(list["data"].as_array().unwrap().len(), 1);
    let (_, list) = a.call("GET", "/connections?type=outgoing&status=accepted", None).await;
    assert_eq!(list["data"], json!([]));
    let (_, list) = a.call("GET", "/connections?status=pending&status=blocked", None).await;
    assert_eq!(list["data"].as_array().unwrap().len(), 1);
    let (s, body) = a.call("GET", "/connections?status=friends&foo=1", None).await;
    assert_eq!(s, 422);
    assert_eq!(body["validationErrors"], json!(["\"status\" Invalid input", "Unrecognized key(s) in object: 'foo'"]));

    // accept: only the receiver may
    let (s, body) = a.call("PATCH", &format!("/connections/{ab_id}"), Some(json!({"status": "accepted"}))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (404, Some("No permission or connection not found")));
    let (s, body) = b.call("PATCH", &format!("/connections/{ab_id}"), Some(json!({"status": "pending"}))).await;
    assert_eq!(s, 422, "{body}");
    let (s, body) = b.call("PATCH", &format!("/connections/{ab_id}"), Some(json!({"status": "accepted"}))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (200, Some("Connection updated")));
    let (s, body) = a.call("POST", "/connections", Some(json!({"receiverName": "bravo"}))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (409, Some("Connection already exists")));
    let (_, list) = a.call("GET", "/connections?status=accepted", None).await;
    assert_eq!(list["data"][0]["status"], "accepted");

    // block: the blocked initiator can neither ask again nor delete it
    let (s, body) = c.call("POST", "/connections", Some(json!({"receiverName": "alpha"}))).await;
    assert_eq!(s, 200, "{body}");
    let ca_id = body["data"]["_id"].as_str().unwrap().to_string();
    let (s, _) = a.call("PATCH", &format!("/connections/{ca_id}"), Some(json!({"status": "blocked"}))).await;
    assert_eq!(s, 200);
    let (s, body) = c.call("POST", "/connections", Some(json!({"receiverName": "alpha"}))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (409, Some("Connection blocked by receiver")));
    let (s, _) = c.call("DELETE", &format!("/connections/{ca_id}"), None).await;
    assert_eq!(s, 404);
    // the blocked users tab
    let (_, blocked) = a.call("GET", "/connections?status=blocked", None).await;
    assert_eq!(blocked["data"].as_array().unwrap().len(), 1);
    assert_eq!(blocked["data"][0]["initiatorName"], "charlie");

    // a name change shows on both sides of the user's connections
    let (s, body) = b.call("PATCH", "/users/name", Some(json!({"name": "bravo2"}))).await;
    assert_eq!(s, 200, "{body}");
    let (_, list) = a.call("GET", "/connections?status=accepted", None).await;
    assert_eq!(list["data"][0]["receiverName"], "bravo2");

    // results for the leaderboards: alpha 100, bravo 120, charlie 130
    for (client, uid, wpm) in [(&a, &uid_a, 100.0), (&b, &uid_b, 120.0), (&c, &uid_c, 130.0)] {
        let (s, body) = client.call("POST", "/results", Some(json!({"result": result(uid, wpm)}))).await;
        assert_eq!(s, 200, "{body}");
    }

    // friends list: the friend with the connection's id, then the user
    let (s, friends) = a.call("GET", "/users/friends", None).await;
    assert_eq!(s, 200, "{friends}");
    assert_eq!(friends["message"], "Friends retrieved");
    let friends = friends["data"].as_array().unwrap().clone();
    assert_eq!(friends.len(), 2);
    let f = &friends[0];
    assert_eq!((f["uid"].as_str(), f["name"].as_str(), f["connectionId"].as_str()), (Some(uid_b.as_str()), Some("bravo2"), Some(ab_id.as_str())));
    assert!(f["lastModified"].as_i64().unwrap() >= ab["lastModified"].as_i64().unwrap());
    assert_eq!(f["top15"]["wpm"], 120);
    assert!(f.get("top60").is_none());
    assert_eq!(f["completedTests"], 1);
    assert_eq!(f["streak"]["length"], 1);
    for k in ["personalBests", "inventory", "isPremium", "email", "_id"] {
        assert!(f.get(k).is_none(), "{k}");
    }
    let me = &friends[1];
    assert_eq!(me["uid"], uid_a.as_str());
    assert!(me.get("connectionId").is_none() && me.get("lastModified").is_none());
    let (_, friends) = c.call("GET", "/users/friends", None).await;
    assert_eq!(friends["data"], json!([]), "a blocked connection is not a friendship");

    // all-time, friends only: global ranks kept, friendsRank among friends
    server::leaderboards::rebuild_all(&a.state);
    let lb = "/leaderboards?language=english&mode=time&mode2=15";
    let (_, all) = a.call("GET", lb, None).await;
    assert_eq!(all["data"]["count"], 3);
    let (s, fr) = a.call("GET", &format!("{lb}&friendsOnly=true"), None).await;
    assert_eq!(s, 200, "{fr}");
    assert_eq!(fr["data"]["count"], 2);
    let e = &fr["data"]["entries"];
    assert_eq!((e[0]["name"].as_str(), e[0]["rank"].as_i64(), e[0]["friendsRank"].as_i64()), (Some("bravo2"), Some(2), Some(1)));
    assert_eq!((e[1]["uid"].as_str(), e[1]["rank"].as_i64(), e[1]["friendsRank"].as_i64()), (Some(uid_a.as_str()), Some(3), Some(2)));
    let (_, page) = a.call("GET", &format!("{lb}&friendsOnly=true&page=1&pageSize=10"), None).await;
    assert_eq!((page["data"]["count"].as_i64(), page["data"]["entries"].clone()), (Some(2), json!([])));
    let (_, rank) = a.call("GET", "/leaderboards/rank?language=english&mode=time&mode2=15&friendsOnly=true", None).await;
    assert_eq!((rank["data"]["rank"].as_i64(), rank["data"]["friendsRank"].as_i64()), (Some(3), Some(2)));
    let (_, rank) = a.call("GET", "/leaderboards/rank?language=english&mode=time&mode2=15", None).await;
    assert!(rank["data"].get("friendsRank").is_none());
    let (_, fr) = c.call("GET", &format!("{lb}&friendsOnly=true"), None).await;
    assert_eq!((fr["data"]["count"].as_i64(), fr["data"]["entries"].clone()), (Some(0), json!([])));
    let (_, rank) = c.call("GET", "/leaderboards/rank?language=english&mode=time&mode2=15&friendsOnly=true", None).await;
    assert!(rank["data"].is_null());
    // signed out, friendsOnly is ignored
    let mut anon = a.other();
    anon.token = None;
    let (_, fr) = anon.call("GET", &format!("{lb}&friendsOnly=true"), None).await;
    assert_eq!(fr["data"]["count"], 3);

    // daily and weekly: alpha 110, bravo 125, charlie 140
    a.state.db.conn().execute("UPDATE results SET timestamp = timestamp - 600000", []).unwrap();
    for (client, uid, wpm) in [(&a, &uid_a, 110.0), (&b, &uid_b, 125.0), (&c, &uid_c, 140.0)] {
        let (s, body) = client.call("POST", "/results", Some(json!({"result": later_result(uid, wpm)}))).await;
        assert_eq!(s, 200, "{body}");
    }
    let daily = "/leaderboards/daily?language=english&mode=time&mode2=15";
    let (_, all) = a.call("GET", daily, None).await;
    assert_eq!(all["data"]["count"], 3);
    let (s, fr) = a.call("GET", &format!("{daily}&friendsOnly=true"), None).await;
    assert_eq!(s, 200, "{fr}");
    assert_eq!((fr["data"]["count"].as_i64(), fr["data"]["minWpm"].as_f64()), (Some(2), Some(110.0)));
    let e = &fr["data"]["entries"];
    assert_eq!((e[0]["uid"].as_str(), e[0]["rank"].as_i64(), e[0]["friendsRank"].as_i64()), (Some(uid_b.as_str()), Some(2), Some(1)));
    assert_eq!((e[1]["uid"].as_str(), e[1]["rank"].as_i64(), e[1]["friendsRank"].as_i64()), (Some(uid_a.as_str()), Some(3), Some(2)));
    let (_, rank) = a.call("GET", "/leaderboards/daily/rank?language=english&mode=time&mode2=15&friendsOnly=true", None).await;
    assert_eq!((rank["data"]["rank"].as_i64(), rank["data"]["friendsRank"].as_i64()), (Some(3), Some(2)));
    let (_, fr) = c.call("GET", &format!("{daily}&friendsOnly=true"), None).await;
    assert_eq!(fr["data"], json!({"entries": [], "count": 0, "minWpm": 0, "pageSize": 50}));
    let (_, rank) = c.call("GET", "/leaderboards/daily/rank?language=english&mode=time&mode2=15&friendsOnly=true", None).await;
    assert!(rank["data"].is_null());

    let (_, all) = a.call("GET", "/leaderboards/xp/weekly", None).await;
    assert_eq!(all["data"]["count"], 3);
    let (s, fr) = a.call("GET", "/leaderboards/xp/weekly?friendsOnly=true", None).await;
    assert_eq!(s, 200, "{fr}");
    assert_eq!(fr["data"]["count"], 2);
    let e = fr["data"]["entries"].as_array().unwrap();
    let mut uids: Vec<&str> = e.iter().map(|e| e["uid"].as_str().unwrap()).collect();
    uids.sort();
    let mut expected = vec![uid_a.as_str(), uid_b.as_str()];
    expected.sort();
    assert_eq!(uids, expected);
    assert_eq!((e[0]["friendsRank"].as_i64(), e[1]["friendsRank"].as_i64()), (Some(1), Some(2)));
    assert!(e[0]["totalXp"].as_i64().unwrap() >= e[1]["totalXp"].as_i64().unwrap());
    let (_, rank) = a.call("GET", "/leaderboards/xp/weekly/rank?friendsOnly=true", None).await;
    let mine = e.iter().find(|e| e["uid"] == uid_a.as_str()).unwrap();
    assert_eq!((rank["data"]["rank"].clone(), rank["data"]["friendsRank"].clone()), (mine["rank"].clone(), mine["friendsRank"].clone()));
    let (_, fr) = c.call("GET", "/leaderboards/xp/weekly?friendsOnly=true", None).await;
    assert_eq!(fr["data"]["count"], 0);

    // delete: an accepted initiator may, once
    let (s, body) = a.call("DELETE", &format!("/connections/{ab_id}"), None).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (200, Some("Connection deleted")));
    let (s, _) = a.call("DELETE", &format!("/connections/{ab_id}"), None).await;
    assert_eq!(s, 404);
    let (_, friends) = a.call("GET", "/users/friends", None).await;
    assert_eq!(friends["data"], json!([]));

    // deleting an account removes its connections, whichever side
    let (s, _) = c.call("DELETE", "/users", None).await;
    assert_eq!(s, 200);
    let (_, list) = a.call("GET", "/connections", None).await;
    assert_eq!(list["data"], json!([]));

    // switched off
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["connections"]["enabled"] = json!(false);
    let mut off = Client::with_state(Arc::new(state));
    off.sign_up("offline").await;
    for path in ["/connections", "/users/friends"] {
        let (s, body) = off.call("GET", path, None).await;
        assert_eq!((s.as_u16(), body["message"].as_str()), (503, Some("Connections are not available at this time.")));
    }
    let (s, body) = off.call("GET", "/leaderboards/xp/weekly?friendsOnly=true", None).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (503, Some("This feature is currently unavailable.")));
}

#[tokio::test]
async fn inbox() {
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["users"]["inbox"]["maxMail"] = json!(3);
    let mut c = Client::with_state(Arc::new(state));
    let uid = c.sign_up("mailman").await;

    let (s, body) = c.call("GET", "/users/inbox", None).await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(body["data"], json!({"inbox": [], "maxMail": 3}));

    let mail = |subject: &str, rewards: Value| server::inbox::build_monkey_mail(subject, "body", rewards.as_array().unwrap().clone());
    let xp = mail("xp", json!([{"type": "xp", "item": 500}]));
    let badge = mail("badge", json!([{"type": "badge", "item": {"id": 14}}]));
    let plain = mail("plain", json!([]));
    {
        let conn = c.state.db.conn();
        let cfg = &c.state.configuration;
        server::inbox::add_to_inbox(&conn, &uid, vec![xp.clone()], cfg).unwrap();
        server::inbox::add_to_inbox(&conn, &uid, vec![badge.clone(), plain.clone()], cfg).unwrap();
    }
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["inboxUnreadSize"], 3);
    assert!(user["data"].get("inbox").is_none());

    let (s, body) = c.call("GET", "/users/inbox", None).await;
    assert_eq!(s, 200);
    let inbox = body["data"]["inbox"].as_array().unwrap();
    // newest first: the later batch is prepended
    let subjects: Vec<&str> = inbox.iter().map(|m| m["subject"].as_str().unwrap()).collect();
    assert_eq!(subjects, ["badge", "plain", "xp"]);
    assert_eq!(inbox[2], xp);

    // validation
    let (s, body) = c.call("PATCH", "/users/inbox", Some(json!({"mailIdsToMarkRead": [], "mailIdsToDelete": ["nope", 1], "x": 1}))).await;
    assert_eq!(s, 422);
    assert_eq!(
        body["validationErrors"],
        json!([
            "\"mailIdsToDelete.0\" Invalid uuid",
            "\"mailIdsToDelete.1\" Expected string, received number",
            "\"mailIdsToMarkRead\" Array must contain at least 1 element(s)",
            "Unrecognized key(s) in object: 'x'"
        ])
    );

    // claiming xp: marked read, rewards removed; claiming twice gives nothing more
    let xp_id = xp["id"].as_str().unwrap();
    for _ in 0..2 {
        let (s, body) = c.call("PATCH", "/users/inbox", Some(json!({"mailIdsToMarkRead": [xp_id]}))).await;
        assert_eq!((s.as_u16(), body["message"].as_str()), (200, Some("Inbox updated")), "{body}");
    }
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["xp"], 500);
    assert_eq!(user["data"]["inboxUnreadSize"], 2);
    let (_, body) = c.call("GET", "/users/inbox", None).await;
    let claimed = body["data"]["inbox"].as_array().unwrap().iter().find(|m| m["id"] == xp_id).unwrap().clone();
    assert_eq!((claimed["read"].clone(), claimed["rewards"].clone()), (json!(true), json!([])));

    // deleting unread mail claims it: the badge joins the inventory once
    let again = mail("badge again", json!([{"type": "badge", "item": {"id": 14}}]));
    server::inbox::add_to_inbox(&c.state.db.conn(), &uid, vec![again.clone()], &c.state.configuration).unwrap();
    let (s, _) = c.call("PATCH", "/users/inbox", Some(json!({"mailIdsToDelete": [badge["id"], again["id"]]}))).await;
    assert_eq!(s, 200);
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["inventory"]["badges"], json!([{"id": 14}]));
    let (_, body) = c.call("GET", "/users/inbox", None).await;
    let subjects: Vec<&str> = body["data"]["inbox"].as_array().unwrap().iter().map(|m| m["subject"].as_str().unwrap()).collect();
    // "again" pushed the oldest ("xp") out at maxMail 3, then was deleted
    assert_eq!(subjects, ["plain"]);

    // maxMail: only the newest are kept
    let batch: Vec<Value> = (0..5).map(|i| mail(&format!("m{i}"), json!([]))).collect();
    server::inbox::add_to_inbox(&c.state.db.conn(), &uid, batch, &c.state.configuration).unwrap();
    let (_, body) = c.call("GET", "/users/inbox", None).await;
    let subjects: Vec<&str> = body["data"]["inbox"].as_array().unwrap().iter().map(|m| m["subject"].as_str().unwrap()).collect();
    assert_eq!(subjects, ["m0", "m1", "m2"]);
}

#[tokio::test]
async fn inbox_disabled() {
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["users"]["inbox"]["enabled"] = json!(false);
    let mut c = Client::with_state(Arc::new(state));
    let uid = c.sign_up("nomail").await;
    let mail = server::inbox::build_monkey_mail("s", "b", vec![]);
    server::inbox::add_to_inbox(&c.state.db.conn(), &uid, vec![mail], &c.state.configuration).unwrap();
    let (s, body) = c.call("GET", "/users/inbox", None).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (503, Some("Your inbox is not available at this time.")));
    let (_, user) = c.call("GET", "/users", None).await;
    assert_eq!(user["data"]["inboxUnreadSize"], 0);
}

#[tokio::test]
async fn daily_leaderboard_rewards() {
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["leaderboards"]["minTimeTyping"] = json!(0);
    let mut a = Client::with_state(Arc::new(state));
    let uid_a = a.sign_up("alpha").await;
    let mut b = a.other();
    let uid_b = b.sign_up("bravo").await;
    for (c, uid, wpm) in [(&a, &uid_a, 110.0), (&b, &uid_b, 120.0)] {
        let (s, body) = c.call("POST", "/results", Some(json!({"result": result(uid, wpm)}))).await;
        assert_eq!(s, 200, "{body}");
    }
    a.state.db.conn().execute("UPDATE results SET timestamp = timestamp - 600000", []).unwrap();
    for (c, uid, wpm) in [(&a, &uid_a, 110.0), (&b, &uid_b, 120.4)] {
        let (s, body) = c.call("POST", "/results", Some(json!({"result": later_result(uid, wpm)}))).await;
        assert_eq!(s, 200, "{body}");
        assert!(body["data"]["dailyLeaderboardRank"].is_number(), "{body}");
    }

    let today = server::leaderboards::start_of_day(server::api::now_ms());
    let day = server::leaderboards::DAY;
    // today's board is not finished
    assert_eq!(server::rewards::daily_leaderboard_rewards(&a.state, today + day + 30_000.0).unwrap(), 0);
    // a minute after it ends: one mail each
    assert_eq!(server::rewards::daily_leaderboard_rewards(&a.state, today + day + 61_000.0).unwrap(), 2);
    // and only once
    assert_eq!(server::rewards::daily_leaderboard_rewards(&a.state, today + day + 3_600_000.0).unwrap(), 0);

    let (_, user) = b.call("GET", "/users", None).await;
    assert_eq!(user["data"]["inboxUnreadSize"], 1);
    let xp_before = user["data"]["xp"].as_i64().unwrap();
    let (_, body) = b.call("GET", "/users/inbox", None).await;
    let mail = &body["data"]["inbox"][0];
    assert_eq!(mail["subject"], "Daily leaderboard placement");
    assert_eq!(mail["body"], "Congratulations bravo on placing 1st with 120 wpm in the english time 15 daily leaderboard!");
    assert_eq!(mail["rewards"], json!([{"type": "xp", "item": 10000}]));
    assert_eq!(mail["read"], false);
    let (_, body) = a.call("GET", "/users/inbox", None).await;
    assert_eq!(body["data"]["inbox"][0]["body"], "Congratulations alpha on placing 2nd with 110 wpm in the english time 15 daily leaderboard!");
    assert_eq!(body["data"]["inbox"][0]["rewards"], json!([{"type": "xp", "item": 9500}]));

    let (s, _) = b.call("PATCH", "/users/inbox", Some(json!({"mailIdsToMarkRead": [mail["id"]]}))).await;
    assert_eq!(s, 200);
    let (_, user) = b.call("GET", "/users", None).await;
    assert_eq!(user["data"]["xp"].as_i64().unwrap(), xp_before + 10000);

    // weekly: no reward brackets configured, so nothing is sent
    let week = server::leaderboards::start_of_week(server::api::now_ms());
    assert_eq!(server::rewards::weekly_xp_leaderboard_rewards(&a.state, week + 7.0 * day + 61_000.0).unwrap(), 0);
}

#[tokio::test]
async fn psas() {
    let c = Client::new();
    let (s, body) = c.call("GET", "/psas", None).await;
    assert_eq!(s, 200);
    assert_eq!(body, json!({"message": "PSAs retrieved", "data": []}));
    c.state
        .db
        .conn()
        .execute("INSERT INTO psas (id, message, date, level, sticky) VALUES ('6600aa', 'Maintenance tonight', 1700000000000, 1, 1), ('6600ab', 'Hello', NULL, NULL, NULL)", [])
        .unwrap();
    let (_, body) = c.call("GET", "/psas", None).await;
    assert_eq!(
        body["data"],
        json!([
            {"_id": "6600aa", "message": "Maintenance tonight", "date": 1700000000000i64, "level": 1, "sticky": true},
            {"_id": "6600ab", "message": "Hello"}
        ])
    );
}

#[tokio::test]
async fn user_reports() {
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["quotes"]["reporting"]["contentReportLimit"] = json!(2);
    let mut a = Client::with_state(Arc::new(state));
    let uid_a = a.sign_up("reporter").await;
    let mut b = a.other();
    let uid_b = b.sign_up("reported").await;
    let mut c = a.other();
    c.sign_up("third").await;
    let mut d = a.other();
    d.sign_up("fourth").await;

    let (s, body) = a.call("POST", "/users/report", Some(json!({"uid": uid_b, "reason": "Bad", "comment": "a/b", "extra": 1}))).await;
    assert_eq!(s, 422);
    assert_eq!(
        body["validationErrors"],
        json!([
            "\"reason\" Invalid enum value. Expected 'Inappropriate name' | 'Inappropriate bio' | 'Inappropriate social links' | 'Suspected cheating', received 'Bad'",
            "\"comment\" Invalid",
            "\"captcha\" Required",
            "Unrecognized key(s) in object: 'extra'"
        ])
    );
    let (s, body) = a.call("POST", "/users/report", Some(json!({"uid": uid_b, "reason": "Inappropriate name", "comment": "x".repeat(251), "captcha": "t"}))).await;
    assert_eq!((s.as_u16(), body["validationErrors"].clone()), (422, json!(["\"comment\" String must contain at most 250 character(s)"])));

    let report = |uid: &str| json!({"uid": uid, "reason": "Inappropriate name", "comment": "", "captcha": "token"});
    let (s, body) = a.call("POST", "/users/report", Some(report(&uid_a))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (400, Some("You cannot report yourself.")));
    let (s, body) = a.call("POST", "/users/report", Some(report(&uid_b))).await;
    assert_eq!((s.as_u16(), body.clone()), (200, json!({"message": "User reported", "data": null})));
    let (s, body) = a.call("POST", "/users/report", Some(report(&uid_b))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (409, Some("You have already reported this content.")));
    let (s, _) = c.call("POST", "/users/report", Some(json!({"uid": uid_b, "reason": "Suspected cheating", "captcha": "t"}))).await;
    assert_eq!(s, 200);
    let (s, body) = d.call("POST", "/users/report", Some(report(&uid_b))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (409, Some("A report limit for this content has been reached.")));
    let stored: (String, String, String) = a
        .state
        .db
        .conn()
        .query_row("SELECT type, uid, reason FROM reports WHERE content_id = ?1 ORDER BY timestamp, rowid LIMIT 1", [&uid_b], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(stored, ("user".into(), uid_a.clone(), "Inappropriate name".into()));

    // canReport: false
    a.state.db.conn().execute("UPDATE users SET doc = json_set(doc, '$.canReport', json('false')) WHERE uid = ?1", [&uid_a]).unwrap();
    let (s, body) = a.call("POST", "/users/report", Some(report(&uid_b))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (403, Some("You don't have permission to do this.")));
}

#[tokio::test]
async fn user_reports_backlog_and_disabled() {
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["quotes"]["reporting"]["maxReports"] = json!(0);
    let mut a = Client::with_state(Arc::new(state));
    a.sign_up("reporter").await;
    let (s, body) = a.call("POST", "/users/report", Some(json!({"uid": "someone", "reason": "Inappropriate bio", "captcha": ""}))).await;
    assert_eq!(s, 503);
    assert_eq!(body["message"], "Reports are not being accepted at this time due to a large backlog of reports. Please try again later.");

    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["quotes"]["reporting"]["enabled"] = json!(false);
    let mut a = Client::with_state(Arc::new(state));
    a.sign_up("reporter").await;
    let (s, body) = a.call("POST", "/users/report", Some(json!({}))).await;
    assert_eq!((s.as_u16(), body["message"].as_str()), (503, Some("User reporting is unavailable.")));
}

#[tokio::test]
async fn quotes_ratings_favorites_reports_and_submissions() {
    let dir = std::env::temp_dir().join(format!("mt-quotes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let existing = "The quick brown fox jumps over the lazy dog while the cat watches from the old wooden fence.";
    std::fs::write(dir.join("english.json"), json!({ "quotes": [{ "id": 1, "text": existing, "source": "x", "length": 90 }] }).to_string()).unwrap();
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.quotes_dir = Some(dir.clone());
    let mut a = Client::with_state(Arc::new(state));
    a.sign_up("quoter").await;

    // ratings: a first rating, then a changed one
    let (s, body) = a.call("GET", "/quotes/rating?quoteId=5&language=english", None).await;
    assert_eq!((s, body["data"].clone()), (StatusCode::OK, Value::Null));
    let (s, body) = a.call("POST", "/quotes/rating", Some(json!({ "quoteId": 5, "language": "english", "rating": 4 }))).await;
    assert_eq!((s, body["message"].as_str()), (StatusCode::OK, Some("Rating submitted")));
    let (_, body) = a.call("POST", "/quotes/rating", Some(json!({ "quoteId": "5", "language": "english", "rating": 2 }))).await;
    assert_eq!(body["message"], "Rating updated");
    let (_, body) = a.call("GET", "/quotes/rating?quoteId=5&language=english", None).await;
    assert_eq!((body["data"]["ratings"].clone(), body["data"]["totalRating"].clone(), body["data"]["average"].clone()), (json!(1), json!(2.0), json!(2.0)));
    let (s, _) = a.call("POST", "/quotes/rating", Some(json!({ "quoteId": 5, "language": "english", "rating": 6 }))).await;
    assert_eq!(s, 422);

    // favorites
    let (s, _) = a.call("POST", "/users/favoriteQuotes", Some(json!({ "language": "english", "quoteId": "5" }))).await;
    assert_eq!(s, 200);
    let (_, body) = a.call("GET", "/users/favoriteQuotes", None).await;
    assert_eq!(body["data"], json!({ "english": ["5"] }));
    let (s, _) = a.call("DELETE", "/users/favoriteQuotes", Some(json!({ "language": "english", "quoteId": "5" }))).await;
    assert_eq!(s, 200);
    let (_, body) = a.call("GET", "/users", None).await;
    assert_eq!((body["data"]["favoriteQuotes"]["english"].clone(), body["data"]["quoteRatings"]["english"]["5"].clone()), (json!([]), json!(2)));

    // reports: once per user
    let report = json!({ "quoteId": "5", "quoteLanguage": "english", "reason": "Duplicate quote", "comment": "dupe", "captcha": "" });
    let (s, body) = a.call("POST", "/quotes/report", Some(report.clone())).await;
    assert_eq!(s, 200, "{body}");
    let (s, _) = a.call("POST", "/quotes/report", Some(report)).await;
    assert_eq!(s, 409);

    // submissions: closed like monkeytype.com's live config, then open
    let (_, body) = a.call("GET", "/quotes/isSubmissionEnabled", None).await;
    assert_eq!(body["data"]["isEnabled"], false);
    let text = "A brand new quote that is certainly long enough to be accepted by the submission form.";
    let submit = |t: &str| json!({ "text": t, "source": "me", "language": "english", "captcha": "" });
    let (s, _) = a.call("POST", "/quotes", Some(submit(text))).await;
    assert_eq!(s, 503);
    let mut open = AppState::new(Db::open_in_memory().unwrap());
    open.configuration["quotes"]["submissionsEnabled"] = json!(true);
    open.quotes_dir = Some(dir.clone());
    let mut b = Client::with_state(Arc::new(open));
    b.sign_up("submitter").await;
    let (s, _) = b.call("POST", "/quotes", Some(submit("too short"))).await;
    assert_eq!(s, 422);
    let (s, body) = b.call("POST", "/quotes", Some(submit(text))).await;
    assert_eq!((s, body["message"].as_str()), (StatusCode::OK, Some("Quote submission added")));
    // a near duplicate of a quote in the file is dropped
    let (s, _) = b.call("POST", "/quotes", Some(submit(&existing.replace("fence", "fences")))).await;
    assert_eq!(s, 200);
    let count: i64 = b.state.db.conn().query_row("SELECT COUNT(*) FROM new_quotes", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn compare_two_strings_matches_string_similarity() {
    use server::quotes::compare_two_strings;
    assert_eq!(compare_two_strings("french", "quebec"), 0.0);
    assert_eq!(compare_two_strings("france", "france"), 1.0);
    assert!((compare_two_strings("Olive-green table for sale, in extremely good condition.", "For sale: table in very good  condition, olive green in colour.") - 0.6060606060606061).abs() < 1e-12);
    assert!((compare_two_strings("healed", "sealed") - 0.8).abs() < 1e-12);
}

#[tokio::test]
async fn quote_moderators_approve_and_refuse_submissions() {
    let dir = std::env::temp_dir().join(format!("mt-approve-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = json!({ "language": "english", "groups": [[0, 100]], "quotes": [{ "text": "An old quote that has been in the file for a long time already, way back.", "source": "old", "length": 73, "id": 7 }] });
    std::fs::write(dir.join("english.json"), file.to_string()).unwrap();
    let mut state = AppState::new(Db::open_in_memory().unwrap());
    state.configuration["quotes"]["submissionsEnabled"] = json!(true);
    state.quotes_dir = Some(dir.clone());
    let mut a = Client::with_state(Arc::new(state));
    let uid = a.sign_up("moderator").await;
    for t in ["A first brand new quote, long enough to be accepted by the submission form here.", "Another fresh submission that is also comfortably past the sixty character minimum."] {
        let (s, _) = a.call("POST", "/quotes", Some(json!({ "text": t, "source": "src", "language": "english", "captcha": "" }))).await;
        assert_eq!(s, 200);
    }
    // not a moderator yet
    let (s, _) = a.call("GET", "/quotes", None).await;
    assert_eq!(s, 403);
    {
        let conn = a.state.db.conn();
        let mut doc = server::db::user_by_uid(&conn, &uid).unwrap().unwrap().doc;
        doc["quoteMod"] = json!(true);
        server::db::save_user_doc(&conn, &uid, &doc).unwrap();
    }
    let (s, body) = a.call("GET", "/quotes", None).await;
    assert_eq!(s, 200, "{body}");
    let list = body["data"].as_array().unwrap().clone();
    assert_eq!(list.len(), 2);
    let (s, body) = a.call("POST", "/quotes/approve", Some(json!({ "quoteId": list[0]["_id"], "editSource": "edited" }))).await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(body["message"], "Added quote to english.json.");
    assert_eq!((body["data"]["id"].clone(), body["data"]["source"].clone(), body["data"]["approvedBy"].clone()), (json!(8), json!("edited"), json!("moderator")));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("english.json")).unwrap()).unwrap();
    assert_eq!(saved["quotes"].as_array().unwrap().len(), 2);
    assert_eq!(saved["quotes"][1]["text"], list[0]["text"]);
    let (s, _) = a.call("POST", "/quotes/reject", Some(json!({ "quoteId": list[1]["_id"] }))).await;
    assert_eq!(s, 200);
    let (_, body) = a.call("GET", "/quotes", None).await;
    assert_eq!(body["data"], json!([]));
    let (s, _) = a.call("POST", "/quotes/approve", Some(json!({ "quoteId": list[0]["_id"] }))).await;
    assert_eq!(s, 404);
    let _ = std::fs::remove_dir_all(dir);
}
