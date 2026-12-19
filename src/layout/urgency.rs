use std::sync::atomic::{AtomicU64, Ordering};

/// The urgent mark of a window.
///
/// Remembers when the mark was made relative to the marks of other windows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Urgency(Option<u64>);

impl Urgency {
    /// Makes or removes the mark.
    ///
    /// Marking an urgent window again makes its mark the most recent one.
    pub fn set(&mut self, urgent: bool) {
        static NEXT_SERIAL: AtomicU64 = AtomicU64::new(0);
        self.0 = urgent.then(|| NEXT_SERIAL.fetch_add(1, Ordering::Relaxed));
    }

    pub fn is_urgent(self) -> bool {
        self.0.is_some()
    }

    /// For an urgent window, a number that is higher the more recently the window was marked.
    pub fn serial(self) -> Option<u64> {
        self.0
    }
}
