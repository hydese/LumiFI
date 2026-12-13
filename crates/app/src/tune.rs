//! Numbers to try out while LumiFi runs (only in the reduced build used for previews): they
//! are read from `.dev/tune.json` in the folder LumiFi was started from, so a value can be
//! changed and seen at once, without compiling. The released LumiFi always uses the defaults.

/// `name` from the tuning file, or `default`.
#[cfg(debug_assertions)]
pub fn value(name: &str, default: f32) -> f32 {
    use std::cell::RefCell;
    use std::time::{Duration, Instant};
    thread_local! {
        static READ: RefCell<(Option<Instant>, serde_json::Value)> =
            const { RefCell::new((None, serde_json::Value::Null)) };
    }
    READ.with(|read| {
        let mut read = read.borrow_mut();
        if read
            .0
            .is_none_or(|at| at.elapsed() > Duration::from_millis(300))
        {
            read.1 = std::fs::read_to_string(".dev/tune.json")
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or(serde_json::Value::Null);
            read.0 = Some(Instant::now());
        }
        read.1
            .get(name)
            .and_then(|v| v.as_f64())
            .map_or(default, |v| v as f32)
    })
}

/// `name` from the tuning file, or `default`.
#[cfg(not(debug_assertions))]
pub fn value(_name: &str, default: f32) -> f32 {
    default
}
