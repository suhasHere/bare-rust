//! This module contains the definition of the `Msg` enumeration, which represent
//! different types of messages that can be sent between tasks.

#[cfg(feature = "std")]
extern crate std;

use nstd::vec::Vec;

/// Enumeration representing different types of messages. Multiple task can
/// send messages to the dispatcher, which will then dispatch them to other task.
/// Each type of message is represented by a variant of this enumeration.
/// The dispatcher decides which tasks get each type of message. Most go to only
/// one task, but the status task also gets `Keyboard` and `TxtMsgIn`. Multiple
/// tasks can send the same type of message.
///
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Msg {
    None,
    /// Represents a message indicating the state of the PTT (Push-To-Talk) button.
    /// The boolean value indicates whether the button is pressed (`true`) or released (`false`).
    PttButton(bool),
    AiButton(bool),
    VolUpButton(bool),
    VolDownButton(bool),
    Keyboard {
        key: char,
    },
    TextInput {
        input: Vec<u8, 160>,
    },
    TxtMsgOut {
        object_id: u32,
        group_id: u32,
        track_alias: u128,
        text: Vec<u8, 160>,
    },
    TxtMsgIn {
        object_id: u32,
        group_id: u32,
        track_alias: u128,
        text: Vec<u8, 160>,
    },
    EncTxtMsgOut {
        object_id: u32,
        group_id: u32,
        track_alias: u128,
        key_id: u32,
        enc_text: Vec<u8, 160>,
        auth_tag: u128,
    },
    EncTxtMsgIn {
        object_id: u32,
        group_id: u32,
        track_alias: u128,
        key_id: u32,
        enc_text: Vec<u8, 160>,
        auth_tag: u128,
    },
    PrintClearMsg,
    PrintClearInputMsg,
    PrintMsg {
        text: Vec<u8, 160>,
    },
    PrintInputMsg {
        text: Vec<u8, 160>,
    },
    /// The MGMT CPU is checking that the UI CPU is alive.
    MgmtPing,
    /// Battery charge reported by the MGMT CPU, as a number between 0 and 100.
    BatteryLevel {
        percent: u8,
    },
    /// The MGMT CPU reports that USB power was connected (`true`) or removed (`false`).
    UsbConnected(bool),
    /// The Net CPU reports that Wi-Fi came up (`true`) or went down (`false`).
    WifiStatus(bool),
    //Shutdown,
    //AiButton(bool),
    //MoqObject { name: u128, group: u64, id: u64 },
}

impl Default for Msg {
    fn default() -> Self {
        Msg::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_msg() {
        // make sure this file shows up in test coverage
        let _msg = Msg::PttButton(true);
    }
}
