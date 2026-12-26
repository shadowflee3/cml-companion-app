//! The Edge screen's server, with the game stand-in from CIG's SDK and a stand-in for CML.tools.

use sc_telemetry_client::Passphrase;
use sc_telemetry_mock::{MockServer, MockServerBuilder};
use sc_telemetry_proto::v1::TriggerGameActionStatus as Answer;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinSet;

use super::*;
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
        tasks.spawn(serve(listener, stage.clone(), KEY.into(), config(&site)));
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
    assert!(page.contains(&format!("frame-src {};", screen.site.address)));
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
        for request in ["GET /live", "GET /site", "POST /press"] {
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
    assert_eq!(screen.ask_with("GET /", &long, "").await, "");
    assert_eq!(screen.ask_with("POST /press", &screen.headers(), &"x".repeat(20_000)).await, "");
    assert!(screen.ask_with("GET /", &screen.headers(), "").await.starts_with("HTTP/1.1 200"));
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn readings_have_what_the_member_shares() {
    for private_too in [false, true] {
        let (screen, _game) = Screen::on(sharing(private_too).await).await.with_game(game()).await;
        // The settings arrive from the site at about the same time as the first frames.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let mut socket = TcpStream::connect(("127.0.0.1", screen.port)).await.unwrap();
        socket.write_all(format!("GET /live HTTP/1.1\r\n{}\r\n", screen.headers()).as_bytes()).await.unwrap();
        let mut text = String::new();
        while text.lines().filter(|line| line.starts_with('{') && line.ends_with('}')).count() < 2 {
            let mut part = [0; 8192];
            let n = socket.read(&mut part).await.unwrap();
            text += std::str::from_utf8(&part[..n]).unwrap();
        }
        let lines: Vec<Value> = text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
        assert_eq!(lines[0]["game"], "connected");
        assert_eq!(lines[0]["actions"], json!([GEAR, LIGHTS]), "only what the app allows");
        assert!(lines[1].get("actions").is_none(), "they didn't change");
        assert_eq!(lines[0]["frame"]["vehicle"]["state"]["name"], "Drake Cutlass Black");
        assert_eq!(text.contains("Orison"), private_too);
        assert_eq!(text.contains("vitals"), private_too);
        assert_eq!(lines[0]["contract"]["title"].is_string(), private_too);
        assert!(!text.contains("uec_balance") && !text.contains("crime_stat"));
    }
}

#[tokio::test]
async fn the_page_gets_a_view_key_and_a_new_one_when_that_is_refused() {
    let count = Arc::new(Mutex::new(0));
    let site = TestSite::serve(Duration::ZERO, move |request: &Request| {
        assert_eq!(request.path, "/api/companion/side");
        let mut count = count.lock().unwrap();
        *count += 1;
        ("200 OK".into(), json!({ "ok": true, "key": format!("view-key-number-{count}") }).to_string().into())
    })
    .await;
    let screen = Screen::on(site).await;
    let url = |number| format!("{}/side?app={}#view-key-number-{number}", screen.site.address, screen.port);
    assert_eq!(screen.ask("GET /site", "").await["url"], url(1));
    assert_eq!(screen.ask("GET /site", "").await["url"], url(1), "a second screen uses the same key");
    assert_eq!(screen.ask("GET /site?refused=key-number-1", "").await["url"], url(2));
    assert_eq!(screen.ask("GET /site?refused=key-number-1", "").await["url"], url(2), "it was replaced already");
}

#[tokio::test]
async fn says_why_there_is_no_view_key() {
    for (status, body, words) in [
        ("403 Forbidden", r#"{"error":"off"}"#, "turned this screen off"),
        ("403 Forbidden", r#"{"error":"not-allowed"}"#, "Discord role"),
        ("401 Unauthorized", r#"{"error":"unknown"}"#, "isn't paired"),
        ("502 Bad Gateway", "", "Can't reach"),
        ("200 OK", r#"{"key":"\"><script>"}"#, "Can't reach"),
    ] {
        let site = TestSite::serve(Duration::ZERO, move |_| (status.to_owned(), body.into())).await;
        let answer = Screen::on(site).await.ask("GET /site", "").await;
        assert!(answer["message"].as_str().unwrap().contains(words), "{status}: {answer}");
        assert!(answer.get("url").is_none());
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
