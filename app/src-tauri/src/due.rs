use crate::{permitted, show_main, state, text};
use effodio_core::config::Config;
use effodio_core::rest::Reason;
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt as _;
use tauri_winrt_notification::Toast;

const FIRST_LOOK: Duration = Duration::from_secs(120);
const BETWEEN_LOOKS: Duration = Duration::from_secs(1800);
const TOASTS_AT_ONCE: usize = 3;
const NO_WINDOW: u32 = 0x0800_0000;

fn is_vietnamese(config: &Config) -> bool {
    match config.language.as_str() {
        "vi" => true,
        "en" => false,
        _ => sys_language().starts_with("vi"),
    }
}

fn sys_language() -> String {
    let mut name = [0u16; 85];
    let length = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    String::from_utf16_lossy(&name[..length.max(1) as usize - 1]).to_lowercase()
}

pub(crate) fn when(left: i64, vietnamese: bool) -> String {
    match (left, vietnamese) {
        (0, false) => "Today".into(),
        (1, false) => "Tomorrow".into(),
        (days, false) => format!("In {days} days"),
        (0, true) => "Hôm nay".into(),
        (1, true) => "Ngày mai".into(),
        (days, true) => format!("Còn {days} ngày"),
    }
}

fn what(kind: &str, vietnamese: bool) -> &'static str {
    match (kind, vietnamese) {
        ("pay", false) => "to pay",
        ("ends", false) => "ends",
        ("renews", false) => "renews",
        ("meet", false) => "appointment",
        (_, false) => "due",
        ("pay", true) => "phải trả",
        ("ends", true) => "hết hạn",
        ("renews", true) => "gia hạn",
        ("meet", true) => "có hẹn",
        (_, true) => "đến hạn",
    }
}

fn tell(app: &AppHandle, title: &str, body: &str) {
    let opened = app.clone();
    let _ = Toast::new(&app.config().identifier)
        .title(title)
        .text1(body)
        .on_activated(move |_| {
            show_main(&opened, Some("due"), None);
            Ok(())
        })
        .show();
}

fn look(app: &AppHandle) {
    let config = Config::load();
    if !(config.due && config.due_tell && config.setup_done) || crate::vault::locked() {
        return;
    }
    if *state(app).rest.lock().unwrap() == Some(Reason::Fullscreen) {
        return;
    }
    let Ok(answer) = state(app).serve.ask(json!({"op": "due_tell"}), Duration::from_secs(180)) else { return };
    let rows = answer["rows"].as_array().cloned().unwrap_or_default();
    let vietnamese = is_vietnamese(&config);
    for told in rows.iter().take(TOASTS_AT_ONCE) {
        let row = &told["row"];
        let path = row["path"].as_str().unwrap_or_default();
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        let left = told["left"].as_i64().unwrap_or(0);
        let title =
            format!("{}: {}", when(left, vietnamese), what(row["kind"].as_str().unwrap_or_default(), vietnamese));
        tell(app, &title, name);
    }
    let more = rows.len().saturating_sub(TOASTS_AT_ONCE);
    if more > 0 {
        let body = if vietnamese { format!("và {more} ngày nữa") } else { format!("and {more} more") };
        tell(app, "Effodio", &body);
    }
}

pub(crate) fn due_loop(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_LOOK);
        loop {
            look(&app);
            std::thread::sleep(BETWEEN_LOOKS);
        }
    });
}

#[tauri::command(async)]
pub fn due_save(app: AppHandle, row: Option<i64>) -> Result<Option<u64>, String> {
    let shared = state(&app);
    let made = shared.serve.ask(json!({"op": "due_calendar", "row": row}), Duration::from_secs(60)).map_err(text)?;
    shared.pinned.store(true, Ordering::Relaxed);
    let picked =
        app.dialog().file().set_file_name("effodio-dates.ics").add_filter("Calendar", &["ics"]).blocking_save_file();
    shared.pinned.store(false, Ordering::Relaxed);
    let Some(file) = picked.and_then(|path| path.into_path().ok()) else { return Ok(None) };
    std::fs::write(file, made["text"].as_str().unwrap_or_default()).map_err(text)?;
    Ok(made["count"].as_u64())
}

fn rotae() -> Option<PathBuf> {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut folder = [0u16; 1024];
    let mut size = std::mem::size_of_val(&folder) as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Rotae"),
            w!("InstallLocation"),
            RRF_RT_REG_SZ,
            None,
            Some(folder.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if read.is_err() {
        return None;
    }
    let folder = String::from_utf16_lossy(&folder[..(size as usize / 2).saturating_sub(1)]);
    let program = PathBuf::from(folder.trim_matches('"')).join("rotae.exe");
    program.is_file().then_some(program)
}

#[tauri::command(async)]
pub fn rotae_here() -> bool {
    rotae().is_some()
}

#[tauri::command(async)]
pub fn rotae_open(app: AppHandle, path: String) -> Result<Value, String> {
    let path = permitted(&app, &path)?;
    let Some(program) = rotae() else { return Ok(json!({"opened": false})) };
    Command::new(program).arg("--open").arg(path).creation_flags(NO_WINDOW).spawn().map_err(text)?;
    Ok(json!({"opened": true}))
}

#[cfg(test)]
mod tests {
    use super::{what, when};

    #[test]
    fn a_notice_reads_as_a_sentence_in_both_languages() {
        assert_eq!(format!("{}: {}", when(6, false), what("ends", false)), "In 6 days: ends");
        assert_eq!(format!("{}: {}", when(1, true), what("pay", true)), "Ngày mai: phải trả");
        assert_eq!(format!("{}: {}", when(0, false), what("due", false)), "Today: due");
    }
}
