//! Offline achievements tracker (adapted from Port Gellhorn, GPL-3.0-or-later).
//!
//! Before each Xbox Live achievement progress update the title asks
//! `XUserGetTokenAndSignatureAsync` (`modules::xuser`) for an auth token and
//! passes the HTTP method, URL, and JSON body. The body of a `POST` to
//! `https://achievements.xboxlive.com/users/<user>/achievements/<scid>/update`
//! lists each achievement update (`{"id":"12","percentComplete":100}`).
//! The highest percentage per achievement ID is persisted atomically in
//! `achievements.txt` beside `settings.ini`, and first-time 100% unlocks are
//! logged cleanly for the launcher and user.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

/// Filename stored beside `settings.ini`.
const FILE: &str = "achievements.txt";

/// Maximum body size accepted (real title payloads are a few hundred bytes).
pub(crate) const MOST_BODY: usize = 64 << 10;

/// Highest recorded percentage (0..=100) per achievement ID.
type Progress = BTreeMap<u32, u8>;

/// Cached progress loaded lazily from disk on first update.
static KEPT: Mutex<Option<Progress>> = Mutex::new(None);

/// Returns true when the token request is an Xbox Live achievement progress POST.
pub(crate) fn is_update(method: &str, url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    let Some(path) = url.strip_prefix("https://achievements.xboxlive.com/") else {
        return false;
    };
    method.eq_ignore_ascii_case("POST")
        && path.starts_with("users/")
        && path.contains("/achievements/")
        && path.ends_with("/update")
}

/// Parses an achievement update JSON body, merges any increased progress into
/// `achievements.txt` beside `settings.ini`, and logs newly unlocked IDs.
pub(crate) fn noted(body: &[u8]) {
    let Ok(body) = std::str::from_utf8(body) else { return };
    let moved = progress(body);
    if moved.is_empty() {
        tracing::debug!("achievements: an update with nothing read in it");
        return;
    }
    let path = crate::runtime::title().settings_file().with_file_name(FILE);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = kept.get_or_insert_with(|| read(&std::fs::read_to_string(&path).unwrap_or_default()));
    let Some(done) = merge(kept, &moved) else { return };
    let tmp = path.with_extension("txt.new");
    if let Err(e) = std::fs::write(&tmp, write(kept)).and_then(|()| std::fs::rename(&tmp, &path)) {
        tracing::warn!(error = %e, "achievements: {} not written", path.display());
    }
    if !done.is_empty() {
        let ids = done.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
        tracing::info!(
            "achievements: {ids} unlocked ({} of those reported at 100 %)",
            kept.values().filter(|&&p| p == 100).count()
        );
    }
}

/// Extracts `(id, percentComplete)` pairs from the `"achievements"` array in `body`.
fn progress(body: &str) -> Vec<(u32, u8)> {
    let Some((_, list)) = body.split_once("\"achievements\"") else {
        return Vec::new();
    };
    let list = list.split_once(']').map_or(list, |(list, _)| list);
    list.split('{')
        .skip(1)
        .filter_map(|object| {
            let object = object.split_once('}').map_or(object, |(object, _)| object);
            Some((number(object, "id")?, number(object, "percentComplete")?.min(100) as u8))
        })
        .collect()
}

/// Reads an integer (quoted or unquoted) after `"key":` in a flat JSON object.
fn number(object: &str, key: &str) -> Option<u32> {
    let rest = object
        .split_once(&format!("\"{key}\""))?
        .1
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())]
        .parse()
        .ok()
}

/// Merges `moved` into `kept`, keeping the highest percent per ID.
/// Returns `None` if nothing increased, else the IDs newly reaching 100%.
fn merge(kept: &mut Progress, moved: &[(u32, u8)]) -> Option<Vec<u32>> {
    let mut rose = false;
    let mut done = Vec::new();
    for &(id, percent) in moved {
        let was = kept.get(&id).copied();
        if was.is_none_or(|was| percent > was) {
            rose = true;
            kept.insert(id, percent);
            if percent == 100 {
                done.push(id);
            }
        }
    }
    rose.then_some(done)
}

fn read(text: &str) -> Progress {
    text.lines()
        .filter_map(|line| {
            let (id, percent) = line.split_once(char::is_whitespace)?;
            Some((id.parse().ok()?, percent.trim().parse::<u8>().ok()?.min(100)))
        })
        .collect()
}

fn write(kept: &Progress) -> String {
    let mut out = String::from("# Infinite: each achievement's number and the highest percent reported\n");
    for (id, percent) in kept {
        out.push_str(&format!("{id} {percent}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_update_and_only_it() {
        let url = "https://achievements.xboxlive.com/users/xuid(2533274800000000)/achievements/00000000-0000-0000-0000-000072a1d3f2/update";
        assert!(is_update("POST", url));
        assert!(is_update("post", &url.replace("xboxlive.com/", "XBOXLIVE.com/")));
        assert!(!is_update("GET", url));
        assert!(!is_update("POST", &url.replace("/update", "")));
        assert!(!is_update("POST", &url.replace("achievements.", "userpresence.")));
        assert!(!is_update("POST", &url.replace("https", "http")));
    }

    #[test]
    fn the_body_gives_ids_and_percentages() {
        let body = r#"{"action":"progressUpdate","serviceConfigId":"00000000-1234","titleId":"1923617778","userId":"2533274800000000","achievements":[{"id":"12","percentComplete":100},{"percentComplete":"40","id":3},{"id":"7"},{"id":"9","percentComplete":250}]}"#;
        assert_eq!(progress(body), [(12, 100), (3, 40), (9, 100)]);
        assert!(progress("{}").is_empty());
        assert!(progress("not json \"achievements\": [{").is_empty());
    }

    #[test]
    fn the_highest_is_kept_and_an_unlock_said_once() {
        let mut kept = read("# a note\n3 40\n12 100\nbad line\n");
        assert_eq!(kept, Progress::from([(3, 40), (12, 100)]));
        assert_eq!(merge(&mut kept, &[(12, 100), (3, 20)]), None, "nothing rose");
        assert_eq!(merge(&mut kept, &[(3, 100), (5, 10), (6, 100)]), Some(vec![3, 6]));
        assert_eq!(merge(&mut kept, &[(5, 60)]), Some(vec![]));
        assert_eq!(read(&write(&kept)), kept);
    }
}
