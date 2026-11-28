//! LumiFi's log, also in a file (LumiFi's data folder, `lumifi.log`), so a problem on someone's
//! computer can be read afterwards: Windows builds have no console. Crashes are written there too.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::settings::Paths;

/// Past this size the log starts again (the previous one is kept as lumifi.old.log).
const MAX_SIZE: u64 = 2 << 20;

pub fn path() -> PathBuf {
    Paths::data_dir().join("lumifi.log")
}

struct Tee {
    file: Option<Mutex<File>>,
}

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        if let Some(file) = &self.file
            && let Ok(mut file) = file.lock()
        {
            let _ = file.write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(file) = &self.file
            && let Ok(mut file) = file.lock()
        {
            let _ = file.flush();
        }
        Ok(())
    }
}

fn open() -> Option<File> {
    let path = path();
    let _ = std::fs::create_dir_all(Paths::data_dir());
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_SIZE) {
        let _ = std::fs::rename(&path, path.with_file_name("lumifi.old.log"));
    }
    OpenOptions::new().create(true).append(true).open(path).ok()
}

/// Starts logging: LumiFi's own messages from "info" up, the libraries' from "warn" up
/// (RUST_LOG changes it), to the console and the file. Panics are logged before they unwind.
pub fn init() {
    let tee = Tee {
        file: open().map(Mutex::new),
    };
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,lumifi=info,lumifi_engine=info"),
    )
    .target(env_logger::Target::Pipe(Box::new(tee)))
    .init();
    log::info!("LumiFi {} avviato", env!("CARGO_PKG_VERSION"));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        log::error!("CRASH: {info}\n{backtrace}");
        default(info);
    }));
}
