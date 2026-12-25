//!
//! This module is responsible for processing all the incoming messages
//! from tasks and dispatching them to the appropriate task for handling.
//!

extern crate bsp;

#[cfg(feature = "std")]
extern crate std;

use crate::channel::mpsc;
use crate::tasks::{
    chat_mocha_task, crypto_task, mgmtlink_task, netlink_task, random_task, render_task,
    status_task, text_edit_task,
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
            msg::Msg::MgmtPing => {
                debug!("MgmtPing dispatched");

                task_mgr.recv(&mgmtlink_task::MgmtLinkTask {}, mgmtlink_task::recv, &msg);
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
