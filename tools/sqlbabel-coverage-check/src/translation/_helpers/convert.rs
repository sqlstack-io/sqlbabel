//! One case's conversion in its own `sqlbabel convert` process, bounded in time and memory.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use crate::translation::constants::CONVERSION_MEMORY_KIB;
use crate::translation::models::ConvertOutput;

/// Writes `sql` to convert's stdin, closes it, and reads its whole report from stdout.
fn exchange(mut input: ChildStdin, mut output: ChildStdout, sql: &str) -> std::io::Result<String> {
    input.write_all(sql.as_bytes())?;
    drop(input);
    let mut text = String::new();
    output.read_to_string(&mut text)?;
    Ok(text)
}

/// How to run `sqlbabel convert`: the binary, the configuration, and the time each case may take.
pub(crate) struct Converter<'a> {
    pub(crate) binary: &'a Path,
    pub(crate) config: &'a Path,
    pub(crate) bound: Duration,
}

impl Converter<'_> {
    /// Conversion's report on `sql`, in the `project` folder when given, or why it gave none.
    pub(crate) fn convert(
        &self,
        sql: &str,
        project: Option<&Path>,
    ) -> Result<ConvertOutput, String> {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(format!(
                "ulimit -v {CONVERSION_MEMORY_KIB} && exec \"$0\" \"$@\""
            ))
            .arg(self.binary)
            .args(["convert", "--json", "--config"])
            .arg(self.config);
        if let Some(project) = project {
            command.arg("--project").arg(project);
        }
        command
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command
            .spawn()
            .map_err(|error| format!("cannot start sqlbabel convert: {error}"))?;
        let input = child.stdin.take().ok_or("no stdin")?;
        let output = child.stdout.take().ok_or("no stdout")?;
        let (sender, received) = channel();
        let sql: String = sql.to_owned();
        std::thread::spawn(move || {
            let _ = sender.send(exchange(input, output, &sql));
        });
        let text: std::io::Result<String> = match received.recv_timeout(self.bound) {
            Ok(text) => text,
            Err(RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("timeout after {} s", self.bound.as_secs()));
            }
            Err(RecvTimeoutError::Disconnected) => Err(std::io::ErrorKind::BrokenPipe.into()),
        };
        let status = child
            .wait()
            .map_err(|error| format!("sqlbabel convert: {error}"))?;
        match (status.code(), text) {
            (Some(0 | 1), Ok(text)) => serde_json::from_str(&text)
                .map_err(|error| format!("unreadable convert report: {error}")),
            (Some(0 | 1), Err(error)) => Err(format!("no convert report: {error}")),
            (code, _) => Err(format!(
                "sqlbabel convert exited {}",
                code.map_or_else(|| "on a signal".to_owned(), |code| code.to_string())
            )),
        }
    }
}
