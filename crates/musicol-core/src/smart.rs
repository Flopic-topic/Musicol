//! Умные плейлисты: правила из условий и сортировка на месте, без хранения списка.

use serde::{Deserialize, Serialize};

use crate::model::Track;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SmartRule {
    pub name: String,
    #[serde(default)]
    pub all: Vec<Condition>,
    #[serde(default)]
    pub any: Vec<Condition>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default = "default_order")]
    pub order: String,
    #[serde(default)]
    pub descending: bool,
}

fn default_order() -> String {
    "added".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind")]
pub enum Condition {
    Genre { value: String, exclude: bool },
    Year { from: i32, to: i32 },
    Duration { min_s: u64, max_s: u64 },
    Added { days: i64 },
    Played { min: u32, max: u32 },
    Favorite,
    Artist { value: String },
    MissingIsFine,
}

impl SmartRule {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            all: Vec::new(),
            any: Vec::new(),
            limit: None,
            order: default_order(),
            descending: true,
        }
    }
}

fn matches(track: &Track, condition: &Condition, now_s: i64) -> bool {
    match condition {
        Condition::Genre { value, exclude } => {
            let has = !value.trim().is_empty()
                && track.genre.to_lowercase().contains(&value.trim().to_lowercase());
            if *exclude {
                !has
            } else {
                has
            }
        }
        Condition::Year { from, to } => match track.year {
            Some(year) => (*from <= 0 || year >= *from) && (*to <= 0 || year <= *to),
            None => false,
        },
        Condition::Duration { min_s, max_s } => {
            let seconds = track.duration_ms / 1000;
            seconds >= *min_s && (*max_s == 0 || seconds <= *max_s)
        }
        Condition::Added { days } => {
            *days <= 0 || track.added_at >= now_s - days * 86_400
        }
        Condition::Played { min, max } => {
            track.play_count >= *min && (*max == 0 || track.play_count <= *max)
        }
        Condition::Favorite => track.favorite,
        Condition::Artist { value } => {
            !value.trim().is_empty()
                && track.artist.to_lowercase().contains(&value.trim().to_lowercase())
        }
        Condition::MissingIsFine => true,
    }
}

/// Отбирает и сортирует треки по правилу. Пустые условия — все треки.
pub fn apply(tracks: &[Track], rule: &SmartRule, now_s: i64) -> Vec<Track> {
    let mut list: Vec<Track> = tracks
        .iter()
        .filter(|track| rule.all.iter().all(|condition| matches(track, condition, now_s)))
        .filter(|track| {
            rule.any.is_empty()
                || rule
                    .any
                    .iter()
                    .any(|condition| matches(track, condition, now_s))
        })
        .cloned()
        .collect();
    let ascending_by_default = match rule.order.as_str() {
        "played" => {
            list.sort_by(|left, right| right.play_count.cmp(&left.play_count));
            false
        }
        "title" => {
            list.sort_by(|left, right| left.title.to_lowercase().cmp(&right.title.to_lowercase()));
            true
        }
        "duration" => {
            list.sort_by(|left, right| left.duration_ms.cmp(&right.duration_ms));
            true
        }
        _ => {
            list.sort_by(|left, right| right.added_at.cmp(&left.added_at));
            false
        }
    };
    if ascending_by_default == rule.descending {
        list.reverse();
    }
    if let Some(limit) = rule.limit {
        list.truncate(limit);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn track(id: i64, title: &str, artist: &str, year: i32, genre: &str, seconds: u64, added: i64, played: u32) -> Track {
        Track {
            id,
            path: PathBuf::from(format!("{title}.mp3")),
            folder_id: 1,
            title: title.to_string(),
            artist: artist.to_string(),
            album: String::new(),
            album_artist: String::new(),
            track_no: None,
            disc_no: None,
            year: Some(year),
            genre: genre.to_string(),
            duration_ms: seconds * 1000,
            bitrate: None,
            sample_rate: None,
            channels: None,
            rg_track_gain: None,
            rg_track_peak: None,
            rg_album_gain: None,
            rg_album_peak: None,
            has_art: false,
            play_count: played,
            added_at: added,
            favorite: false,
            lyrics: None,
        }
    }

    fn sample() -> Vec<Track> {
        vec![
            track(1, "Долгий", "Рок", 2022, "rock", 400, 1_000, 5),
            track(2, "Короткий", "Поп", 2021, "pop", 120, 90_000, 1),
            track(3, "Свежий", "Рок", 2024, "rock", 220, 200_000, 0),
        ]
    }

    #[test]
    fn empty_rule_returns_everything() {
        let rule = SmartRule::new("Все");
        assert_eq!(apply(&sample(), &rule, 300_000).len(), 3);
    }

    #[test]
    fn conditions_filter_by_one_and_all() {
        let mut rule = SmartRule::new("Рок");
        rule.all.push(Condition::Genre { value: "rock".into(), exclude: false });
        assert_eq!(apply(&sample(), &rule, 300_000).len(), 2);

        rule.all.push(Condition::Year { from: 2022, to: 2022 });
        let found = apply(&sample(), &rule, 300_000);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, 1);

        let mut any = SmartRule::new("Любое");
        any.any.push(Condition::Duration { min_s: 300, max_s: 0 });
        any.any.push(Condition::Artist { value: "Поп".into() });
        assert_eq!(apply(&sample(), &any, 300_000).len(), 2);
    }

    #[test]
    fn added_played_limit_and_order() {
        let mut rule = SmartRule::new("За неделю");
        rule.all.push(Condition::Added { days: 7 });
        assert_eq!(apply(&sample(), &rule, 1_000_000).len(), 0);
        assert_eq!(apply(&sample(), &rule, 700_000).len(), 1);

        let mut played = SmartRule::new("Слушали");
        played.all.push(Condition::Played { min: 1, max: 0 });
        played.order = "played".into();
        played.descending = true;
        played.limit = Some(1);
        let found = apply(&sample(), &played, 300_000);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, 1);
    }
}
