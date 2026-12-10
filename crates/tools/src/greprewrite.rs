use std::path::Path;

pub fn rg_on_path() -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| Path::new(&dir.join("rg")).is_file())
    })
}

struct Word {
    raw: String,
    value: String,
    redirect: bool,
    dollar: bool,
}

struct Segment {
    start: usize,
    end: usize,
    piped: bool,
    words: Vec<Word>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Basic,
    Extended,
    Fixed,
}

pub fn rewrite(command: &str) -> Option<String> {
    let mut out = String::new();
    let mut last = 0;
    for segment in split(command)? {
        if let Some(rg) = translate(&segment) {
            out.push_str(&command[last..segment.start]);
            out.push_str(&rg);
            last = segment.end;
        }
    }
    if last == 0 {
        return None;
    }
    out.push_str(&command[last..]);
    Some(out)
}

fn current(word: &mut Option<(usize, Word)>, at: usize) -> &mut Word {
    &mut word
        .get_or_insert_with(|| {
            let blank = Word {
                raw: String::new(),
                value: String::new(),
                redirect: false,
                dollar: false,
            };
            (at, blank)
        })
        .1
}

fn split(command: &str) -> Option<Vec<Segment>> {
    let chars: Vec<(usize, char)> = command.char_indices().collect();
    let mut segments = Vec::new();
    let mut words: Vec<Word> = Vec::new();
    let mut piped = false;
    let mut first = 0;
    let mut word: Option<(usize, Word)> = None;
    let mut quote = ' ';
    let mut i = 0;
    let finish_word =
        |word: &mut Option<(usize, Word)>, words: &mut Vec<Word>, first: &mut usize| {
            if let Some((start, w)) = word.take() {
                if words.is_empty() {
                    *first = start;
                }
                words.push(w);
            }
        };
    macro_rules! close_segment {
        ($end:expr) => {
            finish_word(&mut word, &mut words, &mut first);
            if !words.is_empty() {
                segments.push(Segment {
                    start: first,
                    end: $end,
                    piped,
                    words: std::mem::take(&mut words),
                });
            }
        };
    }
    let mut word_end = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        let next = chars.get(i + 1).map(|&(_, n)| n);
        match (quote, c) {
            ('\'', '\'') => quote = ' ',
            ('\'', _) => current(&mut word, at).value.push(c),
            ('"', '"') => quote = ' ',
            ('"', '`') => return None,
            ('"', '$') => {
                let wd = current(&mut word, at);
                wd.dollar = true;
                wd.value.push(c);
            }
            ('"', '\\') if matches!(next, Some('"' | '\\' | '$' | '`')) => {
                i += 1;
                current(&mut word, at).value.push(next?);
            }
            ('"', _) => current(&mut word, at).value.push(c),
            (_, '\'' | '"') => {
                current(&mut word, at);
                quote = c;
            }
            (_, '\\') => {
                i += 1;
                current(&mut word, at).value.push(next?);
            }
            (_, '`' | '(' | ')') => return None,
            (_, '#') if word.is_none() => return None,
            (_, ' ' | '\t') => {
                finish_word(&mut word, &mut words, &mut first);
            }
            (_, '\n' | ';') => {
                close_segment!(word_end);
                piped = false;
            }
            (_, '|') => {
                close_segment!(word_end);
                piped = next != Some('|');
                if next == Some('|') {
                    i += 1;
                }
            }
            (_, '&')
                if word
                    .as_ref()
                    .is_some_and(|(_, word)| word.raw.ends_with('>')) =>
            {
                current(&mut word, at).value.push(c);
            }
            (_, '&') if next == Some('&') => {
                i += 1;
                close_segment!(word_end);
                piped = false;
            }
            (_, '&') => return None,
            (_, '<' | '>') => {
                let wd = current(&mut word, at);
                wd.redirect = true;
                wd.value.push(c);
            }
            (_, '$') => {
                let wd = current(&mut word, at);
                wd.dollar = true;
                wd.value.push(c);
            }
            _ => current(&mut word, at).value.push(c),
        }
        if let Some((start, wd)) = word.as_mut() {
            word_end = chars
                .get(i)
                .map_or(command.len(), |&(a, ch)| a + ch.len_utf8());
            wd.raw = command[*start..word_end].to_string();
        }
        i += 1;
    }
    if quote != ' ' {
        return None;
    }
    close_segment!(word_end);
    Some(segments)
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn is_count(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

struct Parsed {
    flags: Vec<String>,
    patterns: Vec<String>,
    mode: Mode,
    recursive: bool,
}

impl Parsed {
    fn long_option(&mut self, name: &str, value: Option<&str>) -> Option<()> {
        let flag = |text: &str| vec![text.to_string()];
        let added = match (name, value) {
            ("recursive" | "dereference-recursive", None) => {
                self.recursive = true;
                Vec::new()
            }
            ("ignore-case", None) => flag("-i"),
            ("invert-match", None) => flag("-v"),
            ("word-regexp", None) => flag("-w"),
            ("line-regexp", None) => flag("-x"),
            ("count", None) => vec!["-c".into(), "--include-zero".into()],
            ("files-with-matches", None) => flag("-l"),
            ("files-without-match", None) => flag("--files-without-match"),
            ("only-matching", None) => flag("-o"),
            ("line-number", None) => flag("-n"),
            ("no-filename", None) => flag("-I"),
            ("with-filename", None) => flag("-H"),
            ("quiet" | "silent", None) => flag("-q"),
            ("no-messages", None) => flag("--no-messages"),
            ("text", None) => flag("-a"),
            ("extended-regexp", None) => self.set_mode(Mode::Extended),
            ("fixed-strings", None) => self.set_mode(Mode::Fixed),
            ("basic-regexp", None) => self.set_mode(Mode::Basic),
            ("regexp", Some(p)) => {
                self.patterns.push(p.to_string());
                Vec::new()
            }
            ("include", Some(g)) => vec!["-g".into(), quote(g)],
            ("exclude" | "exclude-dir", Some(g)) => vec!["-g".into(), quote(&format!("!{g}"))],
            ("max-count", Some(n)) if is_count(n) => flag(&format!("-m {n}")),
            ("after-context", Some(n)) if is_count(n) => flag(&format!("-A {n}")),
            ("before-context", Some(n)) if is_count(n) => flag(&format!("-B {n}")),
            ("context", Some(n)) if is_count(n) => flag(&format!("-C {n}")),
            _ => return None,
        };
        self.flags.extend(added);
        Some(())
    }

    fn set_mode(&mut self, mode: Mode) -> Vec<String> {
        self.mode = mode;
        Vec::new()
    }

    fn short_options(&mut self, cluster: &str, words: &mut std::slice::Iter<Word>) -> Option<()> {
        let chars: Vec<char> = cluster.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            match c {
                'n' | 'i' | 'v' | 'w' | 'x' | 'l' | 'o' | 'q' | 'H' | 'a' => {
                    self.flags.push(format!("-{c}"))
                }
                'c' => self.flags.extend(["-c".into(), "--include-zero".into()]),
                'L' => self.flags.push("--files-without-match".into()),
                's' => self.flags.push("--no-messages".into()),
                'h' => self.flags.push("-I".into()),
                'r' | 'R' => self.recursive = true,
                'I' => {}
                'E' => self.mode = Mode::Extended,
                'F' => self.mode = Mode::Fixed,
                'G' => self.mode = Mode::Basic,
                'e' | 'A' | 'B' | 'C' | 'm' => {
                    let arg: String = if i + 1 < chars.len() {
                        chars[i + 1..].iter().collect()
                    } else {
                        words.next()?.value.clone()
                    };
                    return self.argument_option(c, arg);
                }
                _ => return None,
            }
        }
        Some(())
    }

    fn argument_option(&mut self, c: char, arg: String) -> Option<()> {
        if c == 'e' {
            self.patterns.push(arg);
        } else if is_count(&arg) {
            self.flags.push(format!("-{c} {arg}"));
        } else {
            return None;
        }
        Some(())
    }
}

fn translate(segment: &Segment) -> Option<String> {
    let first = segment.words.first()?;
    let mut parsed = Parsed {
        flags: Vec::new(),
        patterns: Vec::new(),
        mode: match first.raw.as_str() {
            "grep" => Mode::Basic,
            "egrep" => Mode::Extended,
            "fgrep" => Mode::Fixed,
            _ => return None,
        },
        recursive: false,
    };
    let mut positional: Vec<&Word> = Vec::new();
    let mut tail: Vec<&str> = Vec::new();
    let mut options_done = false;
    let mut words = segment.words[1..].iter();
    while let Some(word) = words.next() {
        if word.dollar {
            return None;
        }
        if word.redirect {
            if !matches!(word.raw.as_str(), "2>&1" | "2>/dev/null" | ">/dev/null") {
                return None;
            }
            tail.push(&word.raw);
            continue;
        }
        let text = word.value.as_str();
        if options_done || text == "-" || !text.starts_with('-') {
            positional.push(word);
        } else if text == "--" {
            options_done = true;
        } else if let Some(long) = text.strip_prefix("--") {
            let (name, value) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (long, None),
            };
            parsed.long_option(name, value)?;
        } else {
            parsed.short_options(&text[1..], &mut words)?;
        }
    }
    if parsed.patterns.is_empty() {
        parsed.patterns.push(positional.first()?.value.clone());
        positional.remove(0);
    }
    if positional.iter().any(|w| w.dollar || w.redirect) {
        return None;
    }
    if positional.is_empty() && segment.piped == parsed.recursive {
        return None;
    }
    render(parsed, &positional, &tail)
}

fn render(parsed: Parsed, positional: &[&Word], tail: &[&str]) -> Option<String> {
    let mut out = String::from("rg");
    for flag in parsed.flags {
        out.push(' ');
        out.push_str(&flag);
    }
    if parsed.mode == Mode::Fixed {
        out.push_str(" -F");
    }
    for pattern in parsed.patterns {
        let pattern = match parsed.mode {
            Mode::Fixed => pattern,
            _ => convert(&pattern, parsed.mode == Mode::Basic)?,
        };
        out.push_str(" -e ");
        out.push_str(&quote(&pattern));
    }
    if positional.iter().any(|w| w.raw.starts_with('-')) {
        out.push_str(" --");
    }
    for path in positional {
        out.push(' ');
        out.push_str(&path.raw);
    }
    for redirect in tail {
        out.push(' ');
        out.push_str(redirect);
    }
    Some(out)
}

fn convert(pattern: &str, basic: bool) -> Option<String> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut start = true;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        let mut next_start = false;
        match c {
            '\\' => {
                let n = *chars.get(i)?;
                i += 1;
                match n {
                    '<' | '>' => out.push_str("\\b"),
                    '1'..='9' => return None,
                    '|' | '(' | ')' | '{' | '}' | '+' | '?' if basic => {
                        out.push(n);
                        next_start = matches!(n, '(' | '|');
                    }
                    _ => {
                        out.push('\\');
                        out.push(n);
                    }
                }
            }
            '[' => {
                out.push('[');
                if chars.get(i) == Some(&'^') {
                    out.push('^');
                    i += 1;
                }
                if chars.get(i) == Some(&']') {
                    out.push_str("\\]");
                    i += 1;
                }
                loop {
                    let b = *chars.get(i)?;
                    i += 1;
                    match b {
                        ']' => break,
                        '[' if matches!(chars.get(i), Some(':' | '.' | '=')) => {
                            let kind = chars[i];
                            out.push('[');
                            let close = (i + 1..chars.len().saturating_sub(1))
                                .find(|&j| chars[j] == kind && chars[j + 1] == ']')?;
                            out.extend(&chars[i..close + 2]);
                            i = close + 2;
                        }
                        '[' => out.push_str("\\["),
                        '\\' => out.push_str("\\\\"),
                        _ => out.push(b),
                    }
                }
                out.push(']');
            }
            '|' | '(' | ')' | '{' | '}' | '+' | '?' if basic => {
                out.push('\\');
                out.push(c);
            }
            '*' if basic && start => out.push_str("\\*"),
            _ => {
                out.push(c);
                next_start = c == '^' && start;
            }
        }
        start = next_start;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::rewrite;

    fn same(command: &str) {
        assert_eq!(rewrite(command), None, "{command}");
    }

    fn becomes(command: &str, expected: &str) {
        assert_eq!(rewrite(command).as_deref(), Some(expected), "{command}");
    }

    #[test]
    fn a_recursive_grep_becomes_rg() {
        becomes("grep -rn 'foo' crates", "rg -n -e 'foo' crates");
        becomes("egrep -rn 'a|b' .", "rg -n -e 'a|b' .");
        becomes("fgrep -rn 'a.b' src", "rg -n -F -e 'a.b' src");
    }

    #[test]
    fn a_basic_pattern_is_translated_to_rust_regex() {
        becomes("grep -rn 'foo\\|bar' crates", "rg -n -e 'foo|bar' crates");
        becomes("grep -n 'fn run(' src", "rg -n -e 'fn run\\(' src");
        becomes("grep -rn '\\(a\\)\\{2\\}b\\+' .", "rg -n -e '(a){2}b+' .");
        becomes("grep -rn 'a{2}|b+?' .", "rg -n -e 'a\\{2\\}\\|b\\+\\?' .");
        becomes("grep -rn '*x' .", "rg -n -e '\\*x' .");
        becomes("grep -rn '\\<word\\>' .", "rg -n -e '\\bword\\b' .");
        becomes("grep -rn '[]a[]x' .", "rg -n -e '[\\]a\\[]x' .");
        becomes("grep -rn '[[:alpha:]\\]' .", "rg -n -e '[[:alpha:]\\\\]' .");
    }

    #[test]
    fn an_extended_pattern_keeps_its_operators() {
        becomes("grep -rnE 'a|b(c)+' .", "rg -n -e 'a|b(c)+' .");
        becomes("grep -rnE '\\<a\\>' .", "rg -n -e '\\ba\\b' .");
    }

    #[test]
    fn options_map_to_their_rg_meaning() {
        becomes(
            "grep -rIn --include='*.rs' --exclude-dir=target foo .",
            "rg -n -g '*.rs' -g '!target' -e 'foo' .",
        );
        becomes("grep -rc foo src", "rg -c --include-zero -e 'foo' src");
        becomes(
            "grep -rhL foo src",
            "rg -I --files-without-match -e 'foo' src",
        );
        becomes("grep -rsl foo src", "rg --no-messages -l -e 'foo' src");
        becomes(
            "grep -rn -A3 -B 2 -C2 -m5 foo .",
            "rg -n -A 3 -B 2 -C 2 -m 5 -e 'foo' .",
        );
        becomes(
            "grep -rin -e foo -e 'b\\|c' .",
            "rg -i -n -e 'foo' -e 'b|c' .",
        );
        becomes(
            "grep --recursive --ignore-case --line-number foo .",
            "rg -i -n -e 'foo' .",
        );
        becomes("grep -rn -- -x .", "rg -n -e '-x' .");
    }

    #[test]
    fn a_pipeline_and_a_list_rewrite_each_grep() {
        becomes(
            "cat a | grep -v x | head -3",
            "cat a | rg -v -e 'x' | head -3",
        );
        becomes(
            "cd web && grep -rn \"it's\" src 2>&1 | head",
            "cd web && rg -n -e 'it'\\''s' src 2>&1 | head",
        );
        becomes(
            "grep -rn a . ; grep -rn b .",
            "rg -n -e 'a' . ; rg -n -e 'b' .",
        );
    }

    #[test]
    fn anything_it_cannot_translate_stays_grep() {
        same("git grep foo");
        same("echo hi");
        same("grep foo");
        same("cat a | grep -r foo");
        same("grep -rP 'a(?=b)' .");
        same("grep -rn 'a\\(b\\)\\1' .");
        same("grep -rn --binary-files=text foo .");
        same("grep -rn -5 foo .");
        same("grep -rn -A x foo .");
        same("grep -rn \"$X\" .");
        same("grep -rn foo $(ls)");
        same("grep -rn foo `ls`");
        same("grep -rn foo . > out");
        same("(grep -rn foo .)");
        same("grep -rn foo . &");
        same("grep -rn 'foo");
        same("xargs grep -n foo");
        same("LC_ALL=C grep -rn foo .");
    }
}
