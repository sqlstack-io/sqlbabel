//! `run`: a question a line in, an answer a line out.

use std::io::{BufRead, Write};

use crate::forms::_helpers::show::show;
use crate::forms::models::Asked;

/// Reads one JSON question a line from standard input and answers each on a line of its own.
pub fn run() -> std::io::Result<()> {
    let mut output = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let asked: Asked = serde_json::from_str(&line?)?;
        writeln!(output, "{}", serde_json::to_string(&show(&asked))?)?;
    }
    Ok(())
}
