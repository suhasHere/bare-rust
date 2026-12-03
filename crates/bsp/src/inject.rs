//! # Inject Module
//!
//! Allows test program to inject hardware events into the system.
//!
//! On `board-sim` the events are held in static atomics and read back by the keyboard,
//! buttons and battery drivers (specs/sim-inject/spec.md). Injection on real boards
//! will come over USB (#164) and is not implemented yet.
//!

extern crate hal;

#[cfg(feature = "std")]
extern crate std;

pub struct Inject {}

/// Injected state read by the BSP drivers on the simulator.
/// REQ-INJECT-031: only compiled for board-sim, so real boards keep reading hardware.
#[cfg(feature = "board-sim")]
pub(crate) mod sim {
    use core::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

    /// REQ-INJECT-003: room for at least 16 keys
    pub const KEY_QUEUE_LEN: usize = 16;

    /// Battery level the simulator reported before injection existed (REQ-INJECT-030)
    pub const DEFAULT_BATTERY: u8 = 99;

    static KEYS: [AtomicU8; KEY_QUEUE_LEN] = [const { AtomicU8::new(0) }; KEY_QUEUE_LEN];
    // Free-running counters; the queue holds TAIL - HEAD keys.
    static HEAD: AtomicUsize = AtomicUsize::new(0);
    static TAIL: AtomicUsize = AtomicUsize::new(0);

    pub static PTT_PRESSED: AtomicBool = AtomicBool::new(false);
    pub static AI_PRESSED: AtomicBool = AtomicBool::new(false);
    pub static BATTERY: AtomicU8 = AtomicU8::new(DEFAULT_BATTERY);

    /// REQ-INJECT-001, REQ-INJECT-003, REQ-INJECT-004
    pub fn push_key(key: u8) -> bool {
        if key == 0 {
            return false;
        }
        let head = HEAD.load(Ordering::Relaxed);
        let tail = TAIL.load(Ordering::Relaxed);
        if tail.wrapping_sub(head) >= KEY_QUEUE_LEN {
            return false;
        }
        KEYS[tail % KEY_QUEUE_LEN].store(key, Ordering::Relaxed);
        TAIL.store(tail.wrapping_add(1), Ordering::Relaxed);
        true
    }

    /// REQ-INJECT-001, REQ-INJECT-002: next key in order, or 0 if none
    pub fn pop_key() -> u8 {
        let head = HEAD.load(Ordering::Relaxed);
        let tail = TAIL.load(Ordering::Relaxed);
        if head == tail {
            return 0;
        }
        let key = KEYS[head % KEY_QUEUE_LEN].load(Ordering::Relaxed);
        HEAD.store(head.wrapping_add(1), Ordering::Relaxed);
        key
    }

    /// REQ-INJECT-030
    pub fn reset() {
        HEAD.store(0, Ordering::Relaxed);
        TAIL.store(0, Ordering::Relaxed);
        PTT_PRESSED.store(false, Ordering::Relaxed);
        AI_PRESSED.store(false, Ordering::Relaxed);
        BATTERY.store(DEFAULT_BATTERY, Ordering::Relaxed);
    }
}

#[cfg(feature = "board-sim")]
impl crate::inject::Inject {
    #[inline(never)]
    pub fn new() -> Self {
        crate::inject::Inject {}
    }

    /// Clears all injected state. Called by `BSP::init` (REQ-INJECT-030).
    #[inline(never)]
    pub fn init(&self) {
        sim::reset();
    }

    pub fn ai_button_press(&self) {
        sim::AI_PRESSED.store(true, core::sync::atomic::Ordering::Relaxed);
    }

    pub fn ai_button_release(&self) {
        sim::AI_PRESSED.store(false, core::sync::atomic::Ordering::Relaxed);
    }

    pub fn ptt_button_press(&self) {
        sim::PTT_PRESSED.store(true, core::sync::atomic::Ordering::Relaxed);
    }

    pub fn ptt_button_release(&self) {
        sim::PTT_PRESSED.store(false, core::sync::atomic::Ordering::Relaxed);
    }

    /// Queues a key for `Keyboard::get_key`. Returns false if the key is 0 or the queue is full.
    pub fn keypress(&self, key: u8) -> bool {
        sim::push_key(key)
    }

    pub fn data_from_link(&self, _key: &[u8]) {
        todo!(); // needs the link driver (#162)
    }

    pub fn audio_from_mic(&self, _key: &[u16]) {
        todo!(); // needs the audio driver (#171)
    }

    /// Sets what `Battery::get_battery_percentage` returns, clamped to 100 (REQ-INJECT-020).
    pub fn set_battery_percentage(&self, percentage: u8) {
        let p = if percentage > 100 { 100 } else { percentage };
        sim::BATTERY.store(p, core::sync::atomic::Ordering::Relaxed);
    }

    // TODO - like to have some sort of trace callback that can be used to
    //        trace data sent to speaker,
    //        sent to link,
    //        set led,
    //        and sent to display.
}

#[cfg(not(feature = "board-sim"))]
impl crate::inject::Inject {
    #[inline(never)]
    pub fn new() -> Self {
        crate::inject::Inject {}
    }

    #[inline(never)]
    pub fn init(&self) {}

    pub fn ai_button_press(&self) {
        todo!();
    }

    pub fn ai_button_release(&self) {
        todo!();
    }

    pub fn ptt_button_press(&self) {
        todo!();
    }

    pub fn ptt_button_release(&self) {
        todo!();
    }

    pub fn keypress(&self, _key: u8) -> bool {
        todo!();
    }

    pub fn data_from_link(&self, _key: &[u8]) {
        todo!();
    }

    pub fn audio_from_mic(&self, _key: &[u16]) {
        todo!();
    }

    pub fn set_battery_percentage(&self, _percentage: u8) {
        todo!();
    }
}
