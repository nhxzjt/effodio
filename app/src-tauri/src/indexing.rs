//! Indexing runs: starting the helper on the chosen folders, reporting its progress to the windows, and the folder
//! watcher that reads changed files as they change.

use super::*;

pub(crate) fn publish(app: &AppHandle) {
    let current = state(app).index_state.lock().unwrap().clone();
    let _ = app.emit("index", &current);
    if let Some(tray) = app.tray_by_id("main") {
        let tip = if current.running && current.total > 0 {
            format!("Effodio — reading {} of {}", current.done.min(current.total), current.total)
        } else if current.paused {
            "Effodio — paused".to_string()
        } else {
            "Effodio".to_string()
        };
        let _ = tray.set_tooltip(Some(&tip));
    }
    if let Some(item) = state(app).pause_item.lock().unwrap().as_ref() {
        let _ = item.set_text(if current.paused { "Resume indexing" } else { "Pause indexing" });
    }
}

/// How many runs are started again by themselves after one that ended without a word.
const BROKEN_RUNS: usize = 3;

pub(crate) fn on_index_event(app: &AppHandle, event: &Value) {
    {
        let shared = state(app);
        let mut current = shared.index_state.lock().unwrap();
        match event["event"].as_str().unwrap_or_default() {
            "crawling" => current.phase = "crawling".into(),
            "loading" => current.phase = "loading".into(),
            "started" => {
                current.phase = "reading".into();
                current.total = event["total"].as_u64().unwrap_or(0) as usize;
                current.done = 0;
                current.failed = 0;
            }
            "deepening" => {
                current.phase = "deepening".into();
                current.total = event["total"].as_u64().unwrap_or(0) as usize;
                current.done = 0;
            }
            "file" | "failed" => {
                current.done = event["done"].as_u64().unwrap_or(0) as usize;
                current.total = event["total"].as_u64().unwrap_or(current.total as u64) as usize;
                current.current = event["path"].as_str().map(str::to_string);
                if event["event"] == "failed" {
                    current.failed += 1;
                }
            }
            "no_reader" => current.no_reader = event["reason"].as_str().map(str::to_string),
            "finished" => {
                if event["stopped"].as_bool() != Some(true) {
                    current.no_reader = event["no_reader"].as_str().map(str::to_string);
                }
                shared.broken_runs.store(0, Ordering::Relaxed);
                current.last_indexed = event["indexed"].as_u64().unwrap_or(0) as usize;
                current.finished_at = Some(now());
                current.error = None;
            }
            "error" => {
                current.error = event["error"].as_str().map(str::to_string);
                // It ended in the middle of something. A run from the start goes on with the other files and comes back
                // to that one last (the helper keeps count); three in a row are not about a file any more.
                if event["died"].as_bool() == Some(true)
                    && shared.broken_runs.fetch_add(1, Ordering::Relaxed) < BROKEN_RUNS
                {
                    shared.again.store(true, Ordering::Relaxed);
                }
            }
            _ => {}
        }
    }
    publish(app);
}

/// Starts a run unless one is under way: a full pass over the chosen folders, or just `paths` the watcher saw.
pub(crate) fn start_index(app: &AppHandle, paths: Option<Vec<PathBuf>>) {
    let shared = state(app);
    if crate::vault::locked() || shared.quitting.load(Ordering::Relaxed) {
        return;
    }
    let settings = Config::load();
    let waiting_for = if !model_ready() {
        Some("model")
    } else if settings.paused {
        Some("paused")
    } else if settings.only_on_power && !native::on_power() {
        Some("battery")
    } else {
        shared.rest.lock().unwrap().map(|reason| reason.word())
    };
    {
        let mut current = shared.index_state.lock().unwrap();
        current.paused = settings.paused;
        current.waiting_for = waiting_for.map(str::to_string);
        if current.running {
            if paths.is_none() {
                shared.again.store(true, Ordering::Relaxed);
            } else if let Some(paths) = paths {
                shared.dirty.lock().unwrap().0.extend(paths);
            }
            return;
        }
        if waiting_for.is_some() || settings.roots.is_empty() {
            if matches!(waiting_for, Some("battery" | "fullscreen" | "saver" | "load")) {
                // Nothing is lost: what was asked for is done when the resting ends.
                shared.owed.store(true, Ordering::Relaxed);
            }
            drop(current);
            publish(app);
            return;
        }
        current.running = true;
        current.phase = "crawling".into();
        current.error = None;
        current.current = None;
    }
    let mut arguments: Vec<String> = vec![if paths.is_some() { "touch".into() } else { "index".into() }];
    if let Some(paths) = &paths {
        arguments.extend(paths.iter().map(|path| path.to_string_lossy().into_owned()));
    }
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let (events, ended) = (app.clone(), app.clone());
    let task = Task::start(
        &arguments,
        &shared.job,
        move |event| on_index_event(&events, &event),
        move || {
            let shared = state(&ended);
            *shared.index.lock().unwrap() = None;
            {
                let mut current = shared.index_state.lock().unwrap();
                current.running = false;
                current.phase = "idle".into();
                current.current = None;
            }
            publish(&ended);
            let _ = ended.emit("index-finished", ());
            if shared.again.swap(false, Ordering::Relaxed) {
                start_index(&ended, None);
            }
        },
    );
    match task {
        Ok(task) => *shared.index.lock().unwrap() = Some(task),
        Err(error) => {
            let mut current = shared.index_state.lock().unwrap();
            current.running = false;
            current.phase = "idle".into();
            current.error = Some(error.to_string());
        }
    }
    publish(app);
}

/// Watches the chosen folders; what changes is read a few seconds after things go quiet.
pub(crate) fn watch(app: &AppHandle) {
    use notify::{event::ModifyKind, EventKind, RecursiveMode, Watcher};
    let settings = Config::load();
    let handle = app.clone();
    let watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        let Ok(event) = result else { return };
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        let shared = state(&handle);
        let mut dirty = shared.dirty.lock().unwrap();
        let is_plain_change = matches!(event.kind, EventKind::Modify(kind) if !matches!(kind, ModifyKind::Name(_)));
        for path in event.paths {
            if is_plain_change && (dirty.0.contains(&path) || is_shown_folder(&path)) {
                continue;
            }
            // The index's own files and Office's lock files change all the time.
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if name.starts_with("~$") || name.ends_with(".tmp") || name.ends_with(".crdownload") {
                continue;
            }
            dirty.0.insert(path);
        }
        dirty.1 = Instant::now();
    });
    let Ok(mut watcher) = watcher else { return };
    let away = settings.root_paths().into_iter().filter(|root| watcher.watch(root, RecursiveMode::Recursive).is_err());
    let away = away.collect();
    let shared = state(app);
    *shared.watcher.lock().unwrap() = Some(watcher);
    *shared.away.lock().unwrap() = away;
}

fn is_shown_folder(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|about| about.is_dir() && !effodio_core::rules::is_hidden(&about))
}

fn turned(roots: &[PathBuf], away: &[PathBuf], is_away: impl Fn(&Path) -> bool) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let turned = roots.iter().filter(|root| is_away(root) != away.contains(root)).cloned();
    turned.partition(|root| !away.contains(root))
}

pub(crate) fn drives_loop(app: AppHandle) {
    use notify::{RecursiveMode, Watcher};
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(10));
        let shared = state(&app);
        let known = shared.away.lock().unwrap().clone();
        let (left, back) = turned(&Config::load().root_paths(), &known, effodio_core::crawler::is_away);
        if left.is_empty() && back.is_empty() {
            continue;
        }
        let mut is_any_back = false;
        {
            let mut watcher = shared.watcher.lock().unwrap();
            let Some(watcher) = watcher.as_mut() else { continue };
            let mut away = shared.away.lock().unwrap();
            for root in left {
                let _ = watcher.unwatch(&root);
                away.push(root);
            }
            for root in back {
                if watcher.watch(&root, RecursiveMode::Recursive).is_ok() {
                    away.retain(|other| *other != root);
                    is_any_back = true;
                }
            }
        }
        if is_any_back {
            start_index(&app, None);
        }
    });
}

pub(crate) fn watch_loop(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(2));
        let shared = state(&app);
        if shared.index_state.lock().unwrap().running {
            continue;
        }
        let paths: Vec<PathBuf> = {
            let mut dirty = shared.dirty.lock().unwrap();
            if dirty.0.is_empty() || dirty.1.elapsed() < Duration::from_secs(3) {
                continue;
            }
            dirty.0.drain().collect()
        };
        // A command line holds about 32,000 characters: past that, a full pass finds the changes itself.
        let length: usize = paths.iter().map(|path| path.as_os_str().len() + 3).sum();
        if paths.len() > 150 || length > 20_000 {
            start_index(&app, None);
        } else {
            start_index(&app, Some(paths));
        }
    });
}

/// Looks at the computer every few seconds (a handful of system calls, measured in the notes of the stage) and lets a run
/// rest while a full-screen program or presentation has the screen, while battery saver is on, or while others use most of
/// the processor. A rest is only ever a pause between two files: nothing is cut off, and the run goes on by itself.
pub(crate) fn rest_loop(app: AppHandle) {
    std::thread::spawn(move || {
        let mut probe = effodio_core::rest::Probe::default();
        let mut rest = effodio_core::rest::Rest::default();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let shared = state(&app);
            let own = shared.index.lock().unwrap().as_ref().and_then(|task| task.pid());
            let reason = rest.step(probe.look(own));
            let changed = {
                let mut known = shared.rest.lock().unwrap();
                let changed = *known != reason;
                *known = reason;
                changed
            };
            if !changed {
                go_on_with_what_is_owed(&app, reason.is_some());
                continue;
            }
            let paused_by_person = Config::load().paused;
            let running = {
                let mut current = shared.index_state.lock().unwrap();
                if current.running {
                    if reason.is_some() {
                        current.waiting_for = reason.map(|r| r.word().to_string());
                    } else if matches!(current.waiting_for.as_deref(), Some("fullscreen" | "saver" | "load")) {
                        current.waiting_for = None;
                    }
                }
                current.running
            };
            if running {
                if let Some(task) = shared.index.lock().unwrap().as_ref() {
                    if reason.is_some() {
                        task.tell("pause");
                    } else if !paused_by_person {
                        task.tell("resume");
                    }
                }
            } else if reason.is_none() {
                let mut current = shared.index_state.lock().unwrap();
                if matches!(current.waiting_for.as_deref(), Some("fullscreen" | "saver" | "load")) {
                    current.waiting_for = None;
                }
            }
            go_on_with_what_is_owed(&app, reason.is_some());
            publish(&app);
        }
    });
}

fn go_on_with_what_is_owed(app: &AppHandle, is_resting: bool) {
    let shared = state(app);
    if is_resting || !shared.owed.load(Ordering::Relaxed) || shared.index_state.lock().unwrap().running {
        return;
    }
    let settings = Config::load();
    if settings.paused || (settings.only_on_power && !native::on_power()) {
        return;
    }
    shared.owed.store(false, Ordering::Relaxed);
    start_index(app, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_is_noticed_once_when_it_goes_and_once_when_it_is_back() {
        let (disk, stick) = (PathBuf::from("C:/Photos"), PathBuf::from("E:/Photos"));
        let roots = [disk.clone(), stick.clone()];
        let none: Vec<PathBuf> = Vec::new();
        assert_eq!(turned(&roots, &[], |root| root == stick), (vec![stick.clone()], none.clone()));
        assert_eq!(turned(&roots, std::slice::from_ref(&stick), |root| root == stick), (none.clone(), none.clone()));
        assert_eq!(turned(&roots, std::slice::from_ref(&stick), |_| false), (none, vec![stick]));
    }

    #[test]
    fn a_changed_folder_entry_is_told_from_a_changed_file() {
        let folder = std::env::temp_dir().join(format!("effodio-shown-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), "x").unwrap();
        assert!(is_shown_folder(&folder));
        assert!(!is_shown_folder(&folder.join("a.txt")) && !is_shown_folder(&folder.join("gone")));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
