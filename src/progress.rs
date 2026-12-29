//! Reading the install engine's terminal output: its progress bars
//! (`progress_line` and `draw_install_status` in the Shell installer) become
//! a fraction and a stage name, and the colour codes are dropped.

/// The text without terminal escape codes (colours, cursor moves) and carriage returns.
pub fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // CSI: ESC [ ... final byte in @..~ ; anything else: drop ESC and the next char.
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            } else {
                chars.next();
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// From a progress line like `  ████░░░  45%  Configuration written`: (45, "Configuration written").
pub fn parse(line: &str) -> Option<(u32, String)> {
    let text = plain(line);
    let percent_at = text.find('%')?;
    let before = text[..percent_at].trim_end();
    let digits: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if digits.is_empty() {
        return None;
    }
    // A progress bar comes before the number, not words.
    let lead = before[..before.len() - digits.len()].trim();
    if !lead
        .chars()
        .all(|c| c == '█' || c == '░' || c == '|' || c == '[' || c == ']' || c == ' ')
    {
        return None;
    }
    let percent: u32 = digits.parse().ok()?;
    if percent > 100 {
        return None;
    }
    let label = text[percent_at + 1..].trim().to_string();
    Some((percent, label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_progress_lines() {
        let line = "  \x1b[38;5;45m██████████\x1b[38;5;240m░░░░\x1b[0m  \x1b[1m 45%\x1b[0m  \x1b[36mConfiguration written\x1b[0m";
        assert_eq!(parse(line), Some((45, "Configuration written".into())));
        assert_eq!(
            parse("  ░░░░░░  5%  Starting"),
            Some((5, "Starting".into()))
        );
        assert_eq!(parse("100%  Complete"), Some((100, "Complete".into())));
        assert_eq!(parse("copying path '/nix/store/x' 45% done"), None);
        assert_eq!(parse("no percent here"), None);
        assert_eq!(plain("\x1b[2K\rhello\x1b[0m"), "hello");
    }
}
