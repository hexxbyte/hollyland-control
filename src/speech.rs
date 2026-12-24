//! Speech and braille through Prism. Use only from the window's thread.

use prismer::{Backend, Prism};

pub struct Speech {
    /// Leaked once: it lives as long as the program, and backends borrow it.
    prism: Option<&'static Prism>,
    /// Kept alive so that speech is not cut off (SAPI stops when dropped).
    backend: Option<Backend<'static>>,
}

impl Speech {
    pub fn new() -> Self {
        Speech {
            prism: Prism::new().ok().map(|p| &*Box::leak(Box::new(p))),
            backend: None,
        }
    }

    /// Speaks now, using whichever screen reader is running at this moment.
    pub fn say(&mut self, text: &str) -> Result<(), String> {
        let prism = self.prism.ok_or("speech library did not start")?;
        self.backend = None;
        let backend = prism.create_best().map_err(|e| e.to_string())?;
        backend
            .output(text, true)
            .or_else(|_| backend.speak(text, true))
            .map_err(|e| e.to_string())?;
        log(&format!("spoke through {}: {text}", backend.name()));
        self.backend = Some(backend);
        Ok(())
    }
}

/// Set HOLLYLAND_LOG to a file path to record what was spoken.
fn log(line: &str) {
    use std::io::Write;
    if let Some(path) = std::env::var_os("HOLLYLAND_LOG")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}
