//! This module contains the definition of the `Msg` enumeration, which represent
//! different types of messages that can be sent between tasks.
//!
//! These are not the bytes sent to the NET and MGMT CPUs. `netlink_task` and `mgmtlink_task`
//! convert between the two.

#[cfg(feature = "std")]
extern crate std;

use crate::moq::{
    MAX_NAMESPACE_FIELD_SIZE, MAX_NAMESPACE_FIELDS, MAX_PAYLOAD_SIZE, MAX_TRACK_NAME_SIZE,
    MoqChannelState, MoqChannelType,
};
use nstd::vec::Vec;

/// Enumeration representing different types of messages. Multiple task can
/// send messages to the dispatcher, which will then dispatch them to other task.
/// Each type of message is represented by a variant of this enumeration.
/// The dispatcher decides which tasks get each type of message. Most go to only
/// one task, but the status task also gets `Keyboard` and `TxtMsgIn`, and the
/// random task gets the buttons, `Keyboard` and `CurrentTime`. Multiple tasks can
/// send the same type of message.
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
    /// Replaces the text of the status row, which is the top row of the display.
    PrintStatusMsg {
        text: Vec<u8, 160>,
    },
    /// Battery charge reported by the MGMT CPU, as a number between 0 and 100.
    BatteryLevel {
        percent: u8,
    },
    /// The MGMT CPU reports that USB power was connected (`true`) or removed (`false`).
    UsbConnected(bool),
    /// The NET CPU reports that WiFi was connected (`true`) or disconnected (`false`).
    WifiStatus(bool),
    /// The NET CPU reports that the MoQ session with the relay became ready (`true`) or
    /// stopped being ready (`false`).
    MoqRelayStatus(bool),
    /// Tells the NET CPU which track a channel id stands for. Send this before any other message
    /// that uses the channel id.
    MoqSetupChannel {
        channel_id: u16,
        channel_type: MoqChannelType,
        /// The track namespace fields in order. If there are fewer, the ones at the end are empty.
        namespace: [Vec<u8, MAX_NAMESPACE_FIELD_SIZE>; MAX_NAMESPACE_FIELDS],
        /// Empty if, and only if, `channel_type` is `SubscribeTracks`.
        track_name: Vec<u8, MAX_TRACK_NAME_SIZE>,
    },
    /// Asks the NET CPU to publish one object on the track that the channel was set up for.
    MoqPublishObject {
        channel_id: u16,
        group_id: u64,
        object_id: u64,
        payload: Vec<u8, MAX_PAYLOAD_SIZE>,
    },
    /// Asks the NET CPU for one object of the track that the channel was set up for.
    MoqGetObject {
        channel_id: u16,
        group_id: u64,
        object_id: u64,
    },
    /// The NET CPU reports the state of a channel.
    MoqChannelStatus {
        channel_id: u16,
        state: MoqChannelState,
    },
    /// The NET CPU reports that it got an object, without the payload.
    MoqGotObject {
        channel_id: u16,
        group_id: u64,
        object_id: u64,
    },
    /// An object from the NET CPU.
    MoqObject {
        channel_id: u16,
        group_id: u64,
        object_id: u64,
        payload: Vec<u8, MAX_PAYLOAD_SIZE>,
    },
    /// The real time from the NET CPU, in ms since 1970. NET sends this each time that it
    /// gets the time from a server, and once a minute.
    CurrentTime {
        unix_ms: u64,
    },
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
