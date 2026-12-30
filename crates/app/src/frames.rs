//! How smooth the library is, for looking into it: with `LUMIFI_FRAMES=1` the log gets, every
//! second it draws, how many frames there were, the longest gap between two and what drawing one
//! costs. Otherwise nothing is measured.

use std::cell::Cell;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use gpui::{AnyElement, IntoElement, Styled};

static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("LUMIFI_FRAMES").is_some());

#[derive(Clone, Copy, Default)]
struct Second {
    since: Option<Instant>,
    began: Option<Instant>,
    frames: u32,
    longest_gap: Duration,
    cost: Duration,
    dearest: Duration,
    /// What each part of the frame costs, up to [`mark`].
    parts: [(&'static str, Duration); 8],
    marked: Option<Instant>,
}

thread_local! {
    static NOW: Cell<Second> = Cell::new(Second::default());
}

/// A frame of the library begins.
pub fn begin() {
    if !*ON {
        return;
    }
    let now = Instant::now();
    let mut s = NOW.get();
    if let Some(before) = s.began {
        let gap = now - before;
        // Longer than that, nothing was moving.
        if gap < Duration::from_millis(250) {
            s.longest_gap = s.longest_gap.max(gap);
        }
    }
    s.began = Some(now);
    s.marked = Some(now);
    let since = *s.since.get_or_insert(now);
    if now - since >= Duration::from_secs(1) {
        if s.frames > 0 {
            log::info!(
                "frames: {} in {:.1} s, longest gap {:.1} ms, cost {:.1} ms (most {:.1} ms)",
                s.frames,
                (now - since).as_secs_f32(),
                s.longest_gap.as_secs_f32() * 1000.0,
                s.cost.as_secs_f32() * 1000.0 / s.frames as f32,
                s.dearest.as_secs_f32() * 1000.0,
            );
            let parts: Vec<String> = s
                .parts
                .iter()
                .filter(|(name, _)| !name.is_empty())
                .map(|(name, d)| {
                    format!("{name} {:.2}", d.as_secs_f32() * 1000.0 / s.frames as f32)
                })
                .collect();
            log::info!("parts: {}", parts.join(", "));
        }
        s = Second {
            since: Some(now),
            began: Some(now),
            marked: Some(now),
            ..Default::default()
        };
    }
    NOW.set(s);
}

/// A part of the frame ends here.
pub fn mark(name: &'static str) {
    if !*ON {
        return;
    }
    let mut s = NOW.get();
    let now = Instant::now();
    if let Some(from) = s.marked.replace(now)
        && let Some(slot) = s.parts.iter_mut().find(|(n, _)| *n == name || n.is_empty())
    {
        slot.0 = name;
        slot.1 += now - from;
    }
    NOW.set(s);
}

/// An invisible last element: when it is painted, the frame is drawn.
pub fn end() -> Option<AnyElement> {
    ON.then(|| {
        gpui::canvas(
            |_, _, _| mark("layout"),
            |_, _, _, _| {
                mark("paint");
                let mut s = NOW.get();
                if let Some(began) = s.began {
                    let cost = began.elapsed();
                    s.frames += 1;
                    s.cost += cost;
                    s.dearest = s.dearest.max(cost);
                }
                NOW.set(s);
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    })
}
