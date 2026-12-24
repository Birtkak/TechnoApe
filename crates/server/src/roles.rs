//! Server: roles (lane C, the developer's call 2026-11-27). On singleplayer's server every player is an admin
//! (`Server::admin_all`); on a dedicated one too for now (ADR 0271), and with `roles=1` only its operators, named on the console (`op <name>`, `deop <name>`)
//! and kept beside the save as `<save>.ops`, one name a line. Everyone else plays survival: the commands that change
//! only the player itself (`anyones`) are theirs, the rest an admin's.
use super::*;

/// Whether `cmd` (a chat command without its slash) is one any player may run: help, its look, its journal, who is
/// online and the time read (not set).
pub(super) fn anyones(cmd: &str) -> bool {
    let w: Vec<&str> = cmd.split_whitespace().collect();
    match w.first().map(|s| s.to_lowercase()).as_deref() {
        None | Some("help" | "look" | "sleep" | "players" | "sign") => true,
        Some("journal" | "time") => w.len() == 1,
        _ => false,
    }
}

impl Server {
    /// Whether client `i` is an admin: everyone on singleplayer's server, an operator on a dedicated one.
    pub(super) fn admin(&self, i: usize) -> bool {
        self.admin_all || self.ops.contains(&self.clients[i].player.name)
    }

    /// The operators' file: the save's, `.ops` for `.sav`; none without a save.
    fn ops_path(&self) -> Option<std::path::PathBuf> {
        self.autosave.as_ref().map(|(p, _)| p.with_extension("ops"))
    }

    /// Reads the operators kept beside the save (none when it is not there; unreadable, set aside: `read_beside`).
    pub fn read_ops(&mut self) {
        self.ops.clear();
        let Some((save, _)) = self.autosave.clone() else { return };
        state::read_beside(&save, "ops", |b| {
            let text = std::str::from_utf8(b).map_err(|e| e.to_string())?;
            self.ops = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
            Ok(())
        });
    }

    /// A line typed on the server's console: `op <name>` makes an operator, `deop <name>` takes it back (in
    /// survival again if online), `ops` lists them. The answer to print.
    pub fn console(&mut self, line: &str) -> String {
        let w: Vec<&str> = line.split_whitespace().collect();
        // (the name as typed after the verb, inner spaces kept: a name is matched whole)
        let name = line.trim().split_once(char::is_whitespace).map_or("", |(_, n)| n.trim()).to_string();
        let answer = match (w.first().copied(), name.is_empty()) {
            (Some("op"), false) => {
                self.ops.insert(name.clone());
                format!("{name} is an operator")
            }
            (Some("deop"), false) => {
                self.ops.remove(&name);
                if let Some(i) = self.clients.iter().position(|c| c.player.name == name) {
                    self.demote(i);
                }
                format!("{name} is no operator")
            }
            (Some("ops"), _) => return format!("operators: {}", self.ops.iter().cloned().collect::<Vec<_>>().join(", ")),
            _ => return "console: op <name>, deop <name>, ops, stop".into(),
        };
        self.log_roles();
        if let Some(p) = self.ops_path() {
            let text: String = self.ops.iter().map(|n| format!("{n}\n")).collect();
            if let Err(e) = crate::save::synced(text.as_bytes(), &p.with_extension("ops.tmp"), &p) {
                return format!("{answer}, but {} was not written: {e}", p.display());
            }
        }
        answer
    }

    /// The roles now to the flight recorder (`Ev::Roles`).
    pub(super) fn log_roles(&mut self) {
        let ev = Ev::Roles { tick: self.tick, all: self.admin_all, ops: self.ops.iter().cloned().collect() };
        self.log(ev);
    }

    /// Client `i` back to survival when it is no admin (joined in creative, or its operator taken back).
    pub(super) fn demote(&mut self, i: usize) {
        // (their mode is their body's, not a player drone's)
        if !self.admin(i) {
            self.drop_avatar(i, None);
        }
        let c = &self.clients[i];
        if !self.admin(i) && (c.creative || c.spectator) {
            let answer = self.order(i, "playmode survival", &mut Vec::new());
            self.clients[i].link.send(ToClient::Chat(answer));
        }
    }
}
