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
        // U+FFFD: older engines drew the bar with `tr`, which broke the characters.
        .all(|c| matches!(c, '█' | '░' | '|' | '[' | ']' | ' ' | '\u{FFFD}'))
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

/// What one line of the engine's output means for the progress page.
#[derive(Debug, PartialEq)]
pub enum Line {
    /// A progress bar: the percentage and the stage name.
    Progress(u32, String),
    /// `✓  Disk partitioned`: a step that finished.
    Done(String),
    /// `·  Preparing target disk…`: the step running now.
    Step(String),
    /// `⚠  ...`
    Warning(String),
    /// `✗  ...`
    Error(String),
    /// Anything else (command output, the boxed header): for the details only.
    Other,
}

/// Sorts one line of the engine's output into a [`Line`].
pub fn classify(line: &str) -> Line {
    if let Some((percent, stage)) = parse(line) {
        return Line::Progress(percent, stage);
    }
    let text = plain(line);
    let text = text.trim();
    let mut chars = text.chars();
    let marker = chars.next();
    let rest = chars.as_str().trim().to_string();
    if rest.is_empty() {
        return Line::Other;
    }
    match marker {
        Some('✓') => Line::Done(rest),
        Some('·') => {
            let step = rest.trim_end_matches('…').trim_end_matches("...").trim_end();
            Line::Step(step.to_string())
        }
        Some('⚠') => Line::Warning(rest),
        Some('✗') => Line::Error(rest),
        _ => Line::Other,
    }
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
        // What tr made of the bar on older engines.
        assert_eq!(
            parse("  \u{FFFD}\u{FFFD}\u{FFFD}   32%  Target mounted"),
            Some((32, "Target mounted".into()))
        );
    }

    #[test]
    fn sorts_lines() {
        assert_eq!(
            classify("  \x1b[32m✓\x1b[0m  Disk partitioned"),
            Line::Done("Disk partitioned".into())
        );
        assert_eq!(
            classify("  ·  Preparing target disk…"),
            Line::Step("Preparing target disk".into())
        );
        assert_eq!(classify("  ⚠  Slow mirror"), Line::Warning("Slow mirror".into()));
        assert_eq!(classify("  ✗  No disk"), Line::Error("No disk".into()));
        assert_eq!(classify("  ░░░  5%  Starting"), Line::Progress(5, "Starting".into()));
        assert_eq!(classify("  │  ABORA OS  ▸  Installing v4.2.5   │"), Line::Other);
        assert_eq!(classify("[batch] Starting Abora OS installation"), Line::Other);
        assert_eq!(classify("  ·"), Line::Other);
        assert_eq!(classify(""), Line::Other);
    }
}
