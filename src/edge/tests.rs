//! The way to the Edge screen, with the game stand-in from CIG's SDK and a stand-in for CML.tools.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use sc_telemetry_client::Passphrase;
use sc_telemetry_mock::{MockServer, MockServerBuilder};
use sc_telemetry_proto::v1::TriggerGameActionStatus as Answer;
use tokio::task::JoinSet;

use super::seal::Keys;
use super::*;
use crate::config::Config;
use crate::session::{self, Control, Game};
use crate::test_site::{wait_until, Line, Request, TestSite};
use crate::{mock, time};

const KEY: &str = "the-key-of-the-link";
const GEAR: &str = "v_toggle_landing_system";
const LIGHTS: &str = "v_lights";

/// The Edge screen of a member, and what the page does. Everything stops when it is dropped.
struct Screen {
    keys: Keys,
    stage: Arc<Stage>,
    tasks: JoinSet<()>,
    site: TestSite,
}

impl Screen {
    async fn on(site: TestSite) -> Self {
        let stage = Arc::<Stage>::default();
        let mut tasks = JoinSet::new();
        tasks.spawn(keep_open(stage.clone(), KEY.into(), config(&site), |_| {}));
        let screen = Screen { keys: Keys::new(KEY), stage, tasks, site };
        screen.site.edge.say(json!({ "screens": 1 })).await;
        screen
    }

    /// Runs the app's session with this game, until the page shows the game's actions.
    async fn with_game(mut self, game: MockServerBuilder) -> (Self, MockServer) {
        let game = game
            .frames(mock::frames("TestPilot", time::now_ms()).into_iter().take(12))
            .interval(Duration::from_millis(5))
            .passphrase(mock::PASSPHRASE)
            .start()
            .await;
        let passphrase = Passphrase::parse(mock::PASSPHRASE).unwrap();
        let link = Game { address: game.addr().to_string(), passphrase, mock: false };
        let control = Arc::new(Control::new(false, self.stage.clone()));
        let config = config(&self.site);
        self.tasks.spawn(async move {
            session::run(config, link, control, Arc::new(|_| {})).await;
        });
        game.wait_for_list_actions_calls(1, Duration::from_secs(5)).await;
        wait_until("the game is there", || {
            let live = self.stage.live();
            live.is_some_and(|live| live.actions.borrow().is_some() && live.frames.borrow().is_some())
        })
        .await;
        (self, game)
    }

    /// Everything that the page got so far, opened: readings and answers.
    fn lines(&self) -> Vec<Value> {
        let open = |line: Line| self.keys.open_as_page(&line.text).expect("closed with the key of the link");
        self.site.edge.lines().into_iter().map(|line| serde_json::from_str(&open(line)).unwrap()).collect()
    }

    fn readings(&self) -> Vec<Value> {
        self.lines().into_iter().filter(|line| line["stamp"].is_string()).collect()
    }

    /// Waits for a reading that passes `is_it`.
    async fn reading(&self, is_it: impl Fn(&Value) -> bool) -> Value {
        wait_until("the reading comes", || self.readings().iter().any(&is_it)).await;
        self.readings().into_iter().find(is_it).unwrap()
    }

    async fn stamp(&self) -> String {
        self.reading(|_| true).await;
        self.readings().pop().unwrap()["stamp"].as_str().unwrap().to_owned()
    }

    fn answers(&self) -> Vec<Value> {
        self.lines().into_iter().filter(|line| line["answer"].is_string()).collect()
    }

    /// Asks as the page does. Without `body`, the page only wants to know something.
    async fn ask(&self, path: &str, body: Option<Value>) -> Value {
        let id = new_key();
        let mut ask = json!({ "id": id, "stamp": self.stamp().await, "path": path });
        if let Some(body) = body {
            ask["body"] = body;
        }
        self.site.edge.say(json!({ "ask": self.keys.close_as_page(&ask.to_string()) })).await;
        wait_until("the answer comes", || self.answers().iter().any(|line| line["answer"] == id.as_str())).await;
        self.answers().into_iter().find(|line| line["answer"] == id.as_str()).unwrap()["body"].clone()
    }

    async fn press(&self, action: &str) -> String {
        // Longer than the gap between two presses.
        tokio::time::sleep(PRESS_GAP).await;
        let answer = self.ask("/press", Some(json!({ "action": action }))).await;
        answer["status"].as_str().unwrap().to_owned()
    }

    /// What the app asked the site for this screen, apart from the ways that go on and the session's own requests.
    fn asked(&self) -> Vec<Request> {
        let is_ours = |request: &Request| ["/side", "/spot", "/danger"].iter().any(|end| request.path.ends_with(end));
        self.site.requests().into_iter().filter(is_ours).collect()
    }
}

fn config(site: &TestSite) -> Config {
    Config { site: site.address.clone(), token: Some("t".into()), ..Default::default() }
}

/// A site where the member shares, with location and health or without.
async fn sharing(private_too: bool) -> TestSite {
    TestSite::start(json!({
        "uploads_enabled": true, "sharing": true, "share_mode": "always", "upload_interval_s": 300,
        "share_location": private_too, "share_vitals": private_too,
    }))
    .await
}

/// A connection that only has these frames.
fn showing(frames: FrameReceiver) -> Live {
    Live {
        frames,
        status: watch::channel(ConnectionStatus::Connected).1,
        channel: watch::channel(None).1,
        actions: watch::channel(None).1,
        contract: watch::channel(Default::default()).1,
    }
}

/// A game that offers two actions.
fn game() -> MockServerBuilder {
    MockServer::builder().actions([(GEAR, "movement"), (LIGHTS, "lights"), ("v_eject", "seat")])
}

/// The site passes the lines on. It must not be able to read them, to make one up, or to use one again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_site_can_only_pass_lines_on() {
    let (screen, game) = Screen::on(sharing(false).await).await.with_game(game()).await;
    screen.reading(|reading| reading["frame"]["vehicle"].is_object()).await;
    let opened: Vec<_> = screen.site.requests().into_iter().filter(|r| r.path.ends_with("/edge")).collect();
    assert_eq!(opened.len(), 1);
    assert_eq!((opened[0].authorization.as_str(), &opened[0].body), ("bearer t", &json!({ "room": screen.keys.room })));
    assert!(!screen.keys.room.contains(KEY));
    for line in screen.site.edge.lines() {
        assert_eq!(line.ticket, "edge t1");
        assert!(!line.text.contains("Cutlass") && !line.text.contains(KEY), "{}", line.text);
    }

    let stamp = screen.stamp().await;
    let press = json!({ "id": "1", "stamp": stamp, "path": "/press", "body": { "action": GEAR } }).to_string();
    let own = screen.keys.close_as_page(&press);
    for strange in [
        press.clone(),
        Keys::new("another key").close_as_page(&press),
        screen.keys.close(&press),
        screen.keys.close_as_page(&press.replace(&stamp, "made up")),
        screen.keys.close_as_page("{}"),
        screen.site.edge.lines()[0].text.clone(),
    ] {
        screen.site.edge.say(json!({ "ask": strange })).await;
    }
    screen.site.edge.say(json!({ "ask": own })).await;
    wait_until("the real one is answered", || !screen.answers().is_empty()).await;
    tokio::time::sleep(PRESS_GAP * 2).await;
    screen.site.edge.say(json!({ "ask": own })).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(screen.answers(), [json!({ "answer": "1", "body": { "status": "ok" } })]);
    assert_eq!(game.wait_for_trigger_calls(1, Duration::from_secs(1)).await, [GEAR]);
}

/// While no screen is open, nothing goes out. A new one gets everything, also what didn't change.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sends_only_while_a_screen_is_open() {
    let (screen, _game) = Screen::on(sharing(false).await).await.with_game(game()).await;
    screen.reading(|reading| reading["actions"] == json!([GEAR, LIGHTS])).await;
    screen.site.edge.say(json!({ "screens": 0 })).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let before = screen.readings().len();
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(screen.readings().len(), before);
    for screens in [1, 2] {
        let before = screen.readings().len();
        screen.site.edge.say(json!({ "screens": screens })).await;
        wait_until("a reading comes", || screen.readings().len() > before).await;
        let first = screen.readings().swap_remove(before);
        assert!(first["actions"].is_array() && first["can_type"].is_boolean(), "{first}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pause_closes_the_way() {
    let screen = Screen::on(sharing(false).await).await;
    screen.reading(|_| true).await;
    screen.stage.set_paused(true);
    wait_until("it is closed", || !screen.site.edge.is_open()).await;
    screen.stage.set_paused(false);
    wait_until("it is back", || screen.site.edge.is_open()).await;
}

#[tokio::test]
async fn comes_back_and_says_once_why_not() {
    let screen = Screen::on(sharing(false).await).await;
    screen.site.edge.say(json!({ "bye": true })).await;
    wait_until("it is back", || screen.site.edge.opened.load(Ordering::SeqCst) == 2).await;

    static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let site = TestSite::serve(Duration::ZERO, |_| ("409 Conflict".into(), "{}".into())).await;
    site.edge.refuses.store(true, Ordering::SeqCst);
    let mut tasks = JoinSet::new();
    let tell = |problem: &str| TOLD.lock().unwrap().push(problem.to_owned());
    tasks.spawn(keep_open(Arc::default(), KEY.into(), config(&site), tell));
    wait_until("it says why", || !TOLD.lock().unwrap().is_empty()).await;
    assert!(TOLD.lock().unwrap()[0].contains("Another PC"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_press_is_one_action() {
    let screen = Screen::on(sharing(false).await).await;
    assert_eq!(screen.press(GEAR).await, "not_connected");
    let (screen, game) = screen.with_game(game().trigger_status_for(LIGHTS, Answer::MapInactive)).await;
    assert_eq!(screen.press(GEAR).await, "ok");
    tokio::time::sleep(PRESS_GAP).await;
    assert_eq!(screen.stage.press(GEAR, None).await, "ok");
    assert_eq!(screen.stage.press(GEAR, None).await, "rate_limited", "too fast for a person");
    assert_eq!(screen.press(LIGHTS).await, "not_now");
    assert_eq!(screen.press("v_vtol_toggle").await, "not_offered");
    assert_eq!(screen.press("v_eject").await, "not_allowed", "the game offers it, the app doesn't");
    assert_eq!(screen.press("").await, "not_allowed");
    let pressed = game.wait_for_trigger_calls(3, Duration::from_secs(5)).await;
    assert_eq!(pressed, [GEAR, GEAR, LIGHTS]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn says_when_the_game_takes_no_actions() {
    let (screen, _game) = Screen::on(sharing(false).await).await.with_game(MockServer::builder().actions([])).await;
    assert_eq!(screen.press(GEAR).await, "actions_off");
    // A game that lists its actions and then refuses the press.
    let permission_denied = 7.into();
    let refusing = game().fail_trigger(permission_denied, "off");
    let (screen, _game) = Screen::on(sharing(false).await).await.with_game(refusing).await;
    assert_eq!(screen.press(GEAR).await, "actions_off");
}

/// All of it, whatever the member shares: only their own screen can open it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_page_gets_every_reading_of_the_game() {
    let (screen, _game) = Screen::on(sharing(false).await).await.with_game(game()).await;
    let first = screen.reading(|reading| reading["actions"].as_array().is_some_and(|list| !list.is_empty())).await;
    assert_eq!(first["actions"], json!([GEAR, LIGHTS]), "only what the app allows");
    let last = screen.reading(|reading| reading["frame"]["vehicle"].is_object()).await;
    assert_eq!(last["game"], "connected");
    assert_eq!(last["frame"]["vehicle"]["state"]["name"], "Drake Cutlass Black");
    assert!(last["contract"]["title"].is_string());
    let text = last["frame"].to_string();
    for private in ["Orison", "vitals", "uec_balance", "crime_stat"] {
        assert!(text.contains(private), "{private}: {text}");
    }
}

/// Most frames come and go between two readings, but no event is lost, and an old one doesn't come back.
#[tokio::test]
async fn the_page_hears_each_event_once() {
    let flight = mock::frames("TestPilot", 0);
    let (game, frames) = watch::channel(flight.iter().find(|frame| frame.events.is_some()).cloned());
    let stage = Stage::default();
    let (heard, mut news) = mpsc::unbounded_channel();
    let mut ears = JoinSet::new();
    ears.spawn(hear(stage.live.subscribe(), heard));
    stage.enter(showing(frames));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(news.try_recv().is_err(), "that was before the page came");
    for frame in &flight {
        game.send_replace(Some(frame.clone()));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let events: Vec<_> = std::iter::from_fn(|| news.try_recv().ok()).collect();
    let names = ["SPAWN", "ENTER_SEAT", "LEAVE_SEAT", "DOWNED", "DEAD", "RESPAWN"];
    assert_eq!(events, names.map(|name| format!("GAME_EVENT_TYPE_ACTOR_{name}")));
    // The next session.
    drop(game);
    let (game, frames) = watch::channel(None);
    stage.enter(showing(frames));
    tokio::time::sleep(Duration::from_millis(20)).await;
    game.send_replace(flight.iter().find(|frame| frame.events.is_some()).cloned());
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(news.try_recv(), Ok("GAME_EVENT_TYPE_ACTOR_SPAWN"));
}

/// The app asks the site for the org's news, and shows it without the member's own upload.
#[tokio::test]
async fn the_orgs_news_comes_through_the_app() {
    let site = TestSite::serve(Duration::ZERO, side_api(1)).await;
    let screen = Screen::on(site).await;
    let news = screen.ask("/org", None).await;
    assert_eq!(news, json!({ "ok": true, "op": "Night op" }));
    screen.ask("/org", None).await;
    let paths: Vec<_> = screen.asked().into_iter().map(|request| request.path).collect();
    assert_eq!(paths, [SIDE_KEY, "/api/side", "/api/side"], "one key is enough");
}

#[tokio::test]
async fn asks_for_a_new_view_key_when_the_old_one_is_refused() {
    let screen = Screen::on(TestSite::serve(Duration::ZERO, side_api(2)).await).await;
    assert_eq!(screen.ask("/org", None).await["op"], "Night op");
    let requests = screen.asked();
    let keys: Vec<_> = requests.iter().filter(|r| r.path == "/api/side").map(|r| r.authorization.as_str()).collect();
    assert_eq!(keys, ["side view-key-1", "side view-key-2"]);
    // A site that takes none of them gets two tries, not a loop.
    let screen = Screen::on(TestSite::serve(Duration::ZERO, side_api(100)).await).await;
    assert!(screen.ask("/org", None).await["message"].is_string());
    assert_eq!(screen.asked().len(), 4);
}

#[tokio::test]
async fn an_answer_to_a_call_for_help_is_all_that_goes_to_the_site() {
    let screen = Screen::on(TestSite::serve(Duration::ZERO, side_api(1)).await).await;
    let call = json!({ "action": "claim", "pids": ["p1"], "kind": "rescue", "health": 12 });
    assert_eq!(screen.ask("/org", Some(call)).await, json!({ "ok": true }));
    let sent = screen.asked().pop().unwrap();
    assert_eq!(sent.body, json!({ "action": "claim", "pids": ["p1"], "kind": "rescue" }));
}

const SPOT: &str = "Coordinates: x:-18930612193.86 y:-2609992498.33 z:-232631.65";

/// What the site got from one request of the page, apart from the app's own reading of the settings.
async fn sent_for(screen: &Screen, path: &str, ask: Value) -> (String, Vec<Request>) {
    let is_tap = |request: &Request| request.path.ends_with("/spot") || request.path.ends_with("/danger");
    let before = screen.site.requests().into_iter().filter(is_tap).count();
    let status = screen.ask(path, Some(ask)).await["status"].as_str().unwrap().to_owned();
    (status, screen.site.requests().into_iter().filter(is_tap).skip(before).collect())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_spot_goes_to_the_site_for_a_rescue_only() {
    let (screen, _game) = Screen::on(sharing(false).await).await.with_game(game()).await;
    let checked = screen.ask("/spot", Some(json!({ "what": "check", "text": SPOT }))).await;
    assert_eq!(checked, json!({ "status": "ok", "x": -18930612193.86, "y": -2609992498.33, "z": -232631.65 }));
    for (what, text, word) in [("check", SPOT, "ok"), ("send", "hello", "not_a_spot"), ("", SPOT, "not_allowed")] {
        let (status, sent) = sent_for(&screen, "/spot", json!({ "what": what, "text": text })).await;
        assert_eq!((status.as_str(), sent.len()), (word, 0), "{what} {text}");
    }
    let (status, sent) = sent_for(&screen, "/spot", json!({ "what": "send", "text": SPOT })).await;
    assert_eq!((status.as_str(), sent.len()), ("ok", 1));
    let body = &sent[0].body;
    assert_eq!((sent[0].path.as_str(), sent[0].authorization.as_str()), ("/api/companion/spot", "bearer t"));
    assert_eq!((&body["action"], &body["x"]), (&json!("send"), &json!(-18930612193.86)));
    assert_eq!(body["server"], "pub_use1b_mock_042");
    let (status, sent) = sent_for(&screen, "/spot", json!({ "what": "end" })).await;
    assert_eq!((status.as_str(), &sent[0].body), ("ok", &json!({ "action": "end" })));
}

/// Without the game there is nothing to type into. On Linux the member types the command.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn types_nothing_without_the_game() {
    let screen = Screen::on(sharing(false).await).await;
    let ask = json!({ "what": "check" });
    assert_eq!(screen.ask("/spot", Some(ask.clone())).await["status"], "not_connected");
    #[cfg(target_os = "linux")]
    {
        let (screen, _game) = screen.with_game(game()).await;
        assert_eq!(screen.ask("/spot", Some(ask.clone())).await["status"], "by_hand");
    }
}

#[test]
fn types_nothing_into_a_menu() {
    let stage = Stage::default();
    let playing = mock::frames("TestPilot", 0).swap_remove(10);
    for (state, menu_open, problem) in [
        (GameState::InGame, false, None),
        (GameState::InGame, true, Some("menu_open")),
        (GameState::Loading, false, Some("not_in_game")),
    ] {
        let mut frame = playing.clone();
        let game = frame.game.as_mut().unwrap();
        (game.state, game.menu_open) = (state.into(), menu_open);
        stage.enter(showing(watch::channel(Some(frame)).1));
        assert_eq!(stage.chat_problem(), problem);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_danger_report_says_which_game_server() {
    let screen = Screen::on(sharing(false).await).await;
    let report = json!({ "kind": "pirates", "health": 12 });
    let (status, sent) = sent_for(&screen, "/danger", report.clone()).await;
    assert_eq!((status.as_str(), sent.len()), ("no_server", 0));
    let (screen, _game) = screen.with_game(game()).await;
    let (status, sent) = sent_for(&screen, "/danger", report).await;
    assert_eq!(status, "ok");
    let body = sent[0].body.as_object().unwrap();
    assert_eq!((&body["kind"], &body["server"]), (&json!("pirates"), &json!("pub_use1b_mock_042")));
    assert_eq!(body.keys().collect::<Vec<_>>(), ["action", "kind", "place", "server", "server_name", "to"]);
    let (_, sent) = sent_for(&screen, "/danger", json!({ "end": "d1" })).await;
    assert_eq!(sent[0].body, json!({ "action": "end", "id": "d1" }));
}

#[tokio::test]
async fn says_what_the_site_thinks_of_a_tap() {
    for (status, body, word) in [
        ("409 Conflict", "{}", "too_many"),
        ("404 Not Found", "", "site_too_old"),
        ("401 Unauthorized", "{}", "not_paired"),
        ("503 Service Unavailable", r#"{"error":"uploads_disabled"}"#, "uploads_off"),
        ("503 Service Unavailable", "", "no_site"),
    ] {
        let site = TestSite::serve(Duration::ZERO, move |_| (status.to_owned(), body.into())).await;
        let screen = Screen::on(site).await;
        let answer = screen.ask("/spot", Some(json!({ "what": "send", "text": SPOT }))).await;
        assert_eq!(answer["status"], word, "{status}");
    }
}

/// The app knows its own game server, also when the member shares nothing with the site.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compares_dangers_and_spots_with_the_own_game_server() {
    let own = crate::here::Here { server: Some("pub_use1b_mock_042".into()), ..Default::default() }.server_key();
    let news = json!({
        "ok": true, "key": "view-key",
        "dangers": [{ "server": own, "here": null }, { "server": "other", "here": null }],
        "help": [{ "spot": { "server": own } }, { "spot": { "server": null } }, { "spot": null }, {}],
    })
    .to_string();
    let site = TestSite::serve(Duration::ZERO, move |_| ("200 OK".into(), news.clone().into())).await;
    let screen = Screen::on(site).await;
    let here_of = |news: &Value| [0, 1].map(|i| news["dangers"][i]["here"].clone());
    assert_eq!(here_of(&screen.ask("/org", None).await), [Value::Null, Value::Null], "not in the game");
    let (screen, _game) = screen.with_game(game()).await;
    let news = screen.ask("/org", None).await;
    assert_eq!(here_of(&news), [true, false]);
    assert_eq!(
        news["help"],
        json!([{ "spot": { "server": own, "here": true } }, { "spot": { "server": null } }, { "spot": null }, {}])
    );
}

const SIDE_KEY: &str = "/api/companion/side";

/// The site's part of the Edge screen. It makes `view-key-1`, `view-key-2` and so on, and takes the one with this number.
fn side_api(taken: usize) -> impl Fn(&Request) -> (String, Vec<u8>) + Clone + Send + 'static {
    let count = Arc::new(Mutex::new(0));
    move |request| {
        if request.path == SIDE_KEY {
            let mut count = count.lock().unwrap();
            *count += 1;
            return ("200 OK".into(), json!({ "ok": true, "key": format!("view-key-{count}") }).to_string().into());
        }
        if request.authorization != format!("side view-key-{taken}") {
            return ("401 Unauthorized".into(), r#"{"error":"key"}"#.into());
        }
        ("200 OK".into(), r#"{"ok":true,"op":"Night op","mine":{"ship":"Old"}}"#.into())
    }
}

#[tokio::test]
async fn says_why_there_is_no_news() {
    for (status, body, words, is_passing) in [
        ("403 Forbidden", r#"{"error":"off"}"#, "turned the org's part", false),
        ("403 Forbidden", r#"{"error":"not-allowed"}"#, "Discord role", false),
        ("401 Unauthorized", r#"{"error":"unknown"}"#, "isn't paired", false),
        ("502 Bad Gateway", "", "Can't reach", true),
        ("200 OK", r#"{"key":"\"><script>"}"#, "Can't reach", true),
    ] {
        let site = TestSite::serve(Duration::ZERO, move |_| (status.to_owned(), body.into())).await;
        let answer = Screen::on(site).await.ask("/org", None).await;
        assert!(answer["message"].as_str().unwrap().contains(words), "{status}: {answer}");
        assert_eq!(answer["is_passing"] == true, is_passing, "{status}");
    }
}

#[tokio::test]
async fn switching_it_off_closes_the_way() {
    let mut screen = Screen::on(sharing(false).await).await;
    screen.reading(|_| true).await;
    screen.tasks.shutdown().await;
    wait_until("it is closed", || !screen.site.edge.is_open()).await;
}

#[test]
fn keys_are_long_and_never_the_same() {
    let (one, two) = (new_key(), new_key());
    assert_eq!(one.len(), 64);
    assert_ne!(one, two);
    assert_eq!(link("https://cml.tools/", "k"), "https://cml.tools/edge#k");
}
