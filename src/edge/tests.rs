//! The Edge screen's server, with the game stand-in from CIG's SDK and a stand-in for CML.tools.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use sc_telemetry_client::Passphrase;
use sc_telemetry_mock::{MockServer, MockServerBuilder};
use sc_telemetry_proto::v1::TriggerGameActionStatus as Answer;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::task::JoinSet;

use super::*;
use crate::config::Config;
use crate::session::{self, Control, Game};
use crate::test_site::{Request, TestSite};
use crate::{mock, time};

const KEY: &str = "the-key-of-the-link";
const GEAR: &str = "v_toggle_landing_system";
const LIGHTS: &str = "v_lights";

/// The Edge screen of a member. Everything stops when it is dropped.
struct Screen {
    port: u16,
    stage: Arc<Stage>,
    tasks: JoinSet<()>,
    site: TestSite,
}

impl Screen {
    async fn on(site: TestSite) -> Self {
        let stage = Arc::<Stage>::default();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut tasks = JoinSet::new();
        tasks.spawn(serve(listener, stage.clone(), KEY.into(), config(&site), || {}));
        Screen { port, stage, tasks, site }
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
        for _ in 0..100 {
            let live = self.stage.live();
            if live.is_some_and(|live| live.actions.borrow().is_some() && live.frames.borrow().is_some()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        (self, game)
    }

    /// Sends a request as the page does, with these header lines in place of the page's own.
    async fn ask_with(&self, first_line: &str, headers: &str, body: &str) -> String {
        let mut socket = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        let length = body.len();
        let request = format!("{first_line} HTTP/1.1\r\n{headers}content-length: {length}\r\n\r\n{body}");
        socket.write_all(request.as_bytes()).await.unwrap();
        let mut answer = String::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), socket.read_to_string(&mut answer)).await;
        answer
    }

    fn headers(&self) -> String {
        let port = self.port;
        format!(
            "Host: 127.0.0.1:{port}\r\nX-CML-Key: {KEY}\r\nOrigin: http://127.0.0.1:{port}\r\n\
             Sec-Fetch-Site: same-origin\r\n"
        )
    }

    async fn ask(&self, first_line: &str, body: &str) -> Value {
        let answer = self.ask_with(first_line, &self.headers(), body).await;
        let (_, body) = answer.split_once("\r\n\r\n").expect("an answer");
        serde_json::from_str(body).unwrap()
    }

    /// Reads the page's readings until one of them passes `is_last`. Gives them all.
    async fn readings(&self, is_last: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut socket = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        socket.write_all(format!("GET /live HTTP/1.1\r\n{}\r\n", self.headers()).as_bytes()).await.unwrap();
        let mut lines = BufReader::new(socket).lines();
        let mut readings = Vec::new();
        let read = async {
            while !readings.last().is_some_and(&is_last) {
                let line = lines.next_line().await.unwrap().expect("the page stays open");
                readings.extend(serde_json::from_str(&line).ok());
            }
        };
        tokio::time::timeout(Duration::from_secs(10), read).await.expect("the reading comes");
        readings
    }

    async fn press(&self, action: &str) -> String {
        // Longer than the gap between two presses.
        tokio::time::sleep(PRESS_GAP).await;
        self.press_at_once(action).await
    }

    async fn press_at_once(&self, action: &str) -> String {
        let answer = self.ask("POST /press", &json!({ "action": action }).to_string()).await;
        answer["status"].as_str().unwrap().to_owned()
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

#[tokio::test]
async fn only_the_page_itself_gets_in() {
    let screen = Screen::on(sharing(false).await).await;
    let port = screen.port;
    let own = screen.headers();
    let another_name = own.replacen("Host: 127.0.0.1", "Host: bad.example", 1);
    let page = screen.ask_with("GET /", &format!("Host: 127.0.0.1:{port}\r\n"), "").await;
    assert!(page.starts_with("HTTP/1.1 200"));
    assert!(!page.to_ascii_lowercase().contains("access-control"), "no other website may read answers");
    let page = screen.ask_with("GET /", &another_name, "").await;
    assert!(page.starts_with("HTTP/1.1 403"), "a website that points its name at this PC");

    let strangers = [
        ("no key", own.replacen(KEY, "", 1), "401"),
        ("a wrong key", own.replacen(KEY, "guess", 1), "401"),
        ("two keys", format!("{own}x-cml-key: other\r\n"), "401"),
        ("another website", own.replacen(&format!("http://127.0.0.1:{port}"), "https://bad.example", 1), "401"),
        ("a page without an address", own.replacen(&format!("http://127.0.0.1:{port}"), "null", 1), "401"),
        ("another page on this PC", own.replacen("same-origin", "same-site", 1), "401"),
        ("another name", another_name, "403"),
        ("no name", own.replacen("Host", "Ghost", 1), "403"),
    ];
    for (who, headers, status) in strangers {
        for request in ["GET /live", "GET /org", "POST /org", "POST /press", "POST /spot", "POST /danger"] {
            let answer = screen.ask_with(request, &headers, "{}").await;
            assert!(answer.starts_with(&format!("HTTP/1.1 {status}")), "{who}: {request}: {answer}");
        }
    }
    assert!(screen.site.requests().is_empty(), "a stranger made the app ask the site for a key");
    let answer = screen.ask_with("GET /press", &own, "").await;
    assert!(answer.starts_with("HTTP/1.1 404"), "a link can't press anything");
}

#[tokio::test]
async fn too_much_is_not_an_answer() {
    let screen = Screen::on(sharing(false).await).await;
    let long = format!("{}x: {}\r\n", screen.headers(), "x".repeat(20_000));
    let long_body = "x".repeat(20_000);
    for answer in
        [screen.ask_with("GET /", &long, "").await, screen.ask_with("POST /press", &screen.headers(), &long_body).await]
    {
        assert!(answer.is_empty() || answer.starts_with("HTTP/1.1 400"), "{answer}");
    }
    assert!(screen.ask_with("GET /", &screen.headers(), "").await.starts_with("HTTP/1.1 200"));

    let mut socket = TcpStream::connect(("127.0.0.1", screen.port)).await.unwrap();
    socket.write_all(b"hello\r\n\r\n").await.unwrap();
    let mut answer = String::new();
    socket.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
}

/// How often a screen of `says_once_that_there_is_no_https` was asked for https.
static HTTPS: AtomicUsize = AtomicUsize::new(0);

#[tokio::test]
async fn says_once_that_there_is_no_https() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let site = sharing(false).await;
    let mut tasks = JoinSet::new();
    let count = || {
        HTTPS.fetch_add(1, Ordering::Relaxed);
    };
    tasks.spawn(serve(listener, Arc::default(), KEY.into(), config(&site), count));
    for _ in 0..3 {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        // How a browser starts with https.
        socket.write_all(&[0x16, 3, 1, 2, 0, 1, 0, 1, 0xfc]).await.unwrap();
        let mut answer = Vec::new();
        let _ =
            tokio::time::timeout(Duration::from_secs(2), socket.read_to_end(&mut answer)).await.expect("no waiting");
        assert!(answer.is_empty());
    }
    // A browser may also open a connection that it doesn't use.
    drop(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
    assert_eq!(HTTPS.load(Ordering::Relaxed), 1);
}

#[test]
fn icue_gets_a_frame() {
    let code = icue_code("abc");
    assert!(code.starts_with("<iframe src=\"http://127.0.0.1:29470/#abc\" "), "{code}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_press_is_one_action() {
    let screen = Screen::on(sharing(false).await).await;
    assert_eq!(screen.press(GEAR).await, "not_connected");
    let (screen, game) = screen.with_game(game().trigger_status_for(LIGHTS, Answer::MapInactive)).await;
    assert_eq!(screen.press(GEAR).await, "ok");
    assert_eq!(screen.press_at_once(GEAR).await, "rate_limited", "too fast for a person");
    assert_eq!(screen.press(LIGHTS).await, "not_now");
    assert_eq!(screen.press("v_vtol_toggle").await, "not_offered");
    assert_eq!(screen.press("v_eject").await, "not_allowed", "the game offers it, the app doesn't");
    assert_eq!(screen.press("").await, "not_allowed");
    let pressed = game.wait_for_trigger_calls(2, Duration::from_secs(5)).await;
    assert_eq!(pressed, [GEAR, LIGHTS]);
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

/// The page is part of the app, so it works without the site.
#[tokio::test]
async fn every_file_of_the_page_comes_from_the_app() {
    let screen = Screen::on(sharing(false).await).await;
    let mut texts = String::new();
    for path in page::PATHS {
        let file = page::file(path).unwrap();
        let mut socket = TcpStream::connect(("127.0.0.1", screen.port)).await.unwrap();
        let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", screen.port);
        socket.write_all(request.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        socket.read_to_end(&mut answer).await.unwrap();
        assert!(answer.ends_with(file.bytes), "{path}");
        let head = String::from_utf8_lossy(&answer[..answer.len() - file.bytes.len()]).into_owned();
        assert!(head.starts_with("HTTP/1.1 200 OK") && head.contains(file.kind), "{path}: {head}");
        assert!(head.contains("default-src 'none'"), "{path}: {head}");
        let text = std::str::from_utf8(file.bytes).unwrap_or_default();
        // Each file that another one asks for is there, and none is asked for elsewhere.
        let folder = &path[..path.rfind('/').unwrap() + 1];
        for (start, here) in [("from './", folder), ("from '../", "/")] {
            for (i, _) in text.match_indices(start) {
                let name = text[i + start.len()..].split('\'').next().unwrap();
                assert!(page::file(&format!("{here}{name}")).is_some(), "{path}: {name}");
            }
        }
        texts += text;
    }
    assert!(screen.site.requests().is_empty());

    let svg = "http://www.w3.org/2000/svg";
    let texts = texts.replace(svg, "");
    assert!(!texts.contains("https://") && !texts.contains("http://"), "an address outside this PC");
}

/// All of it, whatever the member shares with the site: the page never leaves this PC.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_page_gets_every_reading_of_the_game() {
    let (screen, _game) = Screen::on(sharing(false).await).await.with_game(game()).await;
    let in_ship = |reading: &Value| reading["frame"]["vehicle"].is_object() && reading.get("actions").is_none();
    let readings = screen.readings(in_ship).await;
    assert_eq!(readings[0]["actions"], json!([GEAR, LIGHTS]), "only what the app allows");
    let last = readings.last().unwrap();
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
    let live = showing(frames);
    let stage = Stage::default();
    let mut listener = Listener::new(&stage);
    stage.enter(live);
    assert!(listener.events(READING_EVERY).await.is_empty(), "that was before the page came");

    let play = async {
        for frame in &flight {
            tokio::time::sleep(Duration::from_millis(10)).await;
            game.send_replace(Some(frame.clone()));
        }
    };
    let (events, ()) = tokio::join!(listener.events(Duration::from_secs(2)), play);
    let names = ["SPAWN", "ENTER_SEAT", "LEAVE_SEAT", "DOWNED", "DEAD", "RESPAWN"];
    assert_eq!(events, names.map(|name| format!("GAME_EVENT_TYPE_ACTOR_{name}")));
    drop(game);
    assert!(listener.events(READING_EVERY).await.is_empty());
}

/// The app asks the site for the org's news, and shows it without the member's own upload.
#[tokio::test]
async fn the_orgs_news_comes_through_the_app() {
    let site = TestSite::serve(Duration::ZERO, side_api(1)).await;
    let screen = Screen::on(site).await;
    let news = screen.ask("GET /org", "").await;
    assert_eq!(news, json!({ "ok": true, "op": "Night op" }));
    screen.ask("GET /org", "").await;
    let paths: Vec<_> = screen.site.requests().into_iter().map(|request| request.path).collect();
    assert_eq!(paths, [SIDE_KEY, "/api/side", "/api/side"], "one key is enough");
}

#[tokio::test]
async fn asks_for_a_new_view_key_when_the_old_one_is_refused() {
    let screen = Screen::on(TestSite::serve(Duration::ZERO, side_api(2)).await).await;
    assert_eq!(screen.ask("GET /org", "").await["op"], "Night op");
    let requests = screen.site.requests();
    let keys: Vec<_> = requests.iter().filter(|r| r.path == "/api/side").map(|r| r.authorization.as_str()).collect();
    assert_eq!(keys, ["side view-key-1", "side view-key-2"]);
    // A site that takes none of them gets two tries, not a loop.
    let screen = Screen::on(TestSite::serve(Duration::ZERO, side_api(100)).await).await;
    assert!(screen.ask("GET /org", "").await["message"].is_string());
    assert_eq!(screen.site.requests().len(), 4);
}

#[tokio::test]
async fn an_answer_to_a_call_for_help_is_all_that_goes_to_the_site() {
    let screen = Screen::on(TestSite::serve(Duration::ZERO, side_api(1)).await).await;
    let call = json!({ "action": "claim", "pids": ["p1"], "kind": "rescue", "health": 12 });
    assert_eq!(screen.ask("POST /org", &call.to_string()).await, json!({ "ok": true }));
    let sent = screen.site.requests().pop().unwrap();
    assert_eq!(sent.body, json!({ "action": "claim", "pids": ["p1"], "kind": "rescue" }));
}

const SPOT: &str = "Coordinates: x:-18930612193.86 y:-2609992498.33 z:-232631.65";

/// What the site got from one request of the page, apart from the app's own reading of the settings.
async fn sent_for(screen: &Screen, path: &str, ask: Value) -> (String, Vec<Request>) {
    let is_tap = |request: &Request| request.path.ends_with("/spot") || request.path.ends_with("/danger");
    let before = screen.site.requests().into_iter().filter(is_tap).count();
    let status = screen.ask(&format!("POST {path}"), &ask.to_string()).await["status"].as_str().unwrap().to_owned();
    (status, screen.site.requests().into_iter().filter(is_tap).skip(before).collect())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_spot_goes_to_the_site_for_a_rescue_only() {
    let (screen, _game) = Screen::on(sharing(false).await).await.with_game(game()).await;
    let checked = screen.ask("POST /spot", &json!({ "what": "check", "text": SPOT }).to_string()).await;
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
    let ask = json!({ "what": "check" }).to_string();
    assert_eq!(screen.ask("POST /spot", &ask).await["status"], "not_connected");
    #[cfg(target_os = "linux")]
    {
        let (screen, _game) = screen.with_game(game()).await;
        assert_eq!(screen.ask("POST /spot", &ask).await["status"], "by_hand");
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
        let answer = screen.ask("POST /spot", &json!({ "what": "send", "text": SPOT }).to_string()).await;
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
    assert_eq!(here_of(&screen.ask("GET /org", "").await), [Value::Null, Value::Null], "not in the game");
    let (screen, _game) = screen.with_game(game()).await;
    let news = screen.ask("GET /org", "").await;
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
        let answer = Screen::on(site).await.ask("GET /org", "").await;
        assert!(answer["message"].as_str().unwrap().contains(words), "{status}: {answer}");
        assert_eq!(answer["is_passing"] == true, is_passing, "{status}");
    }
}

#[tokio::test]
async fn switching_it_off_closes_open_pages() {
    let mut screen = Screen::on(sharing(false).await).await;
    let mut socket = TcpStream::connect(("127.0.0.1", screen.port)).await.unwrap();
    socket.write_all(format!("GET /live HTTP/1.1\r\n{}\r\n", screen.headers()).as_bytes()).await.unwrap();
    let mut part = [0; 4096];
    assert!(socket.read(&mut part).await.unwrap() > 0);
    screen.tasks.shutdown().await;
    let rest = tokio::time::timeout(Duration::from_secs(3), async {
        while socket.read(&mut part).await.is_ok_and(|n| n > 0) {}
    });
    assert!(rest.await.is_ok(), "still open");
}

#[test]
fn keys_are_long_and_never_the_same() {
    let (one, two) = (new_key(), new_key());
    assert_eq!(one.len(), 64);
    assert_ne!(one, two);
    assert_eq!(link("k"), "http://127.0.0.1:29470/#k");
}
