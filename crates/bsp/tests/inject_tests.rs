#![no_std]

#[cfg(feature = "std")]
extern crate std;

#[cfg(test)]
mod tests {
    use bsp::*;

    fn booted() -> BSP {
        let mut bsp = BSP::new();
        bsp.init();
        bsp
    }

    // REQ-INJECT-001
    #[test]
    fn keys_come_back_in_injection_order() {
        let bsp = booted();
        assert!(bsp.inject.keypress(b'h'));
        assert!(bsp.inject.keypress(b'i'));
        assert!(bsp.inject.keypress(b'\r'));
        assert_eq!(bsp.keyboard.get_key(), b'h');
        assert_eq!(bsp.keyboard.get_key(), b'i');
        assert_eq!(bsp.keyboard.get_key(), b'\r');
    }

    // REQ-INJECT-002
    #[test]
    fn no_key_reads_as_zero() {
        let bsp = booted();
        assert_eq!(bsp.keyboard.get_key(), 0);
        bsp.inject.keypress(b'x');
        bsp.keyboard.get_key();
        assert_eq!(bsp.keyboard.get_key(), 0);
    }

    // REQ-INJECT-003
    #[test]
    fn full_queue_drops_new_keys_and_keeps_old_ones() {
        let bsp = booted();
        for i in 0..16u8 {
            assert!(bsp.inject.keypress(b'a' + i), "key {} should fit", i);
        }
        assert!(!bsp.inject.keypress(b'Z'));
        for i in 0..16u8 {
            assert_eq!(bsp.keyboard.get_key(), b'a' + i);
        }
        assert_eq!(bsp.keyboard.get_key(), 0);
    }

    // REQ-INJECT-003: the queue keeps working after wrapping around
    #[test]
    fn queue_wraps_around() {
        let bsp = booted();
        for round in 0..3u8 {
            for i in 0..10u8 {
                assert!(bsp.inject.keypress(b'a' + round + i));
            }
            for i in 0..10u8 {
                assert_eq!(bsp.keyboard.get_key(), b'a' + round + i);
            }
        }
    }

    // REQ-INJECT-004
    #[test]
    fn zero_key_is_rejected() {
        let bsp = booted();
        assert!(!bsp.inject.keypress(0));
        assert_eq!(bsp.keyboard.get_key(), 0);
    }

    // REQ-INJECT-010, REQ-INJECT-011
    #[test]
    fn ptt_press_and_release_are_seen_once_each() {
        let mut bsp = booted();
        assert_eq!(bsp.buttons.read_ptt(), (false, false));

        bsp.inject.ptt_button_press();
        assert_eq!(bsp.buttons.read_ptt(), (true, true));
        assert_eq!(bsp.buttons.read_ptt(), (true, false));

        bsp.inject.ptt_button_release();
        assert_eq!(bsp.buttons.read_ptt(), (false, true));
        assert_eq!(bsp.buttons.read_ptt(), (false, false));
    }

    // REQ-INJECT-012
    #[test]
    fn ai_button_behaves_like_ptt() {
        let mut bsp = booted();
        assert_eq!(bsp.buttons.read_ai(), (false, false));

        bsp.inject.ai_button_press();
        assert_eq!(bsp.buttons.read_ai(), (true, true));
        assert_eq!(bsp.buttons.read_ai(), (true, false));
        assert_eq!(bsp.buttons.read_ptt(), (false, false)); // buttons are independent

        bsp.inject.ai_button_release();
        assert_eq!(bsp.buttons.read_ai(), (false, true));
    }

    // REQ-INJECT-020
    #[test]
    fn battery_reports_injected_percentage() {
        let bsp = booted();
        bsp.inject.set_battery_percentage(42);
        assert_eq!(bsp.battery.get_battery_percentage(), 42);
        bsp.inject.set_battery_percentage(0);
        assert_eq!(bsp.battery.get_battery_percentage(), 0);
        bsp.inject.set_battery_percentage(250);
        assert_eq!(bsp.battery.get_battery_percentage(), 100);
    }

    // REQ-INJECT-030
    #[test]
    fn init_resets_injected_state() {
        let bsp = booted();
        bsp.inject.keypress(b'q');
        bsp.inject.ptt_button_press();
        bsp.inject.ai_button_press();
        bsp.inject.set_battery_percentage(5);

        let mut rebooted = booted();
        assert_eq!(rebooted.keyboard.get_key(), 0);
        assert_eq!(rebooted.buttons.read_ptt(), (false, false));
        assert_eq!(rebooted.buttons.read_ai(), (false, false));
        assert_eq!(rebooted.battery.get_battery_percentage(), 99);
    }
}
