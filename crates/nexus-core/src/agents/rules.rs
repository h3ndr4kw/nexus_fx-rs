//! Adapted from herdr's agent-detection manifests (github.com/herdrdev/herdr,
//! Apache-2.0, see LICENSE-herdr); shortened and changed for NexusFX.
//!
//! What an agent is doing, read from its terminal's title and live screen
//! (design §5). An agent's rules are tried in order; the first that matches
//! decides.

use std::sync::LazyLock;

use regex::Regex;

use super::{AgentKind, AgentState};

/// What one look at an agent's terminal says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Seen {
    State(AgentState),
    /// The agent shows something that hides its state: keep the one known.
    Unchanged,
    /// No rule matched.
    Nothing,
}

/// The part of the terminal a rule reads.
enum Region {
    Title,
    /// The rows from the n-th filled one, counted from the bottom.
    LastFilled(usize),
    /// What is below the last horizontal line. In a named session a question
    /// has the line with the name below it: with nothing under the last line
    /// it is what is above that one.
    Question,
    /// What is between the last two horizontal lines; without two of them
    /// the rule does not match.
    PromptBox,
    Screen,
}

struct Rule {
    seen: Seen,
    region: Region,
    matches: fn(&str) -> bool,
}

const fn rule(seen: Seen, region: Region, matches: fn(&str) -> bool) -> Rule {
    Rule { seen, region, matches }
}

macro_rules! patterns {
    ($($name:ident = $pattern:expr;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("a valid pattern"));)*
    };
}

patterns! {
    // Braille turns up to Claude Code 2.1.227, half circles since.
    TITLE_BUSY = r"^[\x{2800}-\x{28FF}\x{25D0}-\x{25D3}] ";
    TITLE_IDLE = r"^✳(?: |$)";
    ESC_INTERRUPT = r"^\s*[⏸⏵].*esc to interrupt(?:\s|·|$)";
    SPINNER_LINE = r"^\s*[*·✢✳✶✻✽]\s+\S.*…(?:\s+\(\d+[smh](?:\s|·)|\s*$)";
    BACKGROUND = r"^\s*[*·✢✶✻✽]\s+Waiting for [1-9]\d* background agents? to finish\s*$";
    PROMPT = r"^\s*❯";
    // The picked one of numbered answers.
    PICKED = r"^\s*❯\s*\d+\.\s";
    FORM_FOOTER = r"(?i)^\s*enter to (?:confirm|select)\b.*esc to cancel\s*$";
    YES_LINE = r"(?i)^\s*❯?\s*(?:1\.\s*)?yes\b";
    // OpenCode's title at its start, and in a session.
    OPENCODE_TITLE = r"^(?:OpenCode$|OC \| )";
    OPENCODE_ASKS = r"^\s*┃\s+△ Permission required\b";
    OPENCODE_BUSY = r"\besc (?:again to )?interrupt\b|[■⬝]{4,}";
    AGY_FOOTER = r"(?m)^\s*─{3,}\s*esc to cancel\b";
    AGY_SPINNER = r"^\s*[\x{2801}-\x{28FF}]+\s+\S";
}

const WAITING: Seen = Seen::State(AgentState::Waiting);
const WORKING: Seen = Seen::State(AgentState::Working);
const IDLE: Seen = Seen::State(AgentState::Idle);

/// Design §5.1, C1 to C8.
static CLAUDE: &[Rule] = &[
    rule(WORKING, Region::Title, |t| TITLE_BUSY.is_match(t)),
    rule(Seen::Unchanged, Region::LastFilled(3), |t| has(t, "showing detailed transcript")),
    rule(WAITING, Region::Question, |t| {
        has(t, "esc to cancel") && (has(t, "enter to confirm") || (has(t, "enter to select") && has(t, "to navigate")))
    }),
    // Every question with numbered answers, whatever its words: may it edit,
    // create, fetch, is the plan good. Before the prompt box, for which the
    // rows between two older lines can be taken.
    rule(WAITING, Region::Question, |t| {
        a_line(t, &PICKED) && (has(t, "esc to cancel") || has(t, "do you want to") || has(t, "would you like to"))
    }),
    rule(WORKING, Region::LastFilled(12), |t| {
        a_line(t, &ESC_INTERRUPT) || a_line(t, &SPINNER_LINE) || a_line(t, &BACKGROUND)
    }),
    // Above the permission question: an answered one stays on the screen.
    rule(IDLE, Region::PromptBox, |t| {
        a_line(t, &PROMPT) && !has(t, "esc to cancel") && !has(t, "enter to select") && !has(t, "to navigate")
    }),
    // In a named session a form is followed by the line with the name.
    rule(WAITING, Region::LastFilled(15), |t| a_line(t, &FORM_FOOTER)),
    rule(WAITING, Region::Screen, |t| {
        has(t, "do you want to proceed?")
            && a_line(t, &YES_LINE)
            && (has(t, "esc to cancel") || has(t, "tab to amend") || has(t, "ctrl+e to explain"))
    }),
    rule(IDLE, Region::Title, |t| TITLE_IDLE.is_match(t)),
];

/// Design §5.2, A1 to A5.
static ANTIGRAVITY: &[Rule] = &[
    rule(WAITING, Region::LastFilled(2), |t| has(t, "navigate") && has(t, "tab amend")),
    rule(WAITING, Region::LastFilled(2), |t| has(t, "navigate") && has(t, "esc skip")),
    rule(WAITING, Region::LastFilled(8), |t| {
        has(t, "do you trust the contents of this project?") && has(t, "yes, i trust this folder") && has(t, "enter confirm")
    }),
    rule(WORKING, Region::LastFilled(2), |t| AGY_FOOTER.is_match(t)),
    rule(WORKING, Region::LastFilled(12), |t| a_line(t, &AGY_SPINNER)),
];

/// Design §5.3, O1 to O3. A question takes the place of the prompt box, and
/// its keys that of the row below it.
static OPENCODE: &[Rule] = &[
    rule(WAITING, Region::LastFilled(3), |t| has(t, "enter confirm") || has(t, "esc dismiss")),
    // Without the prompt box below, a message with these words is none.
    rule(WAITING, Region::Screen, |t| a_line(t, &OPENCODE_ASKS) && !has(t, "ctrl+p commands")),
    rule(WORKING, Region::LastFilled(3), |t| a_line(t, &OPENCODE_BUSY)),
];

fn rules(kind: AgentKind) -> &'static [Rule] {
    match kind {
        AgentKind::Claude => CLAUDE,
        AgentKind::Antigravity => ANTIGRAVITY,
        AgentKind::OpenCode => OPENCODE,
    }
}

/// Whether `text` holds `needle` (written in small letters) in any case.
fn has(text: &str, needle: &str) -> bool {
    text.to_lowercase().contains(needle)
}

fn a_line(text: &str, pattern: &Regex) -> bool {
    text.lines().any(|line| pattern.is_match(line))
}

/// A row drawn as a line across the screen, a name at its end included
/// (`─── Release build ─`).
fn is_line(row: &str) -> bool {
    let row = row.trim();
    let rest = row.trim_start_matches('─');
    let drawn = row[..row.len() - rest.len()].chars().count();
    drawn > 0 && (rest.trim().is_empty() || drawn >= 3)
}

fn region(region: &Region, title: &str, screen: &str) -> Option<String> {
    let rows: Vec<&str> = screen.lines().collect();
    let from = |at: usize| Some(rows[at..].join("\n"));
    let mut lines = (0..rows.len()).rev().filter(|&i| is_line(rows[i]));
    match region {
        Region::Title => Some(title.to_string()),
        Region::Screen => Some(screen.to_string()),
        Region::LastFilled(n) => {
            from((0..rows.len()).rev().filter(|&i| !rows[i].trim().is_empty()).take(*n).last().unwrap_or(rows.len()))
        }
        Region::Question => {
            let Some(last) = lines.next() else { return from(0) };
            if rows[last + 1..].iter().any(|row| !row.trim().is_empty()) {
                return from(last + 1);
            }
            Some(rows[lines.next().map_or(0, |i| i + 1)..last].join("\n"))
        }
        Region::PromptBox => {
            let (bottom, top) = (lines.next()?, lines.next()?);
            Some(rows[top + 1..bottom].join("\n"))
        }
    }
}

/// The title as the program set it: an elevated Windows shell adds a prefix.
fn own_title(title: &str) -> &str {
    title.strip_prefix("Administrator: ").unwrap_or(title)
}

/// What the agent `kind` is doing, from its terminal's title and the rows of
/// its live screen.
pub(crate) fn look(kind: AgentKind, title: &str, screen: &str) -> Seen {
    let title = own_title(title);
    rules(kind)
        .iter()
        .find(|rule| region(&rule.region, title, screen).is_some_and(|text| (rule.matches)(&text)))
        .map_or(Seen::Nothing, |rule| rule.seen)
}

/// The agent a title tells of, where no process can be seen (design §4.2).
/// Only the star starts a Claude: Codex turns the same signs as a busy one.
pub(crate) fn by_title(current: Option<AgentKind>, title: &str) -> Option<AgentKind> {
    let title = own_title(title);
    if OPENCODE_TITLE.is_match(title) {
        return Some(AgentKind::OpenCode);
    }
    let claude = TITLE_IDLE.is_match(title) || (current == Some(AgentKind::Claude) && TITLE_BUSY.is_match(title));
    claude.then_some(AgentKind::Claude)
}

/// What the agent says it works on. Antigravity's titles are not known, so
/// they are not used.
pub(crate) fn task_title(kind: AgentKind, title: &str) -> Option<String> {
    let title = own_title(title);
    let task = match kind {
        AgentKind::Claude if TITLE_IDLE.is_match(title) || TITLE_BUSY.is_match(title) => {
            title.split_once(' ').map_or("", |(_, task)| task)
        }
        AgentKind::OpenCode => title.strip_prefix("OC | ")?,
        _ => return None,
    };
    let task: String = task.chars().filter(|c| !c.is_control()).collect();
    let task = task.trim();
    (!task.is_empty() && task != kind.label()).then(|| task.to_string())
}

/// An agent's state over several looks.
#[derive(Debug)]
pub(crate) struct Tracker {
    state: AgentState,
    unsure: bool,
}

impl Tracker {
    pub(crate) fn new() -> Tracker {
        Tracker { state: AgentState::Idle, unsure: false }
    }

    /// The state after one more look. A screen that says nothing means idle,
    /// but only when two looks in a row say so: the first may have come while
    /// the agent was drawing.
    pub(crate) fn next(&mut self, seen: Seen) -> AgentState {
        let hold = seen == Seen::Nothing && self.state != AgentState::Idle && !self.unsure;
        self.unsure = hold;
        match seen {
            Seen::State(state) => self.state = state,
            Seen::Nothing if !hold => self.state = AgentState::Idle,
            Seen::Nothing | Seen::Unchanged => {}
        }
        self.state
    }

    /// The last look left it open whether the agent is done: look again.
    pub(crate) fn unsure(&self) -> bool {
        self.unsure
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::AgentKind::{Antigravity, Claude, OpenCode};
    use crate::agents::AgentState::{Idle, Waiting, Working};

    /// Claude Code at its prompt, in a session with a name.
    const PROMPT_SCREEN: &str = "● Done.\n\n──────────── Release build ─\n❯ \n────────────────────\n  ⏵⏵ auto mode on (shift+tab to cycle)";
    const FORM: &str = "────\n❯ 1. A\n  2. B\nEnter to select · ↑/↓ to navigate · Esc to cancel";

    #[test]
    fn a_turning_title_is_working() {
        assert_eq!(look(Claude, "⠋ Fix login", PROMPT_SCREEN), Seen::State(Working));
        assert_eq!(look(Claude, "◐ Fix login", PROMPT_SCREEN), Seen::State(Working));
        assert_eq!(look(Claude, "Administrator: ⠋ Fix login", PROMPT_SCREEN), Seen::State(Working));
    }

    #[test]
    fn the_prompt_box_is_idle_even_with_old_questions_above() {
        let screen = format!("Do you want to proceed?\n❯ 1. Yes\nEsc to cancel\n{PROMPT_SCREEN}");
        assert_eq!(look(Claude, "✳ x", &screen), Seen::State(Idle));
    }

    #[test]
    fn a_permission_question_is_waiting() {
        let screen = "────────\nBash command\nDo you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel · Tab to amend";
        assert_eq!(look(Claude, "✳ x", screen), Seen::State(Waiting));
    }

    #[test]
    fn a_question_below_older_lines_and_messages_is_waiting() {
        // An earlier line and the person's message are still on the screen:
        // what is between the lines is no prompt box.
        let screen = "──── Release build ─\n❯ Fix the login\n\n● Bash(ping)\n────────\nBash command\nDo you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel · Tab to amend";
        assert_eq!(look(Claude, "✳ x", screen), Seen::State(Waiting));
    }

    #[test]
    fn a_numbered_list_in_the_prompt_box_is_no_question() {
        let screen = "────\n❯ 1. Yes, do you want to\n────\n  ? for shortcuts";
        assert_eq!(look(Claude, "✳ x", screen), Seen::State(Idle));
    }

    #[test]
    fn a_choice_form_is_waiting_with_and_without_a_named_line_below() {
        assert_eq!(look(Claude, "✳ x", FORM), Seen::State(Waiting));
        assert_eq!(look(Claude, "✳ x", &format!("{FORM}\n──── Release build ─")), Seen::State(Waiting));
    }

    #[test]
    fn a_spinner_line_is_working_without_a_title() {
        let screen = PROMPT_SCREEN.replace("● Done.", "✻ Pondering… (12s · esc to interrupt)");
        assert_eq!(look(Claude, "", &screen), Seen::State(Working));
    }

    #[test]
    fn the_transcript_viewer_changes_nothing() {
        let screen = PROMPT_SCREEN.replace("  ⏵⏵ auto mode on (shift+tab to cycle)", "  Showing detailed transcript · ctrl+o to toggle");
        assert_eq!(look(Claude, "✳ x", &screen), Seen::Unchanged);
    }

    #[test]
    fn antigravity_rows() {
        let agy = |screen: &str| look(Antigravity, "", screen);
        assert_eq!(agy("↑/↓ Navigate · tab Amend\nesc to cancel"), Seen::State(Waiting));
        assert_eq!(agy("↑/↓ Navigate · enter Select · esc Skip\nesc to cancel"), Seen::State(Waiting));
        let trust = "Do you trust the contents of this project?\n❯ Yes, I trust this folder\n  No\n↑/↓ Navigate · enter Confirm\nesc to cancel";
        assert_eq!(agy(trust), Seen::State(Waiting));
        assert_eq!(agy("────────\n esc to cancel"), Seen::State(Working));
        assert_eq!(agy("⣾ Thinking\n────\n> \n────\n? for shortcuts"), Seen::State(Working));
        assert_eq!(agy("────\n> \n────\n? for shortcuts"), Seen::Nothing);
    }

    /// Screens as Claude Code 2.1.358 drew them
    /// (2026-12-25), blank rows left out.
    #[test]
    fn recorded_screens() {
        let line = "─".repeat(110);
        let trust = format!(
            "{line}\n Trust this folder?\n\n C:\\work\n\n Files here can run code without asking. Learn more: https://code.claude.com/docs/en/permissions\n\n ❯ No, exit\n   Yes, I trust this folder\n\n enter to confirm · esc to cancel"
        );
        assert_eq!(look(Claude, "claude", &trust), Seen::State(Waiting));

        let dashes = "╌".repeat(110);
        let permission = format!(
            "❯ Run exactly this one Bash command\n\n  Pinging localhost 7 times, output suppressed\n  ⎿  $ ping -n 7 127.0.0.1 > /dev/null\n\n{line}\n Bash command\n Ping localhost 7 times, output suppressed\n\n{dashes}\n ping -n 7 127.0.0.1 > /dev/null\n{dashes}\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. Yes, and don’t ask again for: ping *\n   3. Yes, and switch to auto mode · auto mode handles these prompts for you\n   4. No\n\n tab to amend · ctrl+x r to report unwanted prompt · esc to cancel"
        );
        assert_eq!(look(Claude, "✳ Ping localhost seven times", &permission), Seen::State(Waiting));

        // The other questions have other words, and only this in common.
        let ask = |question: &str| {
            format!(
                "❯ Do it\n\n● Update(src\\main.rs)\n\n{line}\n Edit file\n src\\main.rs\n\n{dashes}\n 36 -/// The agent of a session.\n 36 +/// An agent.\n{dashes}\n\n {question}\n ❯ 1. Yes\n   2. Yes, and switch to accept edits (auto-approve file edits and common file commands) for this session\n      (shift+tab)\n   3. No\n\n tab to amend · ctrl+x r to report unwanted prompt · esc to cancel"
            )
        };
        assert_eq!(look(Claude, "✳ x", &ask("Do you want to make this edit to main.rs?")), Seen::State(Waiting));
        assert_eq!(look(Claude, "✳ x", &ask("Do you want to create zz_probe.txt?")), Seen::State(Waiting));
        // The second answer is picked.
        let second = ask("Do you want to create zz_probe.txt?").replace(" ❯ 1. Yes\n   2.", "   1. Yes\n ❯ 2.");
        assert_eq!(look(Claude, "✳ x", &second), Seen::State(Waiting));
        // A named session has the line with its name below the question.
        let named = |screen: &str| format!("{screen}\n{} Probe ─", "─".repeat(102));
        let create = named(&ask("Do you want to create zz_probe.txt?"));
        assert_eq!(look(Claude, "✳ Probe", &create), Seen::State(Waiting));
        let form = named(&format!(
            "{line}\n  Ask · Colour\n\n  What is your favourite colour?\n  ❯ 1. Red\n       Red as your favourite colour\n    2. Blue\n       Blue as your favourite colour\n    3. Type something else\n\n  ↑/↓ to navigate · enter to select · esc to cancel"
        ));
        assert_eq!(look(Claude, "✳ Probe", &form), Seen::State(Waiting));

        let plan = format!(
            "  ⎿  /plan to preview\n{}\n   Ready to code?\n   Here is Claude's plan:\n\n  {dashes}\n   1. Add one blank line at the end of README.md\n   2. Verify with git diff\n  {dashes}\n\n  {line}\n   Would you like to proceed?\n\n   ❯ 1. Yes, and use auto mode\n     2. Yes, manually approve edits\n     3. Tell Claude what to change\n        shift+tab to approve with this feedback\n\n   ctrl+g to edit in Notepad · …ippling-stardust.md · esc to cancel",
            "▔".repeat(110)
        );
        assert_eq!(look(Claude, "✳ README.md trailing blank line", &plan), Seen::State(Waiting));

        let fetch = format!(
            "{line}\n Fetch · from the web-fetch agent      ctrl+x r to report unwanted prompt\n Claude wants to fetch content from example.com\n\n{dashes}\n url: https://example.com/\n{dashes}\n\n Do you want to allow Claude to fetch this content?\n ❯ 1. Yes\n   2. Yes, and don't ask again for example.com\n   3. No, and tell Claude what to do differently\n\n enter to confirm · esc to cancel"
        );
        assert_eq!(look(Claude, "✳ x", &fetch), Seen::State(Waiting));
        let submit = format!(
            "{line}\n  Ask  Colour ✔   Size ✔   Submit\n\n  Colour:  Red\n  Size:    Small\n\n  ❯ 1. Submit answers\n    2. Cancel\n\n  ↑/↓ to navigate · ←/→ to switch · enter to select · esc to cancel"
        );
        assert_eq!(look(Claude, "✳ x", &submit), Seen::State(Waiting));

        let done = format!(
            "❯ Reply with the single word ok\n\n● ok\n\n✻ Sautéed for 1s · done 9:25 AM\n\n{line}\n❯ \n{line}\n  ⏸ manual mode on · ? for shortcuts · ← for agents"
        );
        assert_eq!(look(Claude, "✳ Single word reply", &done), Seen::State(Idle));
        assert_eq!(look(Claude, "", &done), Seen::State(Idle));
        assert_eq!(look(Claude, "◐ Single word reply", &done), Seen::State(Working));
    }

    /// Recorded from OpenCode 2.5.1, 150 columns wide; its sidebar cut short.
    #[test]
    fn opencode_screens() {
        let see = |screen: &str| look(OpenCode, "OC | Penjelasan project", screen);
        let sent = "   New session                   +\n\n  ┃\n  ┃  Use the shell tool to run: echo hi. Nothing else.         991Z\n  ┃\n";
        let edge = format!("  ╹{}", "▀".repeat(103));
        let input = format!("  ┃                                                     Claude, GPT, Gemini etc\n  ┃\n  ┃                                                     Connect provider        /connect\n  ┃  Build · Big Pickle OpenCode\n{edge}");

        let working = |bar: &str| format!("{sent}\n{input}\n   {bar} esc interrupt             shift+tab agents  ctrl+p commands    /tmp/work");
        assert_eq!(see(&working("■⬝⬝⬝⬝⬝⬝⬝")), Seen::State(Working));
        assert_eq!(see(&working("⬝⬝⬝■■■■■")), Seen::State(Working));
        // Esc was pressed once, and with the animations switched off.
        assert_eq!(see(&working("").replace("esc interrupt", "esc again to interrupt")), Seen::State(Working));

        let permission = format!("{sent}  ┃  ⠇ echo hi\n  ┃\n\n  ┃\n  ┃  △ Permission required                              use other models, including\n  ┃\n  ┃  $ echo hi\n  ┃\n  ┃\n  ┃   Allow once   Always allow   Reject                     ctrl+f fullscreen  ⇆ select  enter confirm\n  ┃                                                     /tmp/work");
        assert_eq!(see(&permission), Seen::State(Waiting));
        // The next step of the same box has another heading.
        assert_eq!(see(&permission.replace("Permission required", "Always allow")), Seen::State(Waiting));
        // A narrow window has no room for the keys.
        assert_eq!(see(&permission.replace("ctrl+f fullscreen  ⇆ select  enter confirm", "")), Seen::State(Waiting));

        let question = format!("{sent}     + 1 thought\n     → Asked 1 question\n\n  ┃\n  ┃  Questions\n  ┃\n  ┃  What's your favourite colour?\n  ┃\n  ┃  1. Red\n  ┃     The colour red\n  ┃  2. Blue\n  ┃     The colour blue\n  ┃  3. Type your own answer\n  ┃\n  ┃  ↑↓ select  enter submit  esc dismiss\n  ┃                                                     /tmp/work");
        assert_eq!(see(&question), Seen::State(Waiting));

        // Nothing says so: the tracker takes it for idle.
        let footer = "  /tmp/work                             3.9K (2%)  ctrl+p commands    /tmp/work";
        assert_eq!(see(&format!("{sent}\n     hi\n\n     Build · Big Pickle · 7.1s · 45.1 tok/s\n\n{input}\n{footer}")), Seen::Nothing);
        // A message about it is no question.
        let quoted = sent.replace("Use the shell tool to run: echo hi. Nothing else.", "△ Permission required, enter confirm: what is that?");
        assert_eq!(see(&format!("{quoted}\n{input}\n{footer}")), Seen::Nothing);
    }

    #[test]
    fn opencode_is_known_by_its_title() {
        assert_eq!(by_title(None, "OpenCode"), Some(OpenCode));
        assert_eq!(by_title(None, "OC | Penjelasan project"), Some(OpenCode));
        assert_eq!(by_title(Some(Claude), "OpenCode"), Some(OpenCode));
        assert_eq!(by_title(Some(OpenCode), "✳ Fix login"), Some(Claude));
        // What it leaves behind, and what others may set.
        for other in ["", "hendra@debian: ~", "opencode", "OpenCode docs", "OC", "OC |", "⠋ x"] {
            assert_eq!(by_title(Some(OpenCode), other), None, "{other}");
        }
    }

    #[test]
    fn opencodes_task_is_its_sessions_title() {
        assert_eq!(task_title(OpenCode, "OC | Penjelasan project").as_deref(), Some("Penjelasan project"));
        assert_eq!(task_title(OpenCode, "OC | a\u{1b}\u{7}b").as_deref(), Some("ab"));
        assert_eq!(task_title(OpenCode, "OpenCode"), None);
        assert_eq!(task_title(OpenCode, r"C:\WINDOWS\system32\cmd.exe"), None);
        assert_eq!(task_title(Claude, "OC | x"), None);
    }

    #[test]
    fn only_the_star_starts_claude_by_title() {
        assert_eq!(by_title(None, "✳ x"), Some(Claude));
        // Codex turns the same signs in its title.
        assert_eq!(by_title(None, "⠋ x"), None);
        assert_eq!(by_title(Some(Claude), "⠋ x"), Some(Claude));
        assert_eq!(by_title(Some(Claude), "root@web: ~"), None);
        assert_eq!(by_title(Some(Claude), ""), None);
    }

    #[test]
    fn the_task_title_drops_the_mark() {
        let task = |title: &str| task_title(Claude, title);
        assert_eq!(task("✳ Release build").as_deref(), Some("Release build"));
        assert_eq!(task("Administrator: ⠋ Release build").as_deref(), Some("Release build"));
        assert_eq!(task("✳ Claude Code"), None);
        assert_eq!(task("✳ "), None);
        assert_eq!(task("C:\\Windows\\pwsh.exe"), None);
        assert_eq!(task_title(Antigravity, "✳ Release build"), None);
    }

    #[test]
    fn control_characters_leave_the_title() {
        assert_eq!(task_title(Claude, "✳ a\u{1b}\u{7}b\nc").as_deref(), Some("abc"));
    }

    #[test]
    fn leaving_work_needs_two_looks() {
        let mut t = Tracker::new();
        assert_eq!(t.next(Seen::Nothing), Idle);
        assert!(!t.unsure());
        assert_eq!(t.next(Seen::State(Working)), Working);
        assert_eq!(t.next(Seen::Nothing), Working);
        assert!(t.unsure());
        assert_eq!(t.next(Seen::Nothing), Idle);
        assert!(!t.unsure());
        // The two looks follow each other: work in between starts over.
        t.next(Seen::State(Working));
        t.next(Seen::Nothing);
        t.next(Seen::State(Working));
        assert_eq!(t.next(Seen::Nothing), Working);
        assert_eq!(t.next(Seen::State(Idle)), Idle);
        t.next(Seen::State(Waiting));
        assert_eq!(t.next(Seen::Unchanged), Waiting);
    }
}
