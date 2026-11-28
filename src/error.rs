//! Mistakes in a project, said where they are: `file:line:col: what is wrong`.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct Diag {
    /// The file, as the project names it ("nodes/bass.node"); empty when it is not about a file.
    pub file: String,
    /// 1-based; 0 when it is not about a line.
    pub line: usize,
    pub col: usize,
    pub message: String,
}

impl Diag {
    pub fn new(message: impl Into<String>) -> Self {
        Diag { file: String::new(), line: 0, col: 0, message: message.into() }
    }

    pub fn at(file: &str, line: usize, col: usize, message: impl Into<String>) -> Self {
        Diag { file: file.to_string(), line, col, message: message.into() }
    }

    pub fn in_file(mut self, file: &str) -> Self {
        if self.file.is_empty() {
            self.file = file.to_string();
        }
        self
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.file.is_empty(), self.line) {
            (true, _) => write!(f, "{}", self.message),
            (false, 0) => write!(f, "{}: {}", self.file, self.message),
            (false, _) => write!(f, "{}:{}:{}: {}", self.file, self.line, self.col, self.message),
        }
    }
}

impl std::error::Error for Diag {}

pub type Result<T> = std::result::Result<T, Diag>;

/// The names closest to `wanted`, for "did you mean": by edit distance, at most three.
pub fn closest<'a>(wanted: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let w = wanted.to_lowercase();
    let mut scored: Vec<(usize, bool, usize, usize, String)> = names
        .into_iter()
        .filter_map(|n| {
            let l = n.to_lowercase();
            let mut d = distance(&w, &l);
            // One starting the other (`vel` for `velocity`) is close, however long the rest.
            let prefix = w.len().min(l.len()) >= 2 && (w.starts_with(&l) || l.starts_with(&w));
            if prefix {
                d = d.min(1);
            } else if d > (l.len().max(w.len()) / 2).max(1) {
                return None;
            }
            let common = w.chars().zip(l.chars()).take_while(|(a, b)| a == b).count();
            Some((d, !prefix, usize::MAX - common, l.len().abs_diff(w.len()), n.to_string()))
        })
        .collect();
    scored.sort();
    scored.dedup();
    scored.into_iter().take(3).map(|s| s.4).collect()
}

/// " Did you mean `a` or `b`?" or nothing.
pub fn did_you_mean<'a>(wanted: &str, names: impl IntoIterator<Item = &'a str>) -> String {
    let near = closest(wanted, names);
    match near.len() {
        0 => String::new(),
        1 => format!(" Did you mean `{}`?", near[0]),
        _ => {
            let quoted: Vec<String> = near.iter().map(|n| format!("`{n}`")).collect();
            let (last, rest) = quoted.split_last().unwrap();
            format!(" Did you mean {} or {}?", rest.join(", "), last)
        }
    }
}

/// Edits from one to the other: a letter added, left out or changed, or two side by side swapped
/// (`kye` for `key` is one).
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let change = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + change);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_where() {
        assert_eq!(Diag::at("nodes/a.node", 3, 5, "bad").to_string(), "nodes/a.node:3:5: bad");
        assert_eq!(Diag::new("bad").in_file("graph").to_string(), "graph: bad");
    }

    #[test]
    fn suggests_close_names() {
        assert_eq!(did_you_mean("cutof", ["cutoff", "release", "q"]), " Did you mean `cutoff`?");
        assert_eq!(did_you_mean("zzzz", ["cutoff"]), "");
        assert_eq!(did_you_mean("velocity", ["vel", "len"]), " Did you mean `vel`?");
        assert_eq!(closest("sinn", ["sign", "sine", "sin", "min"])[0], "sin");
        assert_eq!(did_you_mean("kye", ["key", "kick"]), " Did you mean `key`?"); // (two letters swapped: one slip)
        assert_eq!(closest("kye", ["keys", "key"])[0], "key");
    }
}
