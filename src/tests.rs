use std::{
    convert::Infallible,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Request, Response, StatusCode, header::HeaderMap, server::conn::http1, service::service_fn};
use hyper_util::{
    client::legacy::Client,
    rt::{TokioExecutor, TokioIo},
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::oneshot, time::sleep};

use crate::{
    hltb::{MINUTE, PER_MINUTE},
    proxy::{Hosts, Keys, Proxy},
    serve,
};

struct Asked {
    path: String,
    headers: HeaderMap,
    body: String,
}

/// Stands in for all databases at once and writes down what it was asked.
struct Databases {
    address: SocketAddr,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Databases {
    async fn answering(answer: impl Fn(&Asked, usize) -> (u16, &'static str, String) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let databases = Self {
            address: listener.local_addr().unwrap(),
            asked: Arc::default(),
        };
        let (asked, answer) = (databases.asked.clone(), Arc::new(answer));
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let (asked, answer) = (asked.clone(), answer.clone());
                let reply = service_fn(move |request: Request<hyper::body::Incoming>| {
                    let (asked, answer) = (asked.clone(), answer.clone());
                    async move {
                        let (parts, body) = request.into_parts();
                        let body = String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap();
                        let question = Asked {
                            path: parts.uri.to_string(),
                            headers: parts.headers,
                            body,
                        };
                        sleep(Duration::from_millis(20)).await;
                        let mut asked = asked.lock().unwrap();
                        let before = asked.iter().filter(|other| other.path == question.path).count();
                        let (status, media, text) = answer(&question, before);
                        asked.push(question);
                        Ok::<_, Infallible>(
                            Response::builder()
                                .status(status)
                                .header("content-type", media)
                                .body(Full::new(Bytes::from(text)))
                                .unwrap(),
                        )
                    }
                });
                tokio::spawn(http1::Builder::new().serve_connection(TokioIo::new(stream), reply));
            }
        });
        databases
    }

    fn asked(&self, part: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|asked| asked.path.contains(part)).count()
    }

    fn asked_at(&self, path: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|asked| asked.path == path).count()
    }
}

struct Site {
    address: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    ended: tokio::task::JoinHandle<()>,
}

impl Site {
    async fn before(databases: &Databases) -> Self {
        let keys = Keys {
            rawg: "rawg-secret".into(),
            steamgrid: "grid-secret".into(),
            igdb_client: "client".into(),
            igdb_secret: "se/cret".into(),
        };
        Self::with(databases, keys).await
    }

    async fn with(databases: &Databases, keys: Keys) -> Self {
        let host = format!("http://{}", databases.address);
        let hosts = Hosts {
            rawg: host.clone(),
            steamgrid: host.clone(),
            igdb: host.clone(),
            twitch: host.clone(),
            hltb: host,
            predecessor: None,
        };
        Self::on(hosts, keys).await
    }

    async fn on(hosts: Hosts, keys: Keys) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, told) = oneshot::channel();
        let ended = tokio::spawn(serve(listener, Arc::new(Proxy::new(hosts, keys, 1 << 20)), async {
            let _ = told.await;
        }));
        Self {
            address,
            stop: Some(stop),
            ended,
        }
    }

    async fn send(&self, method: &str, path: &str, body: &str, encoding: &str) -> (StatusCode, HeaderMap, Bytes) {
        let request = Request::builder()
            .method(method)
            .uri(format!("http://{}{path}", self.address))
            .header("accept-encoding", encoding);
        let reply = Client::builder(TokioExecutor::new())
            .build_http()
            .request(request.body(Full::new(Bytes::from(body.to_owned()))).unwrap())
            .await
            .unwrap();
        let (parts, body) = reply.into_parts();
        (parts.status, parts.headers, body.collect().await.unwrap().to_bytes())
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        let (status, _, body) = self.send("GET", path, "", "").await;
        (status.as_u16(), serde_json::from_slice(&body).unwrap())
    }

    async fn post(&self, path: &str, body: &str) -> (u16, Value) {
        let (status, _, body) = self.send("POST", path, body, "").await;
        (status.as_u16(), serde_json::from_slice(&body).unwrap())
    }
}

const JSON: &str = "application/json; charset=utf-8";

fn igdb(question: &Asked, before: usize) -> (u16, &'static str, String) {
    if question.path.starts_with("/oauth2/token") {
        return (
            200,
            JSON,
            json!({ "access_token": format!("token{before}"), "expires_in": 5_000_000 }).to_string(),
        );
    }
    (200, JSON, json!([{ "id": 1, "asked": question.body }]).to_string())
}

#[tokio::test]
async fn rawg_answers_without_the_key_and_only_once() {
    let databases = Databases::answering(|question, _| {
        let next = format!("https://api.rawg.io/api/games?key=rawg-secret&page=2&asked={}", question.path);
        (
            200,
            JSON,
            json!({ "next": next, "previous": "https://api.rawg.io/api/games?page=1&key=rawg-secret", "results": [{ "name": "Hades" }] })
                .to_string(),
        )
    })
    .await;
    let site = Site::before(&databases).await;
    let (status, answer) = site.get("/api/rawg/search?term=Hades%20%26%20Co&page_size=5").await;
    assert_eq!((status, &answer["results"][0]["name"]), (200, &json!("Hades")));
    assert!(!answer.to_string().contains("secret"), "{answer}");
    assert!(
        answer["next"]
            .as_str()
            .unwrap()
            .starts_with("https://api.rawg.io/api/games?key=&page=2"),
        "{answer}"
    );
    assert_eq!(
        databases.asked.lock().unwrap()[0].path,
        "/api/games?search=Hades%20%26%20Co&page_size=5&key=rawg%2Dsecret"
    );
    assert_eq!(site.get("/api/rawg/search?term=Hades%20%26%20Co").await.1, answer);
    assert_eq!(databases.asked("/api/games"), 1);
    assert_eq!(site.get("/api/rawg/details?id=../platforms").await.0, 400);
    assert_eq!(
        site.get("/api/rawg/search").await,
        (400, json!({ "error": "Search term is required." }))
    );
}

#[tokio::test]
async fn steamgriddb_gets_the_key_and_codec_gets_the_answer() {
    let databases = Databases::answering(|question, _| match question.path.as_str() {
        "/api/v2/grids/game/7" => (200, JSON, json!({ "success": true, "data": [{ "id": 3 }] }).to_string()),
        "/api/v2/icons/game/7" => (404, JSON, json!({ "success": false }).to_string()),
        "/api/v2/logos/game/7" => (503, "text/html", "<h1>maintenance</h1>".into()),
        _ => (200, JSON, json!({ "success": true, "data": [] }).to_string()),
    })
    .await;
    let site = Site::before(&databases).await;
    assert_eq!(
        site.get("/api/griddb/grids?id=7").await,
        (200, json!({ "success": true, "data": [{ "id": 3 }] }))
    );
    assert_eq!(databases.asked.lock().unwrap()[0].headers["authorization"], "Bearer grid-secret");
    assert_eq!(site.get("/api/griddb/icons?id=7").await.0, 404);
    assert_eq!(site.get("/api/griddb/logos?id=7").await.0, 503);
    assert_eq!(site.get("/api/griddb/heroes?id=7/../8").await.0, 400);
    site.get("/api/griddb/search?term=Ragnar%C3%B6k+%2F").await;
    assert_eq!(databases.asked("/api/v2/search/autocomplete/Ragnar%C3%B6k%20%2F"), 1);
}

#[tokio::test]
async fn igdb_questions_share_one_token() {
    let databases = Databases::answering(igdb).await;
    let site = Site::before(&databases).await;
    let (one, two, three) = tokio::join!(
        site.post("/api/igdb/multiquery", "query games \"q0\" { fields name; };"),
        site.post("/api/igdb/external_games", "fields uid;"),
        site.post("/api/igdb", "{ \"query\": \"fields name;\" }"),
    );
    assert_eq!((one.0, two.0, three.0), (200, 200, 200));
    assert_eq!(three.1[0]["asked"], "fields name;");
    assert_eq!(databases.asked("/oauth2/token"), 1);
    let asked = databases.asked.lock().unwrap();
    let token = asked.iter().find(|asked| asked.path == "/oauth2/token").unwrap();
    assert_eq!(token.body, "client_id=client&client_secret=se%2Fcret&grant_type=client_credentials");
    let question = asked.iter().find(|asked| asked.path == "/v4/multiquery").unwrap();
    assert_eq!(
        (&question.headers["client-id"], &question.headers["authorization"]),
        (&"client".parse().unwrap(), &"Bearer token0".parse().unwrap())
    );
}

#[tokio::test]
async fn igdb_gets_a_new_token_when_it_refuses_the_old_one_and_time_when_it_is_busy() {
    let databases = Databases::answering(|question, before| match (question.path.as_str(), before) {
        ("/v4/games", 0) => (429, JSON, json!({ "message": "Too Many Requests" }).to_string()),
        ("/v4/games", _) if question.headers["authorization"] == "Bearer token0" => {
            (401, JSON, json!({ "message": "expired" }).to_string())
        }
        _ => igdb(question, before),
    })
    .await;
    let site = Site::before(&databases).await;
    let (status, answer) = site.get("/api/igdb?term=Say%20%22Hi%22&limit=99").await;
    assert_eq!(status, 200);
    let asked = answer[0]["asked"].as_str().unwrap();
    assert!(asked.starts_with("search \"Say \\\"Hi\\\"\"; fields id,name,"), "{asked}");
    assert!(asked.ends_with(",updated_at; limit 50;"), "{asked}");
    assert_eq!((databases.asked("/oauth2/token"), databases.asked("/v4/games")), (2, 3));
}

#[tokio::test]
async fn igdb_takes_only_questions() {
    let databases = Databases::answering(igdb).await;
    let site = Site::before(&databases).await;
    assert_eq!(site.post("/api/igdb/games", " ").await.0, 400);
    assert_eq!(site.post("/api/igdb/games/../../oauth", "fields name;").await.0, 404);
    assert_eq!(site.post("/api/igdb/games", &"x".repeat(70 << 10)).await.0, 413);
    assert_eq!(site.get("/api/igdb/games").await.0, 405);
    assert_eq!(site.get("/api/igdb?id=7;").await.0, 400);
    assert_eq!(site.post("/api/igdb/games/count", "where id = 1;").await.0, 200);
    assert_eq!(databases.asked("/v4/"), 1);
}

fn hltb(question: &Asked, before: usize, pass: Value) -> (u16, &'static str, String) {
    if question.path.starts_with("/api/search/site/init") {
        return (200, JSON, pass.to_string());
    }
    if before == 0 {
        return (403, JSON, json!({ "error": "expired" }).to_string());
    }
    (
        200,
        JSON,
        json!({ "data": [{ "game_id": 1, "game_name": "Hades", "comp_lvl_sp": 1, "comp_main": 85026 }] }).to_string(),
    )
}

#[tokio::test]
async fn howlongtobeat_gets_its_pass_back_and_gives_a_new_one_when_it_expired() {
    let databases = Databases::answering(|question, before| hltb(question, before, json!({ "token": "pass" }))).await;
    let site = Site::before(&databases).await;
    let (status, answer) = site.get("/api/hltb/search?term=Hades").await;
    assert_eq!(
        (status, &answer["results"][0]["mainTime"], &answer["results"][0]["similarity"]),
        (200, &json!(85026), &json!(1.0))
    );
    assert_eq!((databases.asked("/init"), databases.asked("/api/search/site")), (2, 4));
    let asked = databases.asked.lock().unwrap();
    let search = asked.iter().rfind(|asked| asked.path == "/api/search/site").unwrap();
    assert_eq!(search.headers["x-auth-token"], "pass");
    assert_eq!(
        serde_json::from_str::<Value>(&search.body).unwrap()["searchTerms"],
        json!(["Hades"])
    );
}

#[tokio::test]
async fn howlongtobeat_gets_the_second_half_of_its_pass_too() {
    let databases = Databases::answering(|question, _| hltb(question, 1, json!({ "token": "pass", "hpKey": "ab", "hpVal": "cd" }))).await;
    let site = Site::before(&databases).await;
    assert_eq!(site.get("/api/hltb/search?term=Hades").await.0, 200);
    let asked = databases.asked.lock().unwrap();
    let search = asked.iter().find(|asked| asked.path == "/api/search/site").unwrap();
    assert_eq!(
        (&search.headers["x-hp-key"], &search.headers["x-hp-val"]),
        (&"ab".parse().unwrap(), &"cd".parse().unwrap())
    );
    assert_eq!(serde_json::from_str::<Value>(&search.body).unwrap()["ab"], "cd");
}

async fn times_of(site: &Site, games: std::ops::Range<usize>) -> Vec<u16> {
    let mut answers = Vec::new();
    for game in games {
        answers.push(site.get(&format!("/api/hltb/search?term=Game+{game}")).await.0);
    }
    answers
}

#[tokio::test]
async fn howlongtobeat_is_not_asked_too_often_and_the_rest_follows_by_itself() {
    let databases = Databases::answering(|question, _| hltb(question, 1, json!({ "token": "pass" }))).await;
    let site = Site::before(&databases).await;
    assert_eq!(
        times_of(&site, 0..PER_MINUTE + 3).await,
        [vec![200; PER_MINUTE], vec![503; 3]].concat()
    );
    assert_eq!(databases.asked_at("/api/search/site"), PER_MINUTE);

    sleep(MINUTE * 3).await;
    assert_eq!(databases.asked_at("/api/search/site"), PER_MINUTE + 3);
    assert_eq!(times_of(&site, PER_MINUTE..PER_MINUTE + 3).await, [200; 3]);
    assert_eq!(databases.asked_at("/api/search/site"), PER_MINUTE + 3);
}

#[tokio::test]
async fn howlongtobeat_is_left_alone_after_it_refused_a_question() {
    let databases = Databases::answering(|question, before| match (question.path.as_str(), before) {
        ("/api/search/site", 0) => (429, JSON, json!({ "error": "Too many requests" }).to_string()),
        _ => hltb(question, 1, json!({ "token": "pass" })),
    })
    .await;
    let site = Site::before(&databases).await;
    assert_eq!(times_of(&site, 0..3).await, [503; 3]);
    assert_eq!((databases.asked_at("/api/search/site"), databases.asked("/init")), (1, 1));

    sleep(MINUTE * 3).await;
    assert_eq!(times_of(&site, 0..3).await, [200; 3]);
}

#[tokio::test]
async fn a_page_instead_of_an_answer_is_a_failure_and_is_not_kept() {
    let databases = Databases::answering(|_, _| (200, "text/html", "<title>Client Challenge</title>".into())).await;
    let site = Site::before(&databases).await;
    for _ in 0..2 {
        assert_eq!(
            site.get("/api/hltb/search?term=Hades").await,
            (502, json!({ "error": "Failed to fetch from HowLongToBeat." }))
        );
    }
    assert_eq!(databases.asked("/init"), 2);
}

#[tokio::test]
async fn long_answers_are_packed_for_those_who_can_unpack_them() {
    let games: Vec<Value> = (0..200).map(|id| json!({ "id": id, "name": "A game with a name" })).collect();
    let text = json!(games).to_string();
    let answer = text.clone();
    let databases = Databases::answering(move |_, _| (200, JSON, answer.clone())).await;
    let site = Site::before(&databases).await;
    let (_, headers, packed) = site.send("GET", "/api/rawg/details?id=1", "", "gzip, br").await;
    assert_eq!(headers["content-encoding"], "gzip");
    assert!(packed.len() * 5 < text.len(), "{}", packed.len());
    let mut unpacked = String::new();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&packed[..]), &mut unpacked).unwrap();
    assert_eq!(unpacked, text);
    let (_, headers, plain) = site.send("GET", "/api/rawg/details?id=1", "", "identity").await;
    assert!(headers.get("content-encoding").is_none());
    assert_eq!(plain, text);
}

#[tokio::test]
async fn pictures_come_from_the_list_and_stay_for_good() {
    let site = Site::before(&Databases::answering(igdb).await).await;
    let (_, list) = site.get("/api/art").await;
    let game = list["games"]
        .as_array()
        .unwrap()
        .iter()
        .find(|game| game["names"][0] == "League of Legends")
        .unwrap();
    let (status, headers, picture) = site.send("GET", game["cover"].as_str().unwrap(), "", "gzip").await;
    assert_eq!((status, &headers["content-type"]), (StatusCode::OK, &"image/jpeg".parse().unwrap()));
    assert_eq!(headers["cache-control"], "public, max-age=31536000, immutable");
    assert!(headers.get("content-encoding").is_none() && picture.starts_with(b"\xff\xd8\xff"));
    assert_eq!(site.get("/api/art/league-of-legends/cover-1.jpg").await.0, 404);
}

#[tokio::test]
async fn it_says_which_key_is_missing_and_that_it_is_well() {
    let site = Site::with(&Databases::answering(igdb).await, Keys::default()).await;
    for (path, key) in [
        ("rawg/search?term=a", "RAWG_API_KEY"),
        ("griddb/search?term=a", "STEAMGRID_API_KEY"),
        ("igdb?term=a", "IGDB_CLIENT_ID"),
    ] {
        assert_eq!(
            site.get(&format!("/api/{path}")).await,
            (500, json!({ "error": format!("{key} not configured on the server.") }))
        );
    }
    let (status, health) = site.get("/health").await;
    assert_eq!((status, &health["ok"], &health["version"]), (200, &json!(true), &json!("dev")));
    assert_eq!(site.get("/somewhere").await.0, 404);
    assert_eq!(site.get("/api/rawg/store").await.0, 404);
}

#[tokio::test]
async fn the_old_proxy_answers_where_a_key_is_missing_but_never_in_a_circle() {
    let databases = Databases::answering(|_, _| {
        (
            200,
            JSON,
            json!({ "next": "https://api.rawg.io/api/games?key=secret&page=2" }).to_string(),
        )
    })
    .await;
    let hosts = Hosts {
        predecessor: Some(format!("http://{}", databases.address)),
        ..Hosts::default()
    };
    let site = Site::on(hosts, Keys::default()).await;
    let answer = (200, json!({ "next": "https://api.rawg.io/api/games?key=&page=2" }));
    assert_eq!(site.get("/api/rawg/search?term=Hades%20II&page_size=5").await, answer);
    assert_eq!(site.get("/api/griddb/grids?id=7").await, answer);
    assert_eq!(
        (
            databases.asked("/api/rawg/search?term=Hades%20II&page_size=5"),
            databases.asked("/api/griddb/grids?id=7")
        ),
        (1, 1)
    );

    let first = Site::on(
        Hosts {
            predecessor: Some(format!("http://{}", site.address)),
            ..Hosts::default()
        },
        Keys::default(),
    )
    .await;
    assert_eq!(
        first.get("/api/rawg/details?id=1").await,
        (500, json!({ "error": "RAWG_API_KEY not configured on the server." }))
    );
}

#[tokio::test]
async fn an_open_question_is_answered_before_it_stops() {
    let databases = Databases::answering(|_, _| {
        std::thread::sleep(Duration::from_millis(1));
        (200, JSON, json!({ "name": "Hades" }).to_string())
    })
    .await;
    let mut site = Site::before(&databases).await;
    let stop = site.stop.take().unwrap();
    let (answer, ()) = tokio::join!(site.get("/api/rawg/details?id=1"), async {
        sleep(Duration::from_millis(10)).await;
        stop.send(()).unwrap();
    });
    assert_eq!(answer, (200, json!({ "name": "Hades" })));
    tokio::time::timeout(Duration::from_secs(2), &mut site.ended)
        .await
        .unwrap()
        .unwrap();
}
