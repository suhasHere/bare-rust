//!
//! This module is responsible for processing all the incoming messages
//! from tasks and dispatching them to the appropriate task for handling.
//!

extern crate bsp;

#[cfg(feature = "std")]
extern crate std;

use crate::channel::mpsc;
use crate::tasks::{
    chat_mocha_task, crypto_task, netlink_task, random_task, render_task, status_task,
    text_edit_task,
};
use crate::{msg, tasks};
use nstd::log::debug;

/// Processes all the incoming messages from tasks and dispatches them to the
/// appropriate task for handling.
///
/// Consumes all the messages from the receiver and
/// processes them each time it is called.
///
pub fn process(receiver: mpsc::Receiver<msg::Msg>, task_mgr: &mut tasks::TaskMgr) {
    let mut loop_count = 0;
    loop {
        let msg = receiver.recv();
        if msg == msg::Msg::None {
            break;
        }
        match msg {
            msg::Msg::PttButton(pressed) => {
                let _ = pressed;
                debug!("PTT button {} dispatched", pressed as u8);

                task_mgr.recv(&status_task::StatusTask {}, status_task::recv, &msg);

                task_mgr.recv(&random_task::RandomTask {}, random_task::recv, &msg);
            }
            msg::Msg::AiButton(pressed) => {
                let _ = pressed;
                debug!("AI button {} dispatched", pressed as u8);

                task_mgr.recv(&status_task::StatusTask {}, status_task::recv, &msg);

                task_mgr.recv(&random_task::RandomTask {}, random_task::recv, &msg);
            }
            msg::Msg::VolUpButton(pressed) => {
                let _ = pressed;
                debug!("Volume up button {} dispatched", pressed as u8);

                task_mgr.recv(&random_task::RandomTask {}, random_task::recv, &msg);
            }
            msg::Msg::VolDownButton(pressed) => {
                let _ = pressed;
                debug!("Volume down button {} dispatched", pressed as u8);

                task_mgr.recv(&random_task::RandomTask {}, random_task::recv, &msg);
            }
            msg::Msg::Keyboard { key } => {
                debug!("Keyboard key press: {} dispatched", key as u8);

                task_mgr.recv(&text_edit_task::TextEditTask {}, text_edit_task::recv, &msg);

                task_mgr.recv(&status_task::StatusTask {}, status_task::recv, &msg);

                task_mgr.recv(&random_task::RandomTask {}, random_task::recv, &msg);
            }
            msg::Msg::TextInput { .. } => {
                debug!("TextInput dispatched");

                task_mgr.recv(
                    &chat_mocha_task::ChatMochaTask {},
                    chat_mocha_task::recv,
                    &msg,
                );
            }
            msg::Msg::TxtMsgOut { .. } => {
                debug!("TxtMsgOut dispatched");

                task_mgr.recv(&crypto_task::CryptoTask {}, crypto_task::recv, &msg);
            }
            msg::Msg::EncTxtMsgOut { .. } => {
                debug!("EncTxtMsgOut dispatched");

                task_mgr.recv(&netlink_task::NetLinkTask {}, netlink_task::recv, &msg);
            }
            msg::Msg::PrintMsg { .. } => {
                debug!("PrintMsg dispatched");

                task_mgr.recv(&render_task::RenderTask {}, render_task::recv, &msg);
            }
            msg::Msg::PrintClearInputMsg { .. } => {
                debug!("PrintClearInputMsg dispatched");

                task_mgr.recv(&render_task::RenderTask {}, render_task::recv, &msg);
            }
            msg::Msg::PrintInputMsg { .. } => {
                debug!("PrintInputMsg dispatched");

                task_mgr.recv(&render_task::RenderTask {}, render_task::recv, &msg);
            }
            msg::Msg::PrintStatusMsg { .. } => {
                // not debug, as this is sent every second
                nstd::trace!("PrintStatusMsg dispatched");

                task_mgr.recv(&render_task::RenderTask {}, render_task::recv, &msg);
            }
            msg::Msg::PrintClearMsg => {
                debug!("PrintClearMsg dispatched");

                task_mgr.recv(&render_task::RenderTask {}, render_task::recv, &msg);
            }
            msg::Msg::EncTxtMsgIn { .. } => {
                debug!("EncTxtMsgIn dispatched");

                task_mgr.recv(&crypto_task::CryptoTask {}, crypto_task::recv, &msg);
            }
            msg::Msg::TxtMsgIn { .. } => {
                debug!("TxtMsgIn dispatched");

                task_mgr.recv(&status_task::StatusTask {}, status_task::recv, &msg);
            }
            msg::Msg::BatteryLevel { percent } => {
                let _ = percent;
                debug!("Battery level {} dispatched", percent);

                task_mgr.recv(&status_task::StatusTask {}, status_task::recv, &msg);
            }
            msg::Msg::UsbConnected(connected) => {
                let _ = connected;
                debug!("USB connected {} dispatched", connected as u8);

                task_mgr.recv(&status_task::StatusTask {}, status_task::recv, &msg);
            }
            msg::Msg::WifiStatus(connected) => {
                let _ = connected;
                debug!("WifiStatus {} dispatched", connected as u8);

                task_mgr.recv(&status_task::StatusTask {}, status_task::recv, &msg);
            }
            msg::Msg::CurrentTime { unix_ms } => {
                let _ = unix_ms;
                debug!("CurrentTime {} dispatched", unix_ms);

                task_mgr.recv(&status_task::StatusTask {}, status_task::recv, &msg);

                task_mgr.recv(
                    &chat_mocha_task::ChatMochaTask {},
                    chat_mocha_task::recv,
                    &msg,
                );

                task_mgr.recv(&random_task::RandomTask {}, random_task::recv, &msg);
            }
            msg::Msg::MoqRelayStatus(ready) => {
                let _ = ready;
                debug!("MoqRelayStatus {} dispatched", ready as u8);

                task_mgr.recv(&status_task::StatusTask {}, status_task::recv, &msg);

                task_mgr.recv(
                    &chat_mocha_task::ChatMochaTask {},
                    chat_mocha_task::recv,
                    &msg,
                );
            }
            msg::Msg::MoqSetupChannel { channel_id, .. } => {
                let _ = channel_id;
                debug!("MoqSetupChannel channel {} dispatched", channel_id);

                task_mgr.recv(&netlink_task::NetLinkTask {}, netlink_task::recv, &msg);
            }
            msg::Msg::MoqPublishObject {
                channel_id,
                group_id,
                object_id,
                payload,
            } => {
                let _ = (channel_id, group_id, object_id, payload);
                debug!(
                    "MoqPublishObject channel {} group {} object {} length {} dispatched",
                    channel_id,
                    group_id,
                    object_id,
                    payload.len()
                );

                task_mgr.recv(&netlink_task::NetLinkTask {}, netlink_task::recv, &msg);
            }
            msg::Msg::MoqGetObject {
                channel_id,
                group_id,
                object_id,
            } => {
                let _ = (channel_id, group_id, object_id);
                debug!(
                    "MoqGetObject channel {} group {} object {} dispatched",
                    channel_id, group_id, object_id
                );

                task_mgr.recv(&netlink_task::NetLinkTask {}, netlink_task::recv, &msg);
            }
            msg::Msg::MoqChannelStatus { channel_id, state } => {
                let _ = (channel_id, state);
                debug!(
                    "MoqChannelStatus channel {} state {} dispatched",
                    channel_id, state as u8
                );

                task_mgr.recv(
                    &chat_mocha_task::ChatMochaTask {},
                    chat_mocha_task::recv,
                    &msg,
                );
            }
            msg::Msg::MoqGotObject {
                channel_id,
                group_id,
                object_id,
            } => {
                let _ = (channel_id, group_id, object_id);
                debug!(
                    "MoqGotObject channel {} group {} object {} dispatched",
                    channel_id, group_id, object_id
                );

                task_mgr.recv(
                    &chat_mocha_task::ChatMochaTask {},
                    chat_mocha_task::recv,
                    &msg,
                );
            }
            msg::Msg::MoqObject {
                channel_id,
                group_id,
                object_id,
                payload,
            } => {
                let _ = (channel_id, group_id, object_id, payload);
                debug!(
                    "MoqObject channel {} group {} object {} length {} dispatched",
                    channel_id,
                    group_id,
                    object_id,
                    payload.len()
                );

                task_mgr.recv(
                    &chat_mocha_task::ChatMochaTask {},
                    chat_mocha_task::recv,
                    &msg,
                );
            }

            _ => {}
        }

        loop_count += 1;
        if loop_count > 10 {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::Metrics;
    use crate::msg::Msg;
    use crate::tasks::chat_mocha_task::ChatMochaTask;
    use crate::tasks::{Task, TaskData, TaskMgr};
    use nstd::vec::Vec;

    /// The messages that ChatMocha has for NET are passed on to NetLink, which sends them
    #[test]
    fn test_moq_to_net() {
        use core::ptr; // hal::read! needs this and cpu
        use hal::cpu::{self, USART2};

        let (mut sender, receiver): (mpsc::Sender<Msg>, mpsc::Receiver<Msg>) = mpsc::channel();
        let mut bsp = bsp::BSP::new();
        let mut data = TaskData::new();
        let mut metrics = Metrics::new();
        hal::init(0); // the simulated registers do not work before this
        tasks::random_task::init(&mut bsp, &mut data);
        let mut task_mgr = TaskMgr::new(&mut sender, &mut bsp, &mut data, &mut metrics);

        // Dispatches `msg`, runs ChatMocha once and dispatches what that sent. Returns the last
        // byte sent to NET, as the simulated UART only has that one, or `NOTHING` if there was none.
        // A compressed payload can not end with that, as its last bit is always 0.
        const NOTHING: u8 = 0xFF;
        let mut last_byte = |msg: Msg| {
            hal::uart::write2(NOTHING);
            task_mgr.sender.send(msg);
            process(receiver, &mut task_mgr);
            ChatMochaTask {}.run(
                task_mgr.sender,
                task_mgr.bsp,
                task_mgr.data,
                task_mgr.metrics,
            );
            process(receiver, &mut task_mgr);
            assert!(receiver.recv() == Msg::None);
            hal::read!(USART2.dr) as u8
        };

        // a message that ChatMocha and NetLink ignore, so only ChatMocha's run sends anything
        let other = || Msg::UsbConnected(true);
        assert_eq!(last_byte(other()), NOTHING);
        // MoqSetupChannel for each channel. Most end with a device id, and this device is 0.
        assert_eq!(last_byte(Msg::MoqRelayStatus(true)), b'0'); // roster pub
        assert_eq!(last_byte(other()), 0); // roster sub tracks, with an empty track name
        assert_eq!(last_byte(other()), b'0'); // chat pub
        assert_eq!(last_byte(other()), NOTHING);

        // MoqPublishObject for the roster, once there is a time
        let unix_ms = 1_715_788_800_000;
        assert_ne!(last_byte(Msg::CurrentTime { unix_ms }), NOTHING);
        // and for text
        let mut input = Vec::new(0);
        input.push(b'H');
        input.push(b'i');
        assert_ne!(last_byte(Msg::TextInput { input }), NOTHING);

        // chat sub, once there is a roster from another device
        let roster =
            br#"{"user_id":4,"display_name":"A","dev_id":4,"joined_at":5,"status":"active"}"#;
        let mut payload = Vec::new(0);
        for byte in roster {
            payload.push(*byte);
        }
        let object = Msg::MoqObject {
            channel_id: 1,
            group_id: 1,
            object_id: 0,
            payload,
        };
        assert_eq!(last_byte(object), b'4');
        assert_eq!(last_byte(other()), NOTHING);

        // MoqGetObject, which ends with the object id
        let got = Msg::MoqGotObject {
            channel_id: 5,
            group_id: 1,
            object_id: 0x2A,
        };
        assert_eq!(last_byte(got), 0x2A);

        mpsc::init(); // clean up after test
    }
}
