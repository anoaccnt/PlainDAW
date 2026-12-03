//! Edits of the files' text, as the window makes them: a word changed, an option given, a line
//! added or taken out, and nothing else of the file touched (its spacing, its comments, the order
//! its writer gave its lines stay as they were).

/// A number as short as it reads (to a millionth): `0.75`, `2`, `0.333333`.
pub fn number(v: f64) -> String {
    let r = (v * 1e6).round() / 1e6;
    format!("{}", if r == 0.0 { 0.0 } else { r })
}

/// A file's lines, each with its end (the last may have none).
fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// What the file ends its lines with.
fn ending(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// The words of a line before its comment (`#` starting a word), as byte ranges.
fn spans(line: &str) -> Vec<(usize, usize)> {
    let body = line.trim_end_matches(['\n', '\r']);
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in body.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push((s, i));
            }
        } else if start.is_none() {
            if c == '#' {
                return out;
            }
            start = Some(i);
        }
    }
    if let Some(s) = start {
        out.push((s, body.len()));
    }
    out
}

/// Line `n` (from 1) rewritten by `f`, the rest as it was; none when there is no such line.
fn with_line(text: &str, n: usize, f: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    let all = lines(text);
    let line = all.get(n.checked_sub(1)?)?;
    let new = f(line)?;
    let mut out = String::with_capacity(text.len() + 16);
    for (k, l) in all.iter().enumerate() {
        out.push_str(if k == n - 1 { &new } else { l });
    }
    Some(out)
}

/// The words of line `n` (from 1), its comment left out.
pub fn words(text: &str, n: usize) -> Vec<String> {
    let Some(line) = lines(text).get(n.wrapping_sub(1)).copied() else { return Vec::new() };
    spans(line).into_iter().map(|(a, b)| line[a..b].to_string()).collect()
}

/// Line `n`'s word `k` (from 0) made `new`.
pub fn set_word(text: &str, n: usize, k: usize, new: &str) -> Option<String> {
    with_line(text, n, |line| {
        let (a, b) = *spans(line).get(k)?;
        Some(format!("{}{new}{}", &line[..a], &line[b..]))
    })
}

/// On a command's line, its options being the pairs of words from word `from` on (up to `as
/// NAME`, which ends a line that has it): the value after `key` made `value`, or (none) `key` and
/// its value taken out. An option not there is added after the others.
pub fn set_option(text: &str, n: usize, from: usize, key: &str, value: Option<&str>) -> Option<String> {
    with_line(text, n, |line| {
        let w = spans(line);
        let word = |k: usize| &line[w[k].0..w[k].1];
        // (`… as NAME` at the end of a line of five words or more)
        let end = if w.len() >= 5 && word(w.len() - 2) == "as" { w.len() - 2 } else { w.len() };
        if from > end {
            return None;
        }
        let at = (from..end).step_by(2).find(|&k| word(k) == key);
        Some(match (at, value) {
            (Some(k), Some(v)) if k + 1 < end => format!("{}{v}{}", &line[..w[k + 1].0], &line[w[k + 1].1..]),
            (Some(k), None) if k + 1 < end && k > 0 => format!("{}{}", &line[..w[k - 1].1], &line[w[k + 1].1..]),
            (Some(_), _) => return None,
            (None, Some(v)) => {
                let after = w[end - 1].1;
                format!("{} {key} {v}{}", &line[..after], &line[after..])
            }
            (None, None) => line.to_string(),
        })
    })
}

/// Line `n` taken out.
pub fn remove_line(text: &str, n: usize) -> Option<String> {
    with_line(text, n, |_| Some(String::new()))
}

/// A line put in after line `after` (0: before the first), ended as the file ends its lines.
pub fn insert_line(text: &str, after: usize, line: &str) -> String {
    let eol = ending(text);
    let all = lines(text);
    let after = after.min(all.len());
    let mut out = String::with_capacity(text.len() + line.len() + 2);
    for l in &all[..after] {
        out.push_str(l);
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(eol);
    }
    out.push_str(line);
    out.push_str(eol);
    for l in &all[after..] {
        out.push_str(l);
    }
    out
}

/// The number that starts at column `col` (from 1, in characters) of line `n` made `new`: a
/// knob's starting value, where the node's code says it is.
pub fn set_number_at(text: &str, n: usize, col: usize, new: &str) -> Option<String> {
    with_line(text, n, |line| {
        let start = line.char_indices().nth(col.checked_sub(1)?)?.0;
        let rest = &line[start..];
        let mut len = 0;
        let mut chars = rest.char_indices().peekable();
        // (a sign, perhaps apart from its number; digits and a point; an exponent)
        if let Some((_, '-')) = chars.peek() {
            chars.next();
            while let Some((_, ' ' | '\t')) = chars.peek() {
                chars.next();
            }
        }
        let mut digits = false;
        while let Some(&(i, c)) = chars.peek() {
            if c.is_ascii_digit() || c == '.' {
                digits |= c.is_ascii_digit();
                len = i + 1;
                chars.next();
            } else if (c == 'e' || c == 'E') && digits {
                let tail: String = rest[i + 1..].chars().take(2).collect();
                let mut t = tail.chars();
                let ok = match t.next() {
                    Some('+' | '-') => t.next().is_some_and(|d| d.is_ascii_digit()),
                    Some(d) => d.is_ascii_digit(),
                    None => false,
                };
                if !ok {
                    break;
                }
                chars.next();
                if let Some(&(_, '+' | '-')) = chars.peek() {
                    chars.next();
                }
                while let Some(&(j, d)) = chars.peek() {
                    if !d.is_ascii_digit() {
                        break;
                    }
                    len = j + 1;
                    chars.next();
                }
                break;
            } else {
                break;
            }
        }
        if !digits {
            return None;
        }
        Some(format!("{}{new}{}", &line[..start], &rest[len..]))
    })
}

/// The name that starts at column `col` (from 1, in characters) of line `n` made `new`: a knob of
/// choices' starting choice.
pub fn set_name_at(text: &str, n: usize, col: usize, new: &str) -> Option<String> {
    with_line(text, n, |line| {
        let start = line.char_indices().nth(col.checked_sub(1)?)?.0;
        let rest = &line[start..];
        let len = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
        if len == 0 {
            return None;
        }
        Some(format!("{}{new}{}", &line[..start], &rest[len..]))
    })
}

/// A command line written as the file writes its own: its time, then the rest at the column where
/// every timed line of the file starts its second word (when they all start it at one, and the
/// time fits before it), else after one space.
pub fn command_line(text: &str, time: &str, rest: &str) -> String {
    let mut column = None;
    for line in lines(text) {
        let w = spans(line);
        let (Some(&(a, b)), Some(&(c, _))) = (w.first(), w.get(1)) else { continue };
        if line[a..b].parse::<f64>().is_err() {
            continue;
        }
        let at = line[..c].chars().count();
        match column {
            None => column = Some(at),
            Some(k) if k == at => {}
            Some(_) => return format!("{time} {rest}"),
        }
    }
    match column {
        Some(k) if time.chars().count() < k => format!("{time:<k$}{rest}"),
        _ => format!("{time} {rest}"),
    }
}

/// Where a new command to `target` at `beat` goes, among its own, in time: after the last line
/// (from 1) of theirs at that beat or before, else just before the first of theirs, else after the
/// last line of all.
pub fn place_for(text: &str, target: &str, beat: f64) -> usize {
    let mut last_any = 0;
    let (mut before, mut first_own) = (None, None);
    for (k, line) in lines(text).iter().enumerate() {
        let w: Vec<&str> = spans(line).into_iter().map(|(a, b)| &line[a..b]).collect();
        if w.is_empty() {
            continue;
        }
        last_any = k + 1;
        let Ok(time) = w[0].parse::<f64>() else { continue };
        if w.get(1) == Some(&target) {
            first_own.get_or_insert(k);
            if time <= beat {
                before = Some(k + 1);
            }
        }
    }
    before.or(first_own).unwrap_or(last_any)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_written_in_the_files_columns() {
        let lined = "length 4\n0   kick note C2\n0.5 hat note C5\n";
        assert_eq!(command_line(lined, "1", "bass note B2"), "1   bass note B2");
        // (a time too long for the column, or a file not in columns: one space)
        assert_eq!(command_line(lined, "2.75", "echo feed"), "2.75 echo feed");
        assert_eq!(command_line("0 kick note C2\n0.5   hat note C5\n", "1", "bass"), "1 bass");
        assert_eq!(command_line("", "1", "bass"), "1 bass");
    }

    #[test]
    fn numbers_are_as_short_as_they_read() {
        assert_eq!(number(2.0), "2");
        assert_eq!(number(0.75), "0.75");
        assert_eq!(number(0.1 + 0.2), "0.3");
        assert_eq!(number(1.0 / 3.0), "0.333333");
        assert_eq!(number(-0.0000001), "0");
        assert_eq!(number(-12.5), "-12.5");
    }

    #[test]
    fn a_word_changes_and_nothing_else() {
        let text = "length 4\n0   kick note C2   # the one\n1.5 hat  note C5 vel 0.6\n";
        assert_eq!(set_word(text, 2, 0, "0.5").unwrap(), "length 4\n0.5   kick note C2   # the one\n1.5 hat  note C5 vel 0.6\n");
        assert_eq!(set_word(text, 3, 3, "D5").unwrap(), "length 4\n0   kick note C2   # the one\n1.5 hat  note D5 vel 0.6\n");
        assert_eq!(set_word(text, 2, 4, "x"), None); // (the comment is not a word)
        assert_eq!(set_word(text, 9, 0, "x"), None);
        assert_eq!(words(text, 2), vec!["0", "kick", "note", "C2"]);
        // A file whose lines end in CR LF keeps them.
        let crlf = "0 a note C4\r\n1 a note D4\r\n";
        assert_eq!(set_word(crlf, 2, 0, "2").unwrap(), "0 a note C4\r\n2 a note D4\r\n");
    }

    #[test]
    fn options_are_changed_given_and_taken_out() {
        let text = "0 lead note C4 vel 0.5 as a  # held\n0 beat play vel 0.8\n0 hat note C5\n";
        assert_eq!(set_option(text, 1, 4, "vel", Some("0.7")).unwrap().lines().next(), Some("0 lead note C4 vel 0.7 as a  # held"));
        assert_eq!(set_option(text, 1, 4, "len", Some("2")).unwrap().lines().next(), Some("0 lead note C4 vel 0.5 len 2 as a  # held"));
        assert_eq!(set_option(text, 1, 4, "vel", None).unwrap().lines().next(), Some("0 lead note C4 as a  # held"));
        assert_eq!(set_option(text, 2, 3, "vel", Some("0.5")).unwrap().lines().nth(1), Some("0 beat play vel 0.5"));
        assert_eq!(set_option(text, 2, 3, "vel", None).unwrap().lines().nth(1), Some("0 beat play"));
        assert_eq!(set_option(text, 3, 4, "len", Some("0.25")).unwrap().lines().nth(2), Some("0 hat note C5 len 0.25"));
        assert_eq!(set_option(text, 3, 4, "len", None).unwrap(), text);
    }

    #[test]
    fn lines_are_put_in_and_taken_out() {
        let text = "length 4\n0 kick note C2\n0.5 hat note C5";
        assert_eq!(remove_line(text, 2).unwrap(), "length 4\n0.5 hat note C5");
        assert_eq!(insert_line(text, 2, "1 kick note C2"), "length 4\n0 kick note C2\n1 kick note C2\n0.5 hat note C5");
        assert_eq!(insert_line(text, 3, "2 kick note C2"), "length 4\n0 kick note C2\n0.5 hat note C5\n2 kick note C2\n");
        assert_eq!(insert_line("", 0, "length 4"), "length 4\n");
        assert_eq!(insert_line("a\r\nb\r\n", 1, "c"), "a\r\nc\r\nb\r\n");
    }

    #[test]
    fn a_knob_of_choices_starts_at_another() {
        let text = "in notes\nknob wave sine | saw | square = saw  # shape\n";
        assert_eq!(set_name_at(text, 2, 33, "square").unwrap(), "in notes\nknob wave sine | saw | square = square  # shape\n");
        assert_eq!(set_name_at(text, 2, 32, "square"), None);
    }

    #[test]
    fn a_knob_starts_somewhere_else() {
        let text = "in notes\nknob cutoff 200 .. 12000 = 3000 hz  # bright\nknob bend -12 .. 12 = - 2\nknob t 0 .. 1 = 1e-3\n";
        let at = |n, col, v| set_number_at(text, n, col, v).unwrap().lines().nth(n - 1).unwrap().to_string();
        assert_eq!(at(2, 28, "1200"), "knob cutoff 200 .. 12000 = 1200 hz  # bright");
        assert_eq!(at(3, 23, "-3.5"), "knob bend -12 .. 12 = -3.5");
        assert_eq!(at(4, 17, "0.5"), "knob t 0 .. 1 = 0.5");
        assert_eq!(set_number_at(text, 2, 1, "1"), None); // (not a number there)
    }

    #[test]
    fn a_new_command_goes_among_its_own() {
        let text = "length 4\n0 kick note C2\n2 kick note C2\n0.5 hat note C5\n# end\n";
        assert_eq!(place_for(text, "kick", 1.0), 2);
        assert_eq!(place_for(text, "kick", 3.0), 3);
        assert_eq!(place_for(text, "hat", 0.0), 3); // (none before: just before its first)
        assert_eq!(place_for(text, "bass", 1.0), 4); // (none of its own: after the last command)
        assert_eq!(place_for("length 4\n", "kick", 0.0), 1);
    }
}
