use effodio_core::due::{reading, scan, Order};
use std::io::{BufRead, Write};

fn main() -> anyhow::Result<()> {
    let at_home = if std::env::args().any(|word| word == "day-first") { Order::DayFirst } else { Order::MonthFirst };
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for line in std::io::stdin().lock().lines() {
        let request: serde_json::Value = serde_json::from_str(&line?)?;
        let text = request["text"].as_str().unwrap_or_default().to_string();
        let how = reading(std::slice::from_ref(&text), at_home);
        let found: Vec<serde_json::Value> = scan(&text, how)
            .into_iter()
            .map(|found| {
                serde_json::json!({
                    "day": found.day.to_string(),
                    "other": found.other.map(|day| day.to_string()),
                    "month": found.is_month,
                    "kind": found.kind.as_str(),
                    "label": found.label,
                    "line": found.line,
                })
            })
            .collect();
        writeln!(out, "{}", serde_json::json!({"id": request["id"], "found": found}))?;
    }
    Ok(())
}
