use crate::readers::{media, sandbox};
use crate::store::{Store, CRASHED_START};
use anyhow::Result;
use rayon::prelude::*;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const SETTLED: &str = "deep_films_and_phone_pictures_read";
const AT_A_TIME: usize = 32;

pub fn what_was_misread(store: &mut Store, stop: &AtomicBool) -> Result<usize> {
    if store.meta(SETTLED)?.is_some() || media::ffprobe().is_none() {
        return Ok(0);
    }
    let mut again = refused_phone_pictures(store)?;
    for films in films(store)?.chunks(AT_A_TIME) {
        if stop.load(Ordering::Relaxed) {
            return Ok(0);
        }
        let deep: Vec<i64> =
            films.par_iter().filter(|(_, path)| has_deep_colour(path)).map(|(file, _)| *file).collect();
        again.extend(deep);
    }
    store.read_again(&again)?;
    store.set_meta(SETTLED, "1")?;
    Ok(again.len())
}

fn has_deep_colour(path: &str) -> bool {
    media::probe(Path::new(path)).is_ok_and(|probe| probe.deep_colour)
}

fn films(store: &Store) -> Result<Vec<(i64, String)>> {
    let mut select = store.db.prepare("SELECT id, path FROM files WHERE kind = 'video' AND state != 'pending'")?;
    let rows = select.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn refused_phone_pictures(store: &Store) -> Result<Vec<i64>> {
    let mut select = store.db.prepare(
        "SELECT id, COALESCE(error, '') FROM files WHERE state = 'failed'
         AND (path LIKE '%.heic' OR path LIKE '%.heif' OR path LIKE '%.avif')",
    )?;
    let rows = select.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
    let refused: Vec<(i64, String)> = rows.collect::<rusqlite::Result<_>>()?;
    let dangerous = |error: &str| error.starts_with(CRASHED_START) || error.starts_with(sandbox::UNREADABLE_START);
    Ok(refused.into_iter().filter(|(_, error)| !dangerous(error)).map(|(file, _)| file).collect())
}
