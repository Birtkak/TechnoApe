//! A world's own page, by a right click on it in the world list: another name, a copy to try things in, or its removal.
//! A world is its save and what is kept beside it (`parts`); they are moved and copied whole or not at all.
use crate::menu::{safe_name, Menu};
use crate::App;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) const NAME: usize = 0;
const COPY: usize = 1;
const REMOVE: usize = 2;
pub(crate) const HINT: &str = "Click the name to change it. A copy is a world of its own, to try things in.";

/// What stands beside a save, under its stem (`world.herds`) and under its whole name (`world.sav.notes`).
const STEMMED: [&str; 8] = ["herds", "regions", "survey", "space", "charts", "cuts", "atmos", "ops"];
const NAMED: [&str; 3] = ["waypoints", "seen", "notes"];

/// Every file and folder world `save` may have, the save itself last: without it none of the others is a world.
fn parts(save: &Path) -> Vec<PathBuf> {
    let named = NAMED.map(|x| PathBuf::from(format!("{}.{x}", save.display())));
    STEMMED.map(|x| save.with_extension(x)).into_iter().chain(named).chain([save.into()]).collect()
}

/// The endings of what a server set aside of world `save` when it could not read it: `unread1` (a folder), `herds.bad1`.
fn set_aside(save: &Path) -> Vec<String> {
    let start = format!("{}.", save.file_stem().unwrap_or_default().to_string_lossy());
    let all = save.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten();
    let numbered = |x: &str, kind: &str| x.strip_prefix(kind).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    all.filter_map(|e| Some(e.file_name().to_str()?.strip_prefix(&start)?.to_string()))
        .filter(|x| numbered(x, "unread") || x.split_once('.').is_some_and(|(ext, bad)| STEMMED.contains(&ext) && numbered(bad, "bad")))
        .collect()
}

/// The file in folder `saves` that says which world is being moved where, while it is.
fn journal(saves: &Path) -> PathBuf {
    saves.join(".moving")
}

/// Moves a world of folder `saves` from `from` to `to`, whole or not at all: what had moved goes back when a later part cannot.
/// Cut short (the game killed, a part that will not go back), `finish_move` ends it at the next start.
pub(crate) fn move_world(saves: &Path, from: &Path, to: &Path) -> io::Result<()> {
    let note = journal(saves);
    crate::menu::write_over(&note.to_string_lossy(), &format!("{}\n{}\n", from.display(), to.display()))?;
    let aside = set_aside(from).into_iter().map(|x| (from.with_extension(&x), to.with_extension(&x)));
    // (the save is moved even when it is not there: that is the error)
    let all: Vec<_> = aside.chain(parts(from).into_iter().zip(parts(to)).filter(|(a, _)| a == from || a.exists())).collect();
    let mut moved: Vec<&(PathBuf, PathBuf)> = Vec::new();
    for m in &all {
        if let Err(e) = std::fs::rename(&m.0, &m.1) {
            if moved.iter().all(|(a, b)| std::fs::rename(b, a).is_ok()) {
                let _ = std::fs::remove_file(&note);
            }
            return Err(e);
        }
        moved.push(m);
    }
    let _ = std::fs::remove_file(&note);
    Ok(())
}

/// A move cut short is ended, so no world lies in two halves, and a copy cut short is cleared away: before the worlds are listed.
pub(crate) fn finish_move(saves: &Path) {
    let note = journal(saves);
    if let Some((from, to)) = std::fs::read_to_string(&note).ok().as_deref().and_then(|t| t.trim_end().split_once('\n')) {
        let (from, to) = (Path::new(from), Path::new(to));
        let aside = set_aside(from).into_iter().map(|x| (from.with_extension(&x), to.with_extension(&x)));
        // (nothing is written over: a part at both places stays at both)
        let left = aside.chain(parts(from).into_iter().zip(parts(to))).filter(|(a, b)| a.exists() && !b.exists());
        if left.map(|(a, b)| std::fs::rename(a, b)).filter(|r| r.is_err()).count() > 0 {
            return;
        }
        let _ = std::fs::remove_file(&note);
    }
    let _ = std::fs::remove_dir_all(saves.join(COPYING));
}

/// The folder a copy is made in.
const COPYING: &str = ".copying";

/// Whether nothing of a world lies at `save`: a part left behind would be taken for the new world's own.
pub(crate) fn free(save: &Path) -> bool {
    parts(save).iter().all(|p| !p.exists()) && set_aside(save).is_empty()
}

/// World `save` under the name `typed`, beside where it was: its new path, or why not.
pub(crate) fn rename_world(save: &str, typed: &str) -> Result<String, String> {
    let (from, name) = (Path::new(save), safe_name(typed));
    if name.is_empty() {
        return Err("A world needs a name of letters or digits.".into());
    }
    let to = from.with_file_name(format!("{name}.sav"));
    if to == from {
        return Ok(save.into());
    }
    // (only its capitals changed: on Windows the file found there is this one)
    let same = || matches!((from.canonicalize(), to.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if !free(&to) && !same() {
        return Err(format!("There is already a world called {name}."));
    }
    move_world(from.parent().unwrap_or(Path::new(".")), from, &to).map_err(|e| format!("It could not be renamed: {e}"))?;
    Ok(to.display().to_string().replace('\\', "/"))
}

/// The first free name for a copy of `save`: "world copy", then "world copy 2".
fn copy_path(save: &Path) -> PathBuf {
    let stem: String = save.file_stem().and_then(|s| s.to_str()).unwrap_or("world").chars().take(24).collect();
    let stem = stem.trim_end();
    (1..).map(|n| save.with_file_name(if n == 1 { format!("{stem} copy.sav") } else { format!("{stem} copy {n}.sav") })).find(|p| free(p)).unwrap()
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        std::fs::copy(from, to)?;
        // (on the disk before it is moved into the list: a power cut leaves no empty save there)
        return std::fs::File::options().write(true).open(to)?.sync_all();
    }
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        copy_tree(&e.path(), &to.join(e.file_name()))?;
    }
    Ok(())
}

/// Copies world `save`; the copy's path. It is made in a folder of its own and moved into the list once whole, so a copy cut short
/// (the game closed, a full disk) is never a world.
pub(crate) fn copy_world(save: &str) -> io::Result<PathBuf> {
    let from = Path::new(save);
    let to = copy_path(from);
    let saves = from.parent().unwrap_or(Path::new("."));
    let dir = saves.join(COPYING);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    let half = dir.join(to.file_name().unwrap_or_default());
    let made = (|| {
        let played = std::fs::metadata(from)?.modified()?;
        for (a, b) in parts(from).into_iter().zip(parts(&half)).filter(|(a, _)| a == from || a.exists()) {
            copy_tree(&a, &b)?;
        }
        if std::fs::metadata(from)?.modified()? != played || !free(&to) {
            return Err(io::Error::other("it was changed meanwhile; is it open in another game?"));
        }
        // (last played just before the world was, so the title's Continue stays with the one played)
        std::fs::File::options().write(true).open(&half)?.set_modified(played - std::time::Duration::from_secs(1))?;
        move_world(saves, &half, &to)
    })();
    // (a move that could not go back keeps its half for `finish_move`)
    if !journal(saves).exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    made.map(|()| to)
}

/// A copy being made on its own thread: of which world, and what comes of it (its path, and the list read again with it).
pub(crate) type Copying = (String, std::thread::JoinHandle<io::Result<(PathBuf, (Vec<String>, Vec<String>))>>);

pub(crate) fn rows(name: &str) -> Vec<String> {
    vec![format!("Name:  {name}"), "Copy this world".into(), "Remove this world".into(), "Back".into()]
}

impl App {
    /// The page of the world on row `k` of the list, if one is there.
    pub(crate) fn world_page(&mut self, k: usize) {
        if let Some(crate::menu::WayRow::One(w)) = crate::menu::waypoint_row(k, self.worlds.len()) {
            self.set_menu(Some(Menu::World(w)));
        }
    }

    pub(crate) fn world_press(&mut self, w: usize, row: usize) {
        self.submit(); // a name still typed is kept, Enter or not
        let Some(save) = self.worlds.get(w).cloned() else { return self.set_menu(Some(Menu::Worlds)) };
        match row {
            NAME if self.copy_waits() => {}
            NAME => self.edit = Some((NAME, crate::menu::world_name(&save).to_string())),
            COPY if !self.copy_waits() => {
                self.world_tell(format!("Copying {}...", crate::menu::world_name(&save)));
                let from = save.clone();
                self.copying = Some((save, std::thread::spawn(move || copy_world(&from).map(|to| (to, crate::menu::read_worlds())))));
                self.set_menu(Some(Menu::Worlds));
            }
            COPY => {}
            // (as if asked from the list's row 1: the removing row stands clear of this one)
            REMOVE => self.set_menu(Some(Menu::Remove(w, 1))),
            _ => self.set_menu(Some(Menu::Worlds)),
        }
    }

    /// Says `line` under the title of the worlds' pages (the chat is not drawn there), until the next press.
    pub(crate) fn world_tell(&mut self, line: String) {
        self.world_told = line.clone();
        self.note(line);
    }

    /// What the worlds' pages say under their title: the last told, else how the page works.
    pub(crate) fn world_hint(&self, page: Menu) -> String {
        match page {
            _ if !self.world_told.is_empty() => self.world_told.clone(),
            Menu::World(_) => HINT.into(),
            _ => "Click a world to play it, right click to rename, copy or remove it.".into(),
        }
    }

    /// The name typed on world `w`'s page.
    pub(crate) fn world_named(&mut self, w: usize, typed: &str) {
        let Some(save) = self.worlds.get(w).cloned() else { return };
        if typed.trim() == crate::menu::world_name(&save) || self.copy_waits() {
            return;
        }
        match rename_world(&save, typed) {
            Ok(to) => {
                self.worlds[w] = to;
                self.world_told.clear();
            }
            Err(why) => self.world_tell(why),
        }
    }

    /// Whether a copy is still being made, said so: no world is played, moved or copied until it is.
    pub(crate) fn copy_waits(&mut self) -> bool {
        if let Some((save, _)) = &self.copying {
            let line = format!("Still copying {}, a moment...", crate::menu::world_name(save));
            self.world_tell(line);
        }
        self.copying.is_some()
    }

    /// Each frame: a finished copy into the list.
    pub(crate) fn poll_copying(&mut self) {
        let Some((save, made)) = self.copying.take_if(|c| c.1.is_finished()) else { return };
        let line = match made.join() {
            Ok(Ok((to, list))) => {
                // (a page open on a world, or the keyboard's row, stays with that world: its place may have changed)
                let had = std::mem::replace(&mut self.worlds, list.0);
                self.world_notes = list.1;
                let now = |k: usize| had.get(k).and_then(|p| self.worlds.iter().position(|q| q == p));
                match self.menu {
                    Some(Menu::World(k)) => self.menu = Some(now(k).map_or(Menu::Worlds, Menu::World)),
                    Some(Menu::Remove(k, v)) => self.menu = Some(now(k).map_or(Menu::Worlds, |k| Menu::Remove(k, v))),
                    Some(Menu::Worlds) => self.sel = self.sel.map(|s| s.checked_sub(1).and_then(now).map_or(0, |k| k + 1)),
                    _ => {}
                }
                format!("Copied: {}", to.file_stem().unwrap_or_default().to_string_lossy())
            }
            Ok(Err(e)) => format!("{} could not be copied: {e}", crate::menu::world_name(&save)),
            Err(_) => format!("{} could not be copied", crate::menu::world_name(&save)),
        };
        self.world_tell(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("technoape-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A world with every part, its regions a folder with a file in it; each part says `text`.
    fn world(save: &Path, text: &str) {
        for p in parts(save) {
            let p = if p.extension().is_some_and(|x| x == "regions") {
                std::fs::create_dir_all(&p).unwrap();
                p.join("a.r")
            } else {
                p
            };
            std::fs::write(p, text).unwrap();
        }
    }

    fn says(save: &Path) -> Vec<String> {
        parts(save).into_iter().map(|p| if p.is_dir() { p.join("a.r") } else { p }).map(|p| std::fs::read_to_string(p).unwrap_or_default()).collect()
    }

    #[test]
    fn a_renamed_world_takes_everything_with_it_and_never_anothers_name() {
        let dir = folder("rename");
        let (a, b) = (dir.join("a.sav"), dir.join("b.sav"));
        world(&a, "first");
        world(&b, "second");
        assert!(rename_world(a.to_str().unwrap(), "b").unwrap_err().contains("already"));
        assert!(rename_world(a.to_str().unwrap(), " ?/ ").is_err(), "no name");
        std::fs::write(dir.join("left.herds"), "of a world long gone").unwrap();
        assert!(rename_world(a.to_str().unwrap(), "left").is_err(), "it would take those animals for its own");
        assert!(says(&a).iter().all(|t| t == "first") && says(&b).iter().all(|t| t == "second"));
        let to = rename_world(a.to_str().unwrap(), " My: base ").unwrap();
        assert!(to.ends_with("/My base.sav"), "{to}");
        assert!(free(&a) && says(Path::new(&to)).iter().all(|t| t == "first"));
        assert_eq!(rename_world(&to, "My base").unwrap(), to);
        let lower = rename_world(&to, "my base").unwrap();
        assert!(says(Path::new(&lower)).iter().all(|t| t == "first"), "only its capitals");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_move_cut_short_is_ended_at_the_next_start() {
        let dir = folder("moving");
        let (a, b) = (dir.join("a.sav"), dir.join("b.sav"));
        world(&a, "first");
        std::fs::write(dir.join("a.herds.bad1"), "first").unwrap();
        std::fs::write(dir.join("a.unread2"), "first").unwrap();
        // killed after two parts
        std::fs::write(journal(&dir), format!("{}\n{}\n", a.display(), b.display())).unwrap();
        for x in ["herds", "regions"] {
            std::fs::rename(a.with_extension(x), b.with_extension(x)).unwrap();
        }
        finish_move(&dir);
        assert!(free(&a) && says(&b).iter().all(|t| t == "first") && !journal(&dir).exists());
        assert!(dir.join("b.herds.bad1").exists() && dir.join("b.unread2").exists(), "what was set aside goes along");
        std::fs::write(&a, "new").unwrap();
        finish_move(&dir);
        assert!(a.exists(), "no move, nothing to end");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_copy_is_whole_or_not_there() {
        let dir = folder("copy");
        let a = dir.join("a.sav");
        world(&a, "first");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(5000);
        std::fs::File::options().write(true).open(&a).unwrap().set_modified(old).unwrap();
        // what a copy cut short left is no part of the next
        std::fs::create_dir_all(dir.join(".copying")).unwrap();
        std::fs::write(dir.join(".copying/a copy.ops"), "half").unwrap();
        let first = copy_world(a.to_str().unwrap()).unwrap();
        assert_eq!(first, dir.join("a copy.sav"));
        assert!(says(&first).iter().all(|t| t == "first") && says(&a).iter().all(|t| t == "first"));
        let when = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
        assert!(when(&first).duration_since(when(&a)).unwrap_or_default().is_zero(), "played before the world was");
        assert_eq!(copy_world(a.to_str().unwrap()).unwrap(), dir.join("a copy 2.sav"));
        // one that fails leaves nothing
        assert!(copy_world(dir.join("none.sav").to_str().unwrap()).is_err());
        assert!(free(&dir.join("none copy.sav")) && !dir.join(".copying").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_removing_row_is_not_under_the_click_that_asked() {
        for (w, h) in [(1920.0, 1080.0), (800.0, 600.0), (1280.0, 720.0)] {
            let from = crate::hud::menu_boxes(w, h, &rows("a world"), &[])[REMOVE];
            let to = crate::hud::card_boxes(w, h, &crate::menu::remove_rows("a world", 1))[crate::menu::remove_row(1)];
            assert!(from[1] >= to[1] + to[3] || to[1] >= from[1] + from[3], "{w}x{h}: {from:?} {to:?}");
        }
    }
}
