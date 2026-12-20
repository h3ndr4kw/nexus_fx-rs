//! Saved command snippets, in `snippets.json` as Dart writes it
//! (`snippet_model.dart`, `snippet_manager_service.dart`).

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::fsio::write_atomic;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub commands: Vec<String>,
    #[serde(default, rename = "modifiedAt")]
    pub modified_at: String,
    /// What this app does not know is written back.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl Snippet {
    pub fn script(&self) -> String {
        self.commands.join("\n")
    }

    /// The lines that are not blank.
    pub fn line_count(&self) -> usize {
        self.commands.iter().flat_map(|c| c.lines()).filter(|l| !l.trim().is_empty()).count()
    }
}

pub struct Snippets {
    path: PathBuf,
    items: Vec<Snippet>,
    /// Why the file could not be read; it is not written over then.
    broken: Option<String>,
}

impl Snippets {
    /// Reads the file. A missing or empty one gets Dart's five snippets.
    pub fn load(path: PathBuf) -> Snippets {
        let mut s = Snippets { path, items: Vec::new(), broken: None };
        match std::fs::read(&s.path) {
            Ok(bytes) if !bytes.trim_ascii().is_empty() => match serde_json::from_slice(&bytes) {
                Ok(items) => s.items = items,
                Err(e) => s.broken = Some(format!("{}: {e}", s.path.display())),
            },
            Err(e) if e.kind() != io::ErrorKind::NotFound => s.broken = Some(format!("{}: {e}", s.path.display())),
            _ => {
                s.items = defaults();
                // A folder that cannot be written shows when something is saved.
                let _ = s.write(&s.items);
            }
        }
        s
    }

    pub fn items(&self) -> &[Snippet] {
        &self.items
    }

    pub fn broken(&self) -> Option<&str> {
        self.broken.as_deref()
    }

    /// Adds (first in the list) when `id` is `None`, else replaces that one.
    pub fn save(&mut self, id: Option<&str>, name: &str, description: &str, script: &str) -> io::Result<()> {
        let mut items = self.items.clone();
        let name = match name.trim() {
            "" => "Untitled Snippet",
            name => name,
        };
        let at = match id {
            Some(id) => match items.iter().position(|s| s.id == id) {
                Some(at) => at,
                None => return Ok(()),
            },
            None => {
                let mut stamp = chrono::Utc::now().timestamp_micros();
                while items.iter().any(|s| s.id == format!("snip_{stamp}")) {
                    stamp += 1;
                }
                items.insert(0, Snippet { id: format!("snip_{stamp}"), ..Default::default() });
                0
            }
        };
        let item = &mut items[at];
        item.name = name.to_string();
        item.description = description.trim().to_string();
        item.commands = script.lines().map(str::trim_end).filter(|c| !c.is_empty()).map(str::to_string).collect();
        item.modified_at = now();
        self.replace(items)
    }

    pub fn delete(&mut self, id: &str) -> io::Result<()> {
        let items = self.items.iter().filter(|s| s.id != id).cloned().collect();
        self.replace(items)
    }

    /// Writes `items` and keeps them only when that worked.
    fn replace(&mut self, items: Vec<Snippet>) -> io::Result<()> {
        if let Some(why) = &self.broken {
            return Err(io::Error::other(why.clone()));
        }
        self.write(&items)?;
        self.items = items;
        Ok(())
    }

    fn write(&self, items: &[Snippet]) -> io::Result<()> {
        write_atomic(&self.path, &serde_json::to_vec_pretty(items)?)
    }
}

/// `DateTime.toIso8601String` of a local time.
fn now() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.3f").to_string()
}

/// `_seedDefaultSnippets`.
fn defaults() -> Vec<Snippet> {
    let snippet = |id: &str, name: &str, description: &str, commands: &[&str]| Snippet {
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        commands: commands.iter().map(|c| c.to_string()).collect(),
        modified_at: now(),
        other: Default::default(),
    };
    vec![
        snippet(
            "snip_nginx_check",
            "Nginx Status & Logs",
            "Check nginx service status and inspect recent log entries",
            &["systemctl status nginx --no-pager -n 50", "tail -n 30 /var/log/nginx/error.log"],
        ),
        snippet(
            "snip_nginx_restart",
            "Nginx Graceful Reload",
            "Test configuration and gracefully reload nginx service",
            &["nginx -t", "systemctl reload nginx"],
        ),
        snippet("snip_sys_health", "System Health Overview", "Check uptime, load averages, memory and disk usage", &["uptime", "free -h", "df -h"]),
        snippet(
            "snip_docker_ps",
            "Docker Containers Status",
            "List running containers with stats and disk utilization",
            &["docker ps -a --format \"table {{.Names}}\\t{{.Status}}\\t{{.Ports}}\"", "docker system df"],
        ),
        snippet("snip_syslog_tail", "Syslog Recent Stream", "View the last 50 lines of system logs without pager", &["journalctl -xe --no-pager -n 50"]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snippets.json");
        (dir, path)
    }

    #[test]
    fn a_missing_or_empty_file_gets_the_five_of_dart() {
        let (_dir, path) = file();
        let s = Snippets::load(path.clone());
        assert_eq!(s.items().len(), 5);
        assert_eq!(s.items()[0].name, "Nginx Status & Logs");
        assert_eq!(Snippets::load(path.clone()).items(), s.items(), "they were written");
        std::fs::write(&path, "  \n").unwrap();
        assert_eq!(Snippets::load(path).items().len(), 5);
    }

    #[test]
    fn darts_file_is_read_and_what_is_unknown_is_kept() {
        let (_dir, path) = file();
        std::fs::write(&path, r#"[{"id":"a","name":"A","commands":["ls","", "df"],"tag":7},{"id":"b","commands":[]}]"#).unwrap();
        let mut s = Snippets::load(path.clone());
        assert_eq!((s.items()[0].script().as_str(), s.items()[0].line_count()), ("ls\n\ndf", 2));
        s.save(Some("a"), " A2 ", " d ", "uptime  \n\nw").unwrap();
        let back = Snippets::load(path);
        let a = &back.items()[0];
        assert_eq!((a.name.as_str(), a.description.as_str(), a.commands.clone()), ("A2", "d", vec!["uptime".to_string(), "w".to_string()]));
        assert_eq!(a.other["tag"], 7);
        assert!(!a.modified_at.is_empty());
        assert_eq!(back.items().len(), 2);
    }

    #[test]
    fn a_new_snippet_goes_first_and_delete_removes_it() {
        let (_dir, path) = file();
        std::fs::write(&path, "[]").unwrap();
        let mut s = Snippets::load(path.clone());
        assert!(s.items().is_empty(), "an empty list stays empty");
        s.save(None, "one", "", "a").unwrap();
        s.save(None, "two", "", "b").unwrap();
        assert_eq!(s.items().iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["two", "one"]);
        assert_ne!(s.items()[0].id, s.items()[1].id);
        let id = s.items()[0].id.clone();
        s.delete(&id).unwrap();
        assert_eq!(Snippets::load(path).items().len(), 1);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_as_it_is() {
        let (_dir, path) = file();
        std::fs::write(&path, "[{oops").unwrap();
        let mut s = Snippets::load(path.clone());
        assert!(s.items().is_empty() && s.broken().is_some());
        assert!(s.save(None, "x", "", "a").is_err());
        assert!(s.items().is_empty());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "[{oops");
    }
}
