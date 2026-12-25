//!
//! This module is responsible for processing all the incoming messages
//! from tasks and dispatching them to the appropriate task for handling.
//!

extern crate bsp;

#[cfg(feature = "std")]
extern crate std;

use crate::channel::mpsc;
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

                tasks::status_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::AiButton(pressed) => {
                let _ = pressed;
                debug!("AI button {} dispatched", pressed as u8);

                tasks::status_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::VolUpButton(pressed) => {
                let _ = pressed;
                debug!("Volume up button {} dispatched", pressed as u8);
            }
            msg::Msg::VolDownButton(pressed) => {
                let _ = pressed;
                debug!("Volume down button {} dispatched", pressed as u8);
            }
            msg::Msg::Keyboard { key } => {
                debug!("Keyboard key press: {} dispatched", key as u8);

                tasks::text_edit_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );

                tasks::status_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::TextInput { .. } => {
                debug!("TextInput dispatched");

                tasks::chat_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::TxtMsgOut { .. } => {
                debug!("TxtMsgOut dispatched");

                tasks::crypto_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::EncTxtMsgOut { .. } => {
                debug!("EncTxtMsgOut dispatched");

                tasks::netlink_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::PrintMsg { .. } => {
                debug!("PrintMsg dispatched");

                tasks::render_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::PrintClearInputMsg { .. } => {
                debug!("PrintClearInputMsg dispatched");

                tasks::render_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::PrintInputMsg { .. } => {
                debug!("PrintInputMsg dispatched");

                tasks::render_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::PrintClearMsg => {
                debug!("PrintClearMsg dispatched");

                tasks::render_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::EncTxtMsgIn { .. } => {
                debug!("EncTxtMsgIn dispatched");

                tasks::crypto_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::TxtMsgIn { .. } => {
                debug!("TxtMsgIn dispatched");

                tasks::chat_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );

                tasks::status_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::MgmtPing => {
                debug!("MgmtPing dispatched");

                tasks::mgmtlink_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::BatteryLevel { percent } => {
                let _ = percent;
                debug!("Battery level {} dispatched", percent);

                tasks::status_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::WifiStatus(up) => {
                let _ = up;
                debug!("Wi-Fi status {} dispatched", up as u8);

                tasks::status_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
                );
            }
            msg::Msg::UsbConnected(connected) => {
                let _ = connected;
                debug!("USB connected {} dispatched", connected as u8);

                tasks::status_task::recv(
                    &msg,
                    &mut task_mgr.sender,
                    &mut task_mgr.bsp,
                    &mut task_mgr.data,
                    &mut task_mgr.metrics,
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
