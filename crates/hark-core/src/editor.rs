//! Your own editor, opened on some text the way git does it for a commit message.

use std::{env, fs, io, path::PathBuf};

use thiserror::Error;

use crate::storage::files;

#[derive(Debug, Error)]
pub enum EditorError {
    #[error("can't make a file for the editor: {0}")]
    Scratch(#[source] io::Error),
    #[error("can't run the editor, {program}: {source}")]
    Run { program: String, source: io::Error },
    #[error("the editor exited with status {status}; nothing was written (your text is in {})", .path.display())]
    Failed { status: i32, path: PathBuf },
    #[error("can't read back what was written, in {}: {source}", .path.display())]
    Back { path: PathBuf, source: io::Error },
}

/// What came back from the editor, and the file it's in. That's kept until `done` says that the text is
/// safe somewhere else.
#[derive(Debug)]
pub struct Written {
    pub text: String,
    pub path: PathBuf,
}

impl Written {
    pub fn done(self) {
        let _ = files::remove_own(&self.path); // in the system's temporary directory, so no harm if it stays
    }
}

/// A command line's words, as a shell would split them: quotes hold spaces, and a backslash takes the
/// next character as it is, except on Windows, where it's a path's.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None | Some('"'), '\\') if !cfg!(windows) => word.get_or_insert_default().extend(chars.next()),
            (None, c) if c.is_whitespace() => out.extend(word.take()),
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out
}

/// What to run: $VISUAL or $EDITOR, and its own arguments.
fn command() -> Vec<String> {
    let said = ["VISUAL", "EDITOR"].iter().filter_map(|v| env::var(v).ok());
    let said = said.map(|v| words(&v)).find(|w| !w.is_empty());
    said.unwrap_or_else(|| vec![if cfg!(windows) { "notepad" } else { "vi" }.to_owned()])
}

/// Open `text` in the editor and wait for it. The file is named for what it holds, `T00012-x1.md`, so
/// that the editor knows its type.
pub fn run(text: &str, name: &str, suffix: &str) -> Result<Written, EditorError> {
    let path = files::keep_scratch(&format!("{name}-"), suffix, text.as_bytes()).map_err(EditorError::Scratch)?;
    let command = command();
    let (program, given) = command.split_first().map_or(("vi", &[][..]), |(p, rest)| (p, rest));
    let status = crate::storage::programs::found(program).and_then(|found| {
        crate::storage::programs::command(&found)
            .args(given)
            .arg(&path)
            .status()
    });
    let status = status.map_err(|source| EditorError::Run {
        program: program.to_owned(),
        source,
    })?;
    if !status.success() {
        return Err(EditorError::Failed {
            status: status.code().unwrap_or(-1),
            path,
        });
    }
    match fs::read_to_string(&path) {
        Ok(text) => Ok(Written { text, path }),
        Err(source) => Err(EditorError::Back { path, source }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_editor_may_have_arguments_and_spaces() {
        assert_eq!(words("code --wait"), ["code", "--wait"]);
        assert_eq!(
            words("'/Applications/My Editor/ed' -n \"a b\"  "),
            ["/Applications/My Editor/ed", "-n", "a b"]
        );
        assert!(words("  ").is_empty());
        #[cfg(unix)]
        assert_eq!(words(r"My\ Editor ''"), ["My Editor", ""]);
    }
}
