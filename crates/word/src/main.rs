use std::process::{exit, Command};

const WORDS: [&str; 7] = ["find", "ask", "due", "help", "--help", "-h", "--version"];

fn main() {
    let words: Vec<_> = std::env::args_os().skip(1).collect();
    let first = words.first().and_then(|word| word.to_str()).unwrap_or_default();
    let is_question = WORDS.contains(&first);
    let name = if is_question { "effodio-helper.exe" } else { "effodio.exe" };
    let program = std::env::current_exe().ok().and_then(|own| Some(own.parent()?.join(name)));
    let Some(program) = program else { exit(1) };
    let mut command = Command::new(&program);
    command.args(&words);
    let started = if is_question {
        command.status().map(|status| status.code().unwrap_or(1))
    } else {
        command.spawn().map(|_| 0)
    };
    match started {
        Ok(code) => exit(code),
        Err(error) => {
            eprintln!("{} could not be started: {error}", program.display());
            exit(1);
        }
    }
}
