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
        _ => None,
    }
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
            queue.push_back((proc.pid, proc.started));
        }
    }
    None
}

/// The processes of this computer as of the last `refresh`.
pub(crate) struct Processes {
    system: System,
    list: Vec<Proc>,
}

impl Processes {
    pub(crate) fn new() -> Processes {
        Processes { system: System::new(), list: Vec::new() }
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
        let Processes { system, list } = self;
        find(list, shell, &mut |pid| {
            let pid = Pid::from_u32(pid);
            let kind = ProcessRefreshKind::new().with_cmd(UpdateKind::Always);
            system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), kind);
            let args = system.process(pid).map(|p| p.cmd()).unwrap_or_default();
            args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::AgentKind::{Antigravity, Claude};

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
        assert_eq!(found(&[proc(2, SHELL, "agy.exe")]), Some(Antigravity));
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
