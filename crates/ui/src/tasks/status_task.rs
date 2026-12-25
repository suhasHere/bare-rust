//! The `status_task` module contains the implementation of the status task.
//!
//! This task tracks the status of the device and sets the LED to show it.


// Color Design Info
//
// The goal we would like to get to is following but current code is not yet doing this. 
//
// LED 1 Power and Network Status:
//
// * Everything is OK (Connected to MoQ + WiFi + Relay + AI) : Solid Blue
// * Connecting / Searching (WiFI or Moq) : Pulsing Blue
// * WiFi ok but no MoQ : Pulsing Orange
// * Network Error (bad credentials or no WiFi): Blinking Orange
// * Low Battery (<20%) overrides blue state: Solid Yellow
// * Charging: Pulsing Yellow
// * Critical Error (Unprogrammed/Fault): Solid Red
// * Critical Error (Hardware failure): Blinking Red
// * AI not connected/not working when user attempts to use it: Blinking Purple
//
//
// LED 2 User Activity & Notifications:
//
// Used to keep the device calm and reduce cognitive overload, keep this off most of the time except for following.
//
// * No messages / actions: Off
// * Unread messages/notification waiting: Blinking Blue
// * User error (no headset detected):  Pulsing Purple
// * Feedback for button pressed (confirmation device registered click) Solid Green when PTT or AI pressed
//
//
// For devices with only one LED:
//
// * Unread messages/notification waiting: Blinking Blue
// * User error (no headset detected): Pulsing Purple
// * Feedback for button pressed (confirmation device registered click) Solid Green when when PTT or AI pressed
//



use super::{Task, TaskData};
use crate::metrics::Metrics;
use crate::msg::Msg;
use crate::tasks::TaskInfo;
use bsp::led::{self, Color};

/// Structure representing the status task.
pub struct StatusTask {}

/// The battery is low when its charge is less than this percentage.
#[allow(dead_code)] // TODO - remove once BatteryLevel is handled again
const BATTERY_LOW_PERCENT: u8 = 20;

/// How long the LED is on, and then off, when it blinks, in microseconds.
const BLINK_HALF_PERIOD_US: u64 = 500_000;

/// Information about the status task.
const STATUS_TASK_INFO: TaskInfo = TaskInfo {
    name: b"Status__",
    run_every_us: 100_000,
    time_budget_us: 1_000,
    mem_budget_bytes: 800,
};

pub struct Data {
    hardware_ok: bool,
    software_ok: bool,
    wifi_ok: bool,
    moq_ok: bool,
    ai_ok: bool,
    battery_low: bool,
    charging: bool,
    ptt_on: bool,
    ai_on: bool,
    have_message: bool,
    /// The color the LED was last set to, or `None` if it has not been set yet.
    led_color: Option<Color>,
}

impl Data {
    /// Creates a new `Data` instance. Everything is assumed to be OK until
    /// something reports that it is not.
    pub const fn new() -> Self {
        Data {
            hardware_ok: true,
            software_ok: true,
            wifi_ok: true,
            moq_ok: true,
            ai_ok: true,
            battery_low: false,
            charging: false,
            ptt_on: false,
            ai_on: false,
            have_message: false,
            led_color: None,
        }
    }

    /// Updates the status from a message.
    fn update(&mut self, msg: &Msg) {
        match msg {
            Msg::PttButton(pressed) => self.ptt_on = *pressed,
            Msg::AiButton(pressed) => self.ai_on = *pressed,
            Msg::BatteryLevel { percent } => self.battery_low = *percent < BATTERY_LOW_PERCENT,
            Msg::UsbConnected(connected) => self.charging = *connected,
            Msg::WifiStatus(up) => self.wifi_ok = *up,
            Msg::TxtMsgIn { .. } => self.have_message = true,
            Msg::Keyboard { key } => {
                // any key press means the user has seen the message
                self.have_message = false;

                // TODO For testing the LED, until something reports the real status
                if false {
                    match key {
                        'w' => self.wifi_ok = !self.wifi_ok,
                        'a' => self.ai_ok = !self.ai_ok,
                        'm' => self.moq_ok = !self.moq_ok,
                        'h' => self.hardware_ok = !self.hardware_ok,
                        's' => self.software_ok = !self.software_ok,
                        'c' => self.charging = !self.charging,
                        'b' => self.battery_low = !self.battery_low,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// Returns the LED color for the current status, most important first.
    ///
    /// `blink_on` is whether a blinking LED is in the on part of its blink. It
    /// only matters for the colors that blink:
    ///
    /// * hardware error: red
    /// * WiFi error: purple
    /// * unread message: blue, alternating with yellow if charging or the battery
    ///   is low
    /// * battery low and not charging: yellow
    ///
    /// All other colors are solid.
    fn color(&self, blink_on: bool) -> Color {
        if !self.hardware_ok  {
            if blink_on { Color::Red } else { Color::Black }
        }
        else if  !self.software_ok {
            Color::Red
        }
        else if !self.wifi_ok {
            if blink_on { Color::Purple } else { Color::Black }
        }
        else if !self.moq_ok {
            Color::Purple
        }
        else if self.ptt_on {
            Color::Green
        }
        else if self.ai_on {
            if !self.ai_ok {
                Color::Purple
            } else {
                Color::Green
            }
        }
        else if self.have_message {
            if self.charging  {
                if blink_on { Color::Blue } else { Color::Yellow }
            }
            else if self.battery_low {
                if blink_on { Color::Blue } else { Color::Yellow }
            }
            else {
                if blink_on { Color::Blue } else { Color::Black }
            }
        }
        else if self.charging {
            Color::Yellow
        }
        else if self.battery_low {
            if blink_on { Color::Yellow } else { Color::Black }
        }
        else {
            Color::Blue
        }
    }
}

/// Handles a message from the dispatcher. The LED is updated the next time the
/// task runs.
pub fn recv(
    msg: &Msg,
    _sender: &mut crate::mpsc::Sender<Msg>,
    _bsp: &mut bsp::BSP,
    task_data: &mut TaskData,
    _metrics: &mut Metrics,
) {
    task_data.status.update(msg);
}

impl Task for StatusTask {
    /// Method to execute the status task.
    /// Sets the LED if the color for the current status has changed.
    fn run(
        &self,
        _sender: &mut crate::mpsc::Sender<Msg>,
        _bsp: &mut bsp::BSP,
        task_data: &mut TaskData,
        _metrics: &mut Metrics,
    ) {
        let data = &mut task_data.status;

        let now = hal::timer::current_time().as_u64();
        let color = data.color((now / BLINK_HALF_PERIOD_US) % 2 == 0);
        if data.led_color != Some(color) {
            led::set(color);
            data.led_color = Some(color);
        }
    }

    /// Returns the information about the status task.
    fn info(&self) -> &'static TaskInfo {
        &STATUS_TASK_INFO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_buttons() {
        let mut data = Data::new();
        assert!(data.color(true) == Color::Blue);

        data.update(&Msg::PttButton(true));
        assert!(data.ptt_on && !data.ai_on);
        assert!(data.color(true) == Color::Green);

        data.update(&Msg::AiButton(true));
        data.update(&Msg::PttButton(false));
        assert!(!data.ptt_on && data.ai_on);
        assert!(data.color(true) == Color::Green);

        data.update(&Msg::AiButton(false));
        assert!(data.color(true) == Color::Blue);
    }

    #[test]
    fn test_text_message() {
        let mut data = Data::new();
        data.update(&Msg::TxtMsgIn {
            object_id: 0,
            group_id: 0,
            track_alias: 0,
            text: nstd::vec::Vec::new(0),
        });
        assert!(data.have_message);

        // buttons do not clear it, but any key does
        data.update(&Msg::PttButton(true));
        data.update(&Msg::PttButton(false));
        assert!(data.have_message);
        for key in ['x', 'w', '\r'] {
            data.have_message = true;
            data.update(&Msg::Keyboard { key });
            assert!(!data.have_message);
        }
    }

    #[test]
    fn test_status_colors() {
        // the color in the on part, and in the off part, of a blink
        fn colors(set: fn(&mut Data)) -> (Color, Color) {
            let mut data = Data::new();
            set(&mut data);
            (data.color(true), data.color(false))
        }

        assert!(colors(|_| {}) == (Color::Blue, Color::Blue));
        assert!(colors(|d| d.hardware_ok = false) == (Color::Red, Color::Black));
        assert!(colors(|d| d.software_ok = false) == (Color::Red, Color::Red));
        assert!(colors(|d| d.wifi_ok = false) == (Color::Purple, Color::Black));
        assert!(colors(|d| d.update(&Msg::WifiStatus(false))) == (Color::Purple, Color::Black));
        assert!(colors(|d| d.moq_ok = false) == (Color::Purple, Color::Purple));
        assert!(colors(|d| d.charging = true) == (Color::Yellow, Color::Yellow));
        assert!(colors(|d| d.battery_low = true) == (Color::Yellow, Color::Black));
    }

    #[test]
    fn test_typing_does_not_change_status() {
        let mut data = Data::new();
        for key in ['w', 'a', 'm', 'h', 's', 'c', 'b'] {
            data.update(&Msg::Keyboard { key });
            assert!(data.color(true) == Color::Blue);
            assert!(data.color(false) == Color::Blue);
            assert!(data.ai_ok);
        }
    }

    #[test]
    fn test_ai_not_working() {
        let mut data = Data::new();
        data.ai_ok = false;
        assert!(data.color(true) == Color::Blue);

        data.update(&Msg::AiButton(true));
        assert!(data.color(true) == Color::Purple);

        data.update(&Msg::AiButton(false));
        assert!(data.color(true) == Color::Blue);
    }
}
