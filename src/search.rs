//! What to ask the lyrics sites for a track, and what their answers say.
//!
//! LRCLIB (lrclib.net) is asked first: `/api/get` with the artist, title,
//! album and length finds the exact track; when it has none, `/api/search`
//! by artist and title finds the same song on another album or of another
//! length. lyrics.ovh, which has plain text only, is asked last.

use popamp_plugin_api::NowPlaying;
use serde::Deserialize;

/// The track as the sites are asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub artist: String,
    pub title: String,
    pub album: String,
    /// Its length in whole seconds; 0 when not known.
    pub secs: u64,
}

impl Query {
    /// The track's artist and title; for a station, from what it says it
    /// plays, `Artist - Title`. None without both.
    pub fn of(t: &NowPlaying) -> Option<Query> {
        let tag = |v: &Option<String>| v.as_deref().unwrap_or("").trim().to_string();
        let (mut artist, mut title) = (tag(&t.artist), tag(&t.title));
        if t.stream || artist.is_empty() {
            if let Some((a, b)) = t.stream_title.as_deref().unwrap_or(&title).split_once(" - ") {
                (artist, title) = (a.trim().to_string(), b.trim().to_string());
            }
        }
        let secs = if t.stream { 0 } else { t.length_ms.unwrap_or(0).div_ceil(1000) };
        let album = if t.stream { String::new() } else { tag(&t.album) };
        (!artist.is_empty() && !title.is_empty()).then_some(Query { artist, title, album, secs })
    }

    /// The URLs to ask, in order.
    pub fn urls(&self) -> [(Site, String); 3] {
        let (a, t) = (encode(&self.artist), encode(&self.title));
        let mut get = format!("https://lrclib.net/api/get?artist_name={a}&track_name={t}");
        if !self.album.is_empty() {
            get += &format!("&album_name={}", encode(&self.album));
        }
        if self.secs > 0 {
            get += &format!("&duration={}", self.secs);
        }
        [
            (Site::LrclibGet, get),
            (Site::LrclibSearch, format!("https://lrclib.net/api/search?artist_name={a}&track_name={t}")),
            (Site::Ovh, format!("https://api.lyrics.ovh/v1/{}/{}", encode_path(&self.artist), encode_path(&self.title))),
        ]
    }
}

/// Which site, and which of LRCLIB's questions, an answer is to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    LrclibGet,
    LrclibSearch,
    Ovh,
}

impl Site {
    /// What the panel says the lyrics came from.
    pub fn name(self) -> &'static str {
        match self {
            Site::LrclibGet | Site::LrclibSearch => "LRCLIB",
            Site::Ovh => "lyrics.ovh",
        }
    }
}

/// What an answer gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// LRC text, with times.
    Timed(String),
    Plain(String),
    /// The site knows the track and that it has no words.
    Instrumental,
    /// Not there; the next site is asked.
    Nothing,
}

#[derive(Deserialize)]
struct Lrclib {
    #[serde(default, rename = "syncedLyrics")]
    synced: Option<String>,
    #[serde(default, rename = "plainLyrics")]
    plain: Option<String>,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    duration: Option<f64>,
}

impl Lrclib {
    fn found(self) -> Found {
        let some = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
        match (some(self.synced), some(self.plain)) {
            (Some(lrc), _) => Found::Timed(lrc),
            (None, Some(text)) => Found::Plain(text),
            (None, None) if self.instrumental => Found::Instrumental,
            (None, None) => Found::Nothing,
        }
    }
}

#[derive(Deserialize)]
struct Ovh {
    #[serde(default)]
    lyrics: String,
}

/// What the answer of `site` to `q` with `status` and `body` gave. A
/// search picks timed lyrics before plain ones, and of those the length
/// nearest the track's.
pub fn read(site: Site, q: &Query, status: u16, body: &str) -> Found {
    if status != 200 {
        return Found::Nothing;
    }
    match site {
        Site::LrclibGet => serde_json::from_str::<Lrclib>(body).map_or(Found::Nothing, Lrclib::found),
        Site::LrclibSearch => {
            let Ok(mut all) = serde_json::from_str::<Vec<Lrclib>>(body) else { return Found::Nothing };
            let off = |l: &Lrclib| l.duration.map_or(u64::MAX, |d| (d.round() as u64).abs_diff(q.secs));
            all.sort_by_key(|l| (l.synced.as_deref().is_none_or(|s| s.trim().is_empty()), off(l)));
            all.into_iter().map(Lrclib::found).find(|f| *f != Found::Nothing).unwrap_or(Found::Nothing)
        }
        Site::Ovh => match serde_json::from_str::<Ovh>(body) {
            Ok(o) if !o.lyrics.trim().is_empty() => Found::Plain(o.lyrics.replace("\r\n", "\n")),
            _ => Found::Nothing,
        },
    }
}

/// `s` for a URL's query: letters, digits and `-_.~` as they are, the
/// rest as `%XX` of its UTF-8 bytes.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// `s` as one part of a URL's path; a `/` or `.` alone would change the
/// path, so the dots are encoded too.
fn encode_path(s: &str) -> String {
    encode(s).replace('.', "%2E")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(artist: &str, title: &str) -> NowPlaying {
        NowPlaying {
            artist: Some(artist.into()),
            title: Some(title.into()),
            album: Some("Discovery".into()),
            length_ms: Some(320_100),
            ..NowPlaying::default()
        }
    }

    #[test]
    fn a_track_asks_for_its_artist_title_album_and_length() {
        let q = Query::of(&track("Daft Punk", "One More Time")).unwrap();
        let [(s1, get), (s2, search), (s3, ovh)] = q.urls();
        assert_eq!((s1, s2, s3), (Site::LrclibGet, Site::LrclibSearch, Site::Ovh));
        assert_eq!(
            get,
            "https://lrclib.net/api/get?artist_name=Daft%20Punk&track_name=One%20More%20Time&album_name=Discovery&duration=321"
        );
        assert_eq!(search, "https://lrclib.net/api/search?artist_name=Daft%20Punk&track_name=One%20More%20Time");
        assert_eq!(ovh, "https://api.lyrics.ovh/v1/Daft%20Punk/One%20More%20Time");
    }

    #[test]
    fn letters_of_any_language_and_slashes_are_encoded() {
        assert_eq!(encode("Кино/AC"), "%D0%9A%D0%B8%D0%BD%D0%BE%2FAC");
        assert_eq!(encode_path("Mr. Big"), "Mr%2E%20Big");
    }

    #[test]
    fn a_station_is_asked_for_what_it_says_it_plays() {
        let t = NowPlaying {
            stream: true,
            title: Some("Radio X".into()),
            stream_title: Some("Moby - Porcelain".into()),
            ..NowPlaying::default()
        };
        let q = Query::of(&t).unwrap();
        assert_eq!((q.artist.as_str(), q.title.as_str(), q.album.as_str(), q.secs), ("Moby", "Porcelain", "", 0));
        assert_eq!(Query::of(&NowPlaying { stream_title: Some("Just a jingle".into()), ..t }), None);
    }

    #[test]
    fn a_track_without_artist_tag_may_have_both_in_its_title() {
        let t = NowPlaying { title: Some("Moby - Porcelain".into()), ..NowPlaying::default() };
        assert_eq!(Query::of(&t).map(|q| q.artist), Some("Moby".into()));
        assert_eq!(Query::of(&NowPlaying { title: Some("Untitled".into()), ..NowPlaying::default() }), None);
    }

    #[test]
    fn lrclib_gives_timed_lyrics_before_plain_ones() {
        let q = Query::of(&track("A", "B")).unwrap();
        let both = r#"{"syncedLyrics":"[00:01.00]x","plainLyrics":"x","instrumental":false}"#;
        assert_eq!(read(Site::LrclibGet, &q, 200, both), Found::Timed("[00:01.00]x".into()));
        let plain = r#"{"syncedLyrics":null,"plainLyrics":"x","instrumental":false}"#;
        assert_eq!(read(Site::LrclibGet, &q, 200, plain), Found::Plain("x".into()));
        let none = r#"{"syncedLyrics":null,"plainLyrics":null,"instrumental":true}"#;
        assert_eq!(read(Site::LrclibGet, &q, 200, none), Found::Instrumental);
        assert_eq!(read(Site::LrclibGet, &q, 404, r#"{"message":"not found"}"#), Found::Nothing);
    }

    #[test]
    fn a_search_takes_timed_lyrics_of_the_nearest_length() {
        let q = Query::of(&track("A", "B")).unwrap();
        let body = r#"[
            {"plainLyrics":"plain","duration":321},
            {"syncedLyrics":"[00:01.00]far","duration":200},
            {"syncedLyrics":"[00:01.00]near","duration":318}
        ]"#;
        assert_eq!(read(Site::LrclibSearch, &q, 200, body), Found::Timed("[00:01.00]near".into()));
        assert_eq!(read(Site::LrclibSearch, &q, 200, "[]"), Found::Nothing);
    }

    #[test]
    fn lyrics_ovh_gives_plain_text() {
        let q = Query::of(&track("A", "B")).unwrap();
        assert_eq!(read(Site::Ovh, &q, 200, r#"{"lyrics":"one\r\ntwo"}"#), Found::Plain("one\ntwo".into()));
        assert_eq!(read(Site::Ovh, &q, 404, r#"{"error":"No lyrics found"}"#), Found::Nothing);
        assert_eq!(read(Site::Ovh, &q, 200, r#"{"lyrics":""}"#), Found::Nothing);
    }
}
