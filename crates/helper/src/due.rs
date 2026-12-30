use crate::serve::Session;
use anyhow::{anyhow, Result};
use effodio_core::due::{self, Day, Row};
use effodio_core::store::Store;
use serde_json::{json, Value};

const LATE: i64 = 14;

fn asked_day(request: &Value) -> Day {
    request["today"].as_str().and_then(Day::parse).unwrap_or_else(due::today)
}

fn rows(store: &Store, today: Day, ahead: Option<i64>, with_done: bool) -> Result<Vec<Row>> {
    let to = ahead.map(|days| Day::from_number(today.number() + days));
    due::list(&store.db, Day::from_number(today.number() - LATE), to, with_done)
}

fn look_at_all(store: &mut Store) -> Result<()> {
    while due::look(&mut store.db, 500, due::at_home())?.left > 0 {}
    Ok(())
}

pub fn handle(store: &mut Store, request: &Value) -> Option<Result<Value>> {
    let today = asked_day(request);
    let answer = match request["op"].as_str()? {
        "due_look" => {
            let limit = request["limit"].as_u64().unwrap_or(300).clamp(1, 2000) as usize;
            due::look(&mut store.db, limit, due::at_home()).map(|step| json!(step))
        }
        "due_list" => rows(store, today, request["ahead"].as_i64(), request["done"].as_bool().unwrap_or(false))
            .map(|rows| json!({"today": today.to_string(), "rows": rows})),
        "due_done" => (|| {
            let row = request["row"].as_i64().ok_or_else(|| anyhow!("which line?"))?;
            due::set_done(&store.db, row, request["done"].as_bool().unwrap_or(true))?;
            Ok(json!({}))
        })(),
        "due_clear" => due::clear(&store.db).map(|()| json!({})),
        "due_calendar" => (|| {
            let only = request["row"].as_i64();
            let mut all = due::list(&store.db, today, None, false)?;
            all.retain(|row| only.is_none_or(|id| id == row.id));
            Ok(json!({"text": due::calendar(&all, today), "count": all.len()}))
        })(),
        "due_tell" => (|| {
            look_at_all(store)?;
            let found = due::to_tell(&store.db, today)?;
            due::told(&store.db, &found)?;
            let rows: Vec<Value> = found.iter().map(|(row, left)| json!({"row": row, "left": left})).collect();
            Ok(json!({"rows": rows}))
        })(),
        _ => return None,
    };
    Some(answer)
}

pub fn left(row: &Row, today: Day) -> String {
    let Some(day) = Day::parse(&row.day) else { return String::new() };
    match day.number() - today.number() {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        days if days < 0 => format!("{} days ago", -days),
        days if days < 60 => format!("in {days} days"),
        days if days < 730 => format!("in {} months", days / 30),
        days => format!("in {} years", days / 365),
    }
}

pub fn print(session: &mut Session, ahead: Option<i64>, is_json: bool) -> Result<()> {
    let store = session.store();
    look_at_all(store)?;
    let today = due::today();
    let rows = rows(store, today, ahead, false)?;
    if is_json {
        println!("{}", json!({"today": today.to_string(), "rows": rows}));
        return Ok(());
    }
    if rows.is_empty() {
        println!("Nothing in your files is coming up.");
    }
    for row in rows {
        let page = row.page.map(|page| format!(" · page {page}")).unwrap_or_default();
        let other = row.other.as_ref().map(|other| format!(" (or {other}, the file does not say)")).unwrap_or_default();
        println!("{}  {}{other}", row.day, left(&row, today));
        println!("    {}{}{}", row.before, row.date, row.after);
        println!("    {}{page}", row.path);
    }
    Ok(())
}
