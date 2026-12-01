//! LRC text into the lines a panel shows.
//!
//! An LRC line starts with one or more times, `[mm:ss.xx]`, and may time
//! its words too, `<mm:ss.xx>` (the "enhanced" form). Tags such as
//! `[ar:Artist]` are not lines; `[offset:+500]` moves every time, in
//! milliseconds (a positive one makes the lines come earlier). Text with
//! no times at all is plain lyrics: its lines come without times.

use popamp_plugin_api::{Line, WordTime};

/// `mm:ss`, `mm:ss.x`, `mm:ss.xx` or `mm:ss.xxx`, in milliseconds.
fn time(tag: &str) -> Option<u64> {
    let (min, sec) = tag.split_once(':')?;
    let (whole, part) = sec.split_once('.').unwrap_or((sec, ""));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(min) || !digits(whole) || !(part.is_empty() || digits(part)) || part.len() > 3 {
        return None;
    }
    let frac: u64 = if part.is_empty() { 0 } else { part.parse::<u64>().ok()? * 10u64.pow(3 - part.len() as u32) };
    Some(min.parse::<u64>().ok()? * 60_000 + whole.parse::<u64>().ok()? * 1000 + frac)
}

/// The times at the start of `line` and the rest of it.
fn leading_times(mut line: &str) -> (Vec<u64>, &str) {
    let mut times = Vec::new();
    while let Some(rest) = line.strip_prefix('[') {
        let Some((tag, after)) = rest.split_once(']') else { break };
        let Some(t) = time(tag) else { break };
        times.push(t);
        line = after;
    }
    (times, line)
}

/// `[offset:±ms]` among the tags, if any.
fn offset(text: &str) -> i64 {
    text.lines().filter_map(|l| l.trim().strip_prefix("[offset:")?.strip_suffix(']')?.trim().parse::<i64>().ok()).next().unwrap_or(0)
}

/// The words of an enhanced line and when each is sung: `body` without
/// the `<mm:ss.xx>` marks. The player lights as many characters as the
/// words sung so far are long, so each word runs to where the next
/// begins (its space with it), the first from the line's start, and the
/// lengths add up to the line's.
fn words(body: &str, shift: &dyn Fn(u64) -> u64) -> (String, Vec<WordTime>) {
    let mut text = String::new();
    let mut marks: Vec<(usize, u64)> = Vec::new();
    let mut rest = body;
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>').map(|c| open + c) else { break };
        text.push_str(&rest[..open]);
        match time(&rest[open + 1..close]) {
            Some(at) => marks.push((text.chars().count(), shift(at))),
            None => text.push_str(&rest[open..=close]),
        }
        rest = &rest[close + 1..];
    }
    text.push_str(rest);
    let lead = text.chars().take_while(|c| c.is_whitespace()).count();
    let text = text.trim().to_string();
    let end = text.chars().count();
    let at = |i: usize| match i {
        0 => 0,
        _ => marks.get(i).map_or(end, |m| m.0.saturating_sub(lead).min(end)),
    };
    let words = (0..marks.len()).map(|i| WordTime { at_ms: marks[i].1, len: (at(i + 1) - at(i).min(at(i + 1))) as u32 }).collect();
    (text, words)
}

/// The lines of `text`: timed and in time order when it has any times,
/// else every line of it as plain text. Empty lines are kept: they are
/// the pauses between verses.
pub fn parse(text: &str) -> Vec<Line> {
    let shift_by = offset(text);
    let shift = move |t: u64| t.saturating_add_signed(-shift_by);
    let mut timed: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let (times, body) = leading_times(raw.trim());
        for &at in &times {
            let (text, words) = words(body, &shift);
            timed.push(Line { text, at_ms: Some(shift(at)), words });
        }
    }
    if timed.is_empty() {
        return plain(text);
    }
    timed.sort_by_key(|l| l.at_ms);
    timed
}

/// Every line of plain lyrics, none of them timed, with the blank lines
/// at either end left out.
pub fn plain(text: &str) -> Vec<Line> {
    let lines: Vec<&str> = text.trim().lines().map(str::trim).collect();
    lines.into_iter().map(|t| Line { text: t.to_string(), at_ms: None, words: Vec::new() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(lines: &[Line]) -> Vec<(Option<u64>, &str)> {
        lines.iter().map(|l| (l.at_ms, l.text.as_str())).collect()
    }

    #[test]
    fn times_are_read_with_any_number_of_decimals() {
        assert_eq!(
            [time("01:02.5"), time("01:02.50"), time("01:02.500"), time("1:02")],
            [Some(62_500), Some(62_500), Some(62_500), Some(62_000)]
        );
        assert_eq!([time("ar:Abba"), time("01:02.1234"), time("x1:02")], [None, None, None]);
    }

    #[test]
    fn timed_lines_come_in_time_order_without_the_tags() {
        let text = "[ar:Someone]\n[ti:Song]\n[00:12.00]First\n[00:05.50]Intro\n\n[00:20.00]\n[00:21.00] Last ";
        let lines = parse(text);
        assert_eq!(shown(&lines), [(Some(5_500), "Intro"), (Some(12_000), "First"), (Some(20_000), ""), (Some(21_000), "Last")]);
    }

    #[test]
    fn a_line_with_several_times_is_sung_at_each() {
        let lines = parse("[00:10.00][01:10.00]Chorus\n[00:40.00]Verse");
        assert_eq!(shown(&lines), [(Some(10_000), "Chorus"), (Some(40_000), "Verse"), (Some(70_000), "Chorus")]);
    }

    #[test]
    fn the_offset_moves_every_time_earlier() {
        let lines = parse("[offset:+500]\n[00:10.00]Line");
        assert_eq!(lines[0].at_ms, Some(9_500));
        assert_eq!(parse("[offset:-250]\n[00:10.00]Line")[0].at_ms, Some(10_250));
    }

    #[test]
    fn text_without_times_is_plain_lyrics() {
        let lines = parse("\n\nLook at the stars\n\nLook how they shine\n\n");
        assert_eq!(shown(&lines), [(None, "Look at the stars"), (None, ""), (None, "Look how they shine")]);
    }

    #[test]
    fn words_before_the_first_mark_go_with_the_first_word() {
        let lines = parse("[00:10.00]Hey <00:11.00>you");
        let words: Vec<(u64, u32)> = lines[0].words.iter().map(|w| (w.at_ms, w.len)).collect();
        assert_eq!((lines[0].text.as_str(), words), ("Hey you", vec![(11_000, 7)]));
    }

    #[test]
    fn enhanced_lines_time_each_word_and_lose_the_marks() {
        let lines = parse("[00:10.00]<00:10.00>One <00:10.50>more <00:11.20>time");
        assert_eq!(lines[0].text, "One more time");
        let words: Vec<(u64, u32)> = lines[0].words.iter().map(|w| (w.at_ms, w.len)).collect();
        assert_eq!(words, [(10_000, 4), (10_500, 5), (11_200, 4)]);
    }
}
