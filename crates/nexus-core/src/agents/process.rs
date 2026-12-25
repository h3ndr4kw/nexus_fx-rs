//! The agent that runs under a local tab's shell, from the processes of this
//! computer (design §4.1).

use std::collections::{HashMap, HashSet, VecDeque};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::AgentKind;

/// One process of this computer.
#[derive(Clone, Debug)]
pub(crate) struct Proc {
    pub pid: u32,
    pub parent: u32,
    /// When it started, in seconds; 0 when that cannot be read.
    pub started: u64,
    pub name: String,
}

/// The agent a process name stands for. `antigravity` is none: that is the
/// IDE, which can be opened from a shell too.
fn by_name(name: &str) -> Option<AgentKind> {
    match name {
        "claude" => Some(AgentKind::Claude),
        "agy" | "antigravity-cli" => Some(AgentKind::Antigravity),
        "opencode" => Some(AgentKind::OpenCode),
        _ => None,
    }
}

/// Editors with agents of their own, which are not the tab's.
fn is_editor(name: &str) -> bool {
    matches!(name, "antigravity" | "antigravity ide" | "code" | "cursor")
}

/// Whether these are the arguments of Claude Code as npm installs it.
fn runs_claude_code(args: &[String]) -> bool {
    args.iter().any(|arg| arg.replace('\\', "/").contains("@anthropic-ai/claude-code/"))
}

/// The agent nearest to `shell` among the processes under it; `args_of` is
/// asked for the arguments of those whose name does not tell.
pub(crate) fn find(procs: &[Proc], shell: u32, args_of: &mut dyn FnMut(u32) -> Vec<String>) -> Option<AgentKind> {
    let mut children: HashMap<u32, Vec<&Proc>> = HashMap::new();
    for proc in procs {
        children.entry(proc.parent).or_default().push(proc);
    }
    let shell_started = procs.iter().find(|p| p.pid == shell).map_or(0, |p| p.started);
    let mut seen = HashSet::from([shell]);
    let mut queue = VecDeque::from([(shell, shell_started)]);
    while let Some((parent, parent_started)) = queue.pop_front() {
        let mut next = children.remove(&parent).unwrap_or_default();
        next.sort_by_key(|p| p.pid);
        for proc in next {
            // Started before its parent: the parent's number was another
            // process's then, which started this one.
            let foreign = proc.started != 0 && proc.started < parent_started;
            if foreign || !seen.insert(proc.pid) {
                continue;
            }
            let name = proc.name.to_lowercase();
            let name = name.strip_suffix(".exe").unwrap_or(&name);
            let agent = match name {
                "node" | "bun" => runs_claude_code(&args_of(proc.pid)).then_some(AgentKind::Claude),
                _ => by_name(name),
            };
            if agent.is_some() {
                return agent;
            }
            if !is_editor(name) {
                queue.push_back((proc.pid, proc.started));
            }
        }
    }
    None
}

/// The arguments read so far, by PID, with the start of the process they
/// belong to.
type Known = HashMap<u32, (u64, Vec<String>)>;

/// Reads the arguments of processes, given and answered by PID.
type ReadArgs<'a> = dyn FnMut(&[u32]) -> Vec<(u32, Vec<String>)> + 'a;

/// [`find`] with the arguments in `known`. `read` gets those that are missing,
/// all at once: on Windows sysinfo goes through every process of the computer
/// for each call, however few it is asked for.
fn find_known(
    procs: &[Proc],
    shell: u32,
    known: &mut Known,
    read: &mut ReadArgs,
) -> Option<AgentKind> {
    let started: HashMap<u32, u64> = procs.iter().map(|p| (p.pid, p.started)).collect();
    known.retain(|pid, (at, _)| started.get(pid) == Some(at));
    let mut missing = Vec::new();
    let found = find(procs, shell, &mut |pid| match known.get(&pid) {
        Some((_, args)) => args.clone(),
        None => {
            missing.push(pid);
            Vec::new()
        }
    });
    if missing.is_empty() {
        return found;
    }
    for (pid, args) in read(&missing) {
        // None yet: the process has only just started.
        if let (false, Some(&at)) = (args.is_empty(), started.get(&pid)) {
            known.insert(pid, (at, args));
        }
    }
    find(procs, shell, &mut |pid| known.get(&pid).map(|(_, args)| args.clone()).unwrap_or_default())
}

/// The processes of this computer as of the last `refresh`.
pub(crate) struct Processes {
    system: System,
    list: Vec<Proc>,
    known: Known,
}

impl Processes {
    pub(crate) fn new() -> Processes {
        Processes { system: System::new(), list: Vec::new(), known: Known::new() }
    }

    pub(crate) fn refresh(&mut self) {
        self.system.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
        self.list = self
            .system
            .processes()
            .values()
            .map(|p| Proc {
                pid: p.pid().as_u32(),
                parent: p.parent().map_or(0, Pid::as_u32),
                started: p.start_time(),
                name: p.name().to_string_lossy().into_owned(),
            })
            .collect();
    }

    /// The agent under the shell with this PID.
    pub(crate) fn agent_under(&mut self, shell: u32) -> Option<AgentKind> {
        let Processes { system, list, known } = self;
        find_known(list, shell, known, &mut |pids| {
            let ids: Vec<Pid> = pids.iter().map(|&pid| Pid::from_u32(pid)).collect();
            let kind = ProcessRefreshKind::new().with_cmd(UpdateKind::Always);
            system.refresh_processes_specifics(ProcessesToUpdate::Some(&ids), kind);
            let args = |pid: Pid| {
                let args = system.process(pid).map(|p| p.cmd()).unwrap_or_default();
                args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
            };
            ids.iter().map(|&pid| (pid.as_u32(), args(pid))).collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::AgentKind::{Antigravity, Claude, OpenCode};

    /// The shell of every test; its own process is not in the lists.
    const SHELL: u32 = 1;

    fn proc(pid: u32, parent: u32, name: &str) -> Proc {
        Proc { pid, parent, started: 100, name: name.into() }
    }

    fn found(procs: &[Proc]) -> Option<AgentKind> {
        find(procs, SHELL, &mut |pid| panic!("the arguments of {pid} are not needed"))
    }

    #[test]
    fn the_nearest_agent_wins() {
        let tree = [proc(4, 3, "agy.exe"), proc(3, 2, "Claude.exe"), proc(2, SHELL, "pwsh.exe"), proc(9, 8, "agy.exe")];
        assert_eq!(found(&tree), Some(Claude));
        assert_eq!(found(&tree[2..]), None, "another shell's agent is not this one's");
    }

    #[test]
    fn the_ide_is_not_an_agent() {
        assert_eq!(found(&[proc(2, SHELL, "Antigravity.exe")]), None);
        // Nor is what runs inside an editor the tab's agent.
        for editor in ["Antigravity.exe", "Antigravity IDE.exe", "Code.exe", "cursor"] {
            assert_eq!(found(&[proc(2, SHELL, editor), proc(3, 2, "claude.exe")]), None, "{editor}");
        }
        assert_eq!(found(&[proc(2, SHELL, "agy.exe")]), Some(Antigravity));
        assert_eq!(found(&[proc(2, SHELL, "opencode.exe")]), Some(OpenCode));
        assert_eq!(found(&[proc(2, SHELL, "antigravity-cli")]), Some(Antigravity));
    }

    #[test]
    fn node_counts_only_with_claude_codes_script() {
        let tree = [proc(2, SHELL, "node.exe")];
        let with = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            find(&tree, SHELL, &mut |pid| {
                assert_eq!(pid, 2);
                args.clone()
            })
        };
        assert_eq!(with(&["node", r"C:\n\node_modules\@anthropic-ai\claude-code\cli.js"]), Some(Claude));
        assert_eq!(with(&["node", "/usr/lib/node_modules/@anthropic-ai/claude-code/cli.js"]), Some(Claude));
        assert_eq!(with(&["node", "server.js"]), None);
    }

    #[test]
    fn opencode_is_found_below_npms_launcher() {
        let tree = [proc(2, SHELL, "node.exe"), proc(3, 2, "opencode.exe")];
        let launcher = |_: u32| vec!["node".to_string(), r"C:\n\node_modules\opencode-ai\bin\opencode".to_string()];
        assert_eq!(find(&tree, SHELL, &mut { launcher }), Some(OpenCode));
    }

    /// Asking Windows for the arguments of one process costs as much as for
    /// all of them.
    #[test]
    fn arguments_are_read_once_and_together() {
        let mut known = Known::new();
        let mut look = |tree: &[Proc], answer: &str| {
            let mut asked = Vec::new();
            let found = find_known(tree, SHELL, &mut known, &mut |pids| {
                asked.push(pids.to_vec());
                pids.iter().map(|&pid| (pid, vec!["node".to_string(), answer.to_string()])).collect()
            });
            (found, asked)
        };
        let mut tree = vec![proc(2, SHELL, "node.exe"), proc(3, 2, "node.exe"), proc(4, SHELL, "bun")];
        assert_eq!(look(&tree, "server.js"), (None, vec![vec![2, 4, 3]]));
        assert_eq!(look(&tree, "server.js"), (None, vec![]));
        tree.push(proc(5, 3, "node.exe"));
        let cli = "/usr/lib/node_modules/@anthropic-ai/claude-code/cli.js";
        assert_eq!(look(&tree, cli), (Some(Claude), vec![vec![5]]));
        assert_eq!(look(&tree, "server.js"), (Some(Claude), vec![]));
        // The number is another process's now.
        tree[3].started = 200;
        assert_eq!(look(&tree, "server.js"), (None, vec![vec![5]]));
    }

    #[test]
    fn arguments_that_cannot_be_read_yet_are_asked_for_again() {
        let mut known = Known::new();
        let tree = [proc(2, SHELL, "node.exe")];
        assert_eq!(find_known(&tree, SHELL, &mut known, &mut |_| vec![(2, vec![])]), None);
        let cli = vec!["node".to_string(), r"C:\n\@anthropic-ai\claude-code\cli.js".to_string()];
        assert_eq!(find_known(&tree, SHELL, &mut known, &mut |_| vec![(2, cli.clone())]), Some(Claude));
    }

    #[test]
    fn a_child_older_than_its_parent_is_ignored() {
        let mut tree = [proc(2, SHELL, "pwsh.exe"), proc(3, 2, "claude.exe")];
        assert_eq!(found(&tree), Some(Claude));
        // The parent's number was used before by the process that started it.
        tree[1].started = 50;
        assert_eq!(found(&tree), None);
        // The same for the shell itself, when it is in the list.
        let shell = [proc(SHELL, 0, "pwsh.exe"), Proc { started: 50, ..proc(2, SHELL, "claude.exe") }];
        assert_eq!(found(&shell), None);
        // Windows does not tell when some processes started.
        tree[1].started = 0;
        assert_eq!(found(&tree), Some(Claude));
    }

    #[test]
    fn a_parent_loop_ends() {
        assert_eq!(found(&[proc(2, SHELL, "pwsh.exe"), proc(SHELL, 2, "pwsh.exe")]), None);
    }

    /// Not a test: what `a_real_process_is_found_until_it_exits` runs.
    #[test]
    #[ignore]
    fn sleeper() {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }

    #[test]
    fn a_real_process_is_found_until_it_exits() {
        let dir = tempfile::tempdir().unwrap();
        let agent = dir.path().join(if cfg!(windows) { "agy.exe" } else { "agy" });
        std::fs::copy(std::env::current_exe().unwrap(), &agent).unwrap();
        let mut child = std::process::Command::new(&agent)
            .args(["--ignored", "--exact", "agents::process::tests::sleeper"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut processes = Processes::new();
        processes.refresh();
        let running = processes.agent_under(std::process::id());
        child.kill().unwrap();
        child.wait().unwrap();
        processes.refresh();
        assert_eq!(running, Some(Antigravity));
        assert_eq!(processes.agent_under(std::process::id()), None);
    }
}
