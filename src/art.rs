use hyper::StatusCode;
use serde_json::{Map, Value, json};

use crate::answer::Answer;

struct Game {
    folder: &'static str,
    names: &'static [&'static str],
    pictures: &'static [(&'static str, &'static [u8])],
}

macro_rules! games {
    ($($folder:literal $names:expr => $($file:literal)+;)+) => {
        &[$(Game {
            folder: $folder,
            names: &$names,
            pictures: &[$(($file, include_bytes!(concat!("../art/", $folder, "/", $file)))),+],
        }),+]
    };
}

// Official art of games that no database serves well. A new game is a folder in art/ and a line here.
const GAMES: &[Game] = games! {
    "2xko" ["2XKO"] => "cover.jpg" "hero.jpg" "logo.png" "icon.png";
    "fortnite" ["Fortnite"] => "logo.png";
    "league-of-legends" ["League of Legends"] => "cover.jpg" "hero.jpg" "logo.png" "icon.png";
    "legends-of-runeterra" ["Legends of Runeterra", "LoR"] => "cover.jpg" "hero.jpg" "logo.png" "icon.png";
    "teamfight-tactics" ["Teamfight Tactics"] => "icon.png";
    "valorant" ["VALORANT"] => "cover.jpg" "hero.jpg" "logo.png" "icon.png";
};

/// The list of all games with art, and the addresses of their pictures.
pub fn index() -> Answer {
    let games: Vec<Value> = GAMES
        .iter()
        .map(|game| {
            let mut entry = Map::from_iter([("names".to_owned(), json!(game.names))]);
            entry.extend(game.pictures.iter().map(|(file, picture)| {
                let kind = file.split('.').next().unwrap_or(file);
                (
                    kind.to_owned(),
                    json!(format!("/api/art/{}/{}", game.folder, address(file, picture))),
                )
            }));
            Value::Object(entry)
        })
        .collect();
    Answer::json(StatusCode::OK, &json!({ "games": games }))
}

/// The picture at `folder/file`, with its media type.
pub fn picture(path: &str) -> Option<(&'static [u8], &'static str)> {
    let (folder, wanted) = path.split_once('/')?;
    let game = GAMES.iter().find(|game| game.folder == folder)?;
    let (file, picture) = game.pictures.iter().find(|(file, picture)| address(file, picture) == wanted)?;
    Some((picture, if file.ends_with(".png") { "image/png" } else { "image/jpeg" }))
}

// The size is part of the name, so a replaced picture has a new address and may be cached for good.
fn address(file: &str, picture: &[u8]) -> String {
    let (kind, extension) = file.split_once('.').unwrap_or((file, ""));
    format!("{kind}-{}.{extension}", picture.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_address_in_the_list_leads_to_a_picture() {
        let list: Value = serde_json::from_slice(&index().plain().unwrap()).unwrap();
        let mut pictures = 0;
        for game in list["games"].as_array().unwrap() {
            assert!(!game["names"].as_array().unwrap().is_empty());
            for (kind, address) in game.as_object().unwrap().iter().filter(|(kind, _)| *kind != "names") {
                assert!(["cover", "hero", "logo", "icon"].contains(&kind.as_str()), "{kind}");
                let (bytes, media) = picture(address.as_str().unwrap().strip_prefix("/api/art/").unwrap()).unwrap();
                let starts = if media == "image/png" {
                    &b"\x89PNG"[..]
                } else {
                    &b"\xff\xd8\xff"[..]
                };
                assert!(bytes.starts_with(starts), "{address}");
                pictures += 1;
            }
        }
        assert_eq!(pictures, 18);
    }

    #[test]
    fn other_addresses_lead_nowhere() {
        for path in [
            "",
            "valorant",
            "valorant/",
            "valorant/cover.jpg",
            "valorant/cover-1.jpg",
            "../valorant/cover.jpg",
            "doom/cover-1.jpg",
        ] {
            assert!(picture(path).is_none(), "{path}");
        }
    }
}
