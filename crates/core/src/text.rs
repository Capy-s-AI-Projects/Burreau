//! Deriving titles and previews from a note's Markdown.

/// Longest title kept, in characters.
pub const TITLE_MAX: usize = 120;

/// The first non-blank line, with Markdown block markers and emphasis removed.
pub fn title_of(body: &str) -> String {
    let line = body
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    truncate(&plain_inline(strip_block_marker(line)), TITLE_MAX)
}

/// The text after the title line, as one plain line of at most `max` characters.
pub fn preview_of(body: &str, max: usize) -> String {
    let mut lines = body.lines().map(str::trim).skip_while(|l| l.is_empty());
    lines.next(); // the title
    let mut out = String::new();
    for line in lines {
        if line.is_empty() || line.starts_with("```") {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&plain_inline(strip_block_marker(line)));
        if out.chars().count() > max {
            break;
        }
    }
    truncate(
        out.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .as_str(),
        max,
    )
}

/// Any slice of Markdown as one plain line of at most `max` characters (code fences dropped).
pub fn plain_line(md: &str, max: usize) -> String {
    let parts: Vec<String> = md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("```"))
        .map(|l| plain_inline(strip_block_marker(l)))
        .collect();
    truncate(
        &parts
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        max,
    )
}

fn strip_block_marker(line: &str) -> &str {
    let mut l = line;
    loop {
        let before = l;
        l = l.trim_start_matches('#').trim_start();
        l = l.strip_prefix("> ").unwrap_or(l);
        for marker in [
            "- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "- ", "* ", "+ ",
        ] {
            if let Some(rest) = l.strip_prefix(marker) {
                l = rest;
                break;
            }
        }
        // "1. " / "12) "
        let digits = l.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && (l[digits..].starts_with(". ") || l[digits..].starts_with(") ")) {
            l = &l[digits + 2..];
        }
        if l == before {
            return l.trim();
        }
    }
}

fn plain_inline(s: &str) -> String {
    // Links: [text](url) → text.
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        match (after.find("]("), after.find(']')) {
            (Some(close), Some(first_close)) if close == first_close => {
                if let Some(end) = after[close + 2..].find(')') {
                    out.push_str(&rest[..open]);
                    out.push_str(&after[..close]);
                    rest = &after[close + 2 + end + 1..];
                    continue;
                }
                out.push_str(&rest[..=open]);
                rest = after;
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "")
        .replace("__", "")
        .replace('`', "")
        .replace("~~", "")
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut t: String = s.chars().take(max - 1).collect();
    t = t.trim_end().to_owned();
    t.push('…');
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(
            title_of("\n\n  Today I went to the zoo\nSaw pandas"),
            "Today I went to the zoo"
        );
        assert_eq!(title_of("# Groceries\n- eggs"), "Groceries");
        assert_eq!(
            title_of("- [ ] **Call** the [plumber](https://x.y)"),
            "Call the plumber"
        );
        assert_eq!(title_of("> 1. quoted list"), "quoted list");
        assert_eq!(title_of(""), "");
        let long = "word ".repeat(60);
        let t = title_of(&long);
        assert_eq!(t.chars().count(), TITLE_MAX);
        assert!(t.ends_with('…'));
    }

    #[test]
    fn previews() {
        let body = "Title\n\nSaw the **red** pandas.\n\n```\ncode fence\n```\n- they slept";
        assert_eq!(
            preview_of(body, 100),
            "Saw the red pandas. code fence they slept"
        );
        assert_eq!(preview_of("Only a title", 100), "");
        assert!(
            preview_of(&format!("T\n{}", "abc ".repeat(100)), 20)
                .chars()
                .count()
                <= 20
        );
    }
}
