//! Telling that a shell is waiting again (`_isShellPrompt` and `stripAnsi`
//! of `ssh_service.dart`, as they are).

use std::sync::LazyLock;

use regex::Regex;

static ESCAPES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?s)\x1B\].*?(\x07|\x1B\\)",
        r"(?s)\x1B[P^_].*?(\x07|\x1B\\)",
        r"\x1B\[[0-?]*[ -/]*[@-~]",
        r"\x1B[@-Z\\-_]",
        r"\x1B[()][0-B]",
        r"[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]",
    ]
    .iter()
    .map(|p| Regex::new(p).unwrap())
    .collect()
});

static PROMPT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([@:][^@:\n]+[\$#>%❯➜▶⚡»›)])\s*$").unwrap());

pub fn strip_ansi(text: &str) -> String {
    ESCAPES.iter().fold(text.to_string(), |s, re| re.replace_all(&s, "").into_owned())
}

/// Whether the end of `buffer` looks like a prompt.
pub fn is_shell_prompt(buffer: &str) -> bool {
    let clean = strip_ansi(buffer);
    let clean = clean.trim_end();
    if clean.is_empty() {
        return false;
    }
    let lower = clean.to_lowercase();
    if lower.ends_with(':') || lower.contains("password:") {
        return false;
    }
    if clean.ends_with(['$', '#', '>', '%', '❯', '➜', '▶', '⚡', '»', '›', 'λ', ')']) {
        return true;
    }
    let last = clean.rsplit('\n').next().unwrap_or("").trim();
    if last.is_empty() {
        return false;
    }
    // Prompts that start with their symbol: `➜  folder`.
    last.starts_with(['➜', '❯', '▶', '⚡']) || PROMPT_RE.is_match(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_prompts_are_prompts() {
        for p in ["user@host:~$ ", "[root@web01 ~]# ", "PS C:\\Users\\x> ", "router>", "sw01(config)#", "➜  folder git:x", "\x1b[32muser@h\x1b[0m:~$ \x1b]0;title\x07"] {
            assert!(is_shell_prompt(p), "{p:?}");
        }
    }

    #[test]
    fn output_and_questions_are_not() {
        for p in ["", "   ", "Password:", "password: ", "Continue? (yes/no):", "total 48", "Downloading 40"] {
            assert!(!is_shell_prompt(p), "{p:?}");
        }
    }
}
