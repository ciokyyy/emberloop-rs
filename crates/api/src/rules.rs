use std::path::Path;

pub const RULES_FILE: &str = "RULES.md";
pub const MAX_RULES: usize = 8192;
pub const TRUNCATED: &str = "[Rules truncated at 8 KiB]";

pub fn read(root: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(root.join(RULES_FILE)) {
        Ok(text) => Ok(truncate(&text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error),
    }
}

pub fn truncate(text: &str) -> String {
    if text.len() <= MAX_RULES {
        return text.to_string();
    }
    let end = (0..=MAX_RULES)
        .rev()
        .find(|end| text.is_char_boundary(*end))
        .unwrap_or(0);
    format!("{}\n{}", &text[..end], TRUNCATED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_over_8_kib_are_cut_at_a_character_boundary() {
        let exact = "a".repeat(MAX_RULES);
        assert_eq!(truncate(&exact), exact);

        let long = format!("{}é", "a".repeat(MAX_RULES - 1));
        let cut = truncate(&long);
        assert_eq!(cut, format!("{}\n{}", "a".repeat(MAX_RULES - 1), TRUNCATED));
    }

    #[test]
    fn a_missing_rules_file_adds_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()).unwrap(), "");
    }

    #[test]
    fn an_unreadable_rules_file_is_an_error_not_empty_rules() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(RULES_FILE), [0xff, 0xfe]).unwrap();
        assert_eq!(
            read(dir.path()).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }
}
