//! Handing a task to Claude Code.

/// The argument for `claude`. The text goes through a Windows command line (and `cmd` when Claude is installed as
/// `claude.cmd`), so only characters that mean nothing there are kept. The words in front keep a task such as
/// "update" from being taken for a subcommand, and tell Claude that words may be misheard.
pub fn prompt(text: &str) -> Option<String> {
    let kept: String = text.chars().map(|c| if c.is_alphanumeric() || ".,?:;'-+/()ʻʼ‘’".contains(c) { c } else { ' ' }).collect();
    if !kept.contains(char::is_alphanumeric) {
        return None;
    }
    let words: Vec<&str> = kept.split_whitespace().collect();
    Some(format!("Ovozli topshiriq (nutqdan yozib olingan, ayrim so'zlar xato eshitilgan bo'lishi mumkin): {}", words.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_speech_drops_shell_syntax() {
        let p = prompt("Yangi  fayl och, o‘qib ber! \"&calc|%PATH%^<>\"\n").unwrap();
        assert!(p.ends_with("Yangi fayl och, o‘qib ber calc PATH"), "{p}");
    }

    #[test]
    fn nothing_said() {
        assert_eq!(prompt(" ... "), None);
    }
}
