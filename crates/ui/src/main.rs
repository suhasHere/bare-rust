//! Application main loop and entry point

#![no_std]
#![cfg_attr(not(feature = "std"), no_main)]

#[cfg(feature = "std")]
extern crate std;

extern crate bsp;
extern crate hal;
extern crate nstd;

use crate::channel::mpsc;

use bsp::led;
use bsp::led::Color;
use nstd::log::{self, Level, info};

mod channel;
mod dispatch;
mod fib;
mod font;
mod metrics;
mod msg;
mod semihost;
mod stack;
mod startup;
mod tasks;

pub use msg::Msg;
use nstd::debug;
//use crate::tasks::text_edit_task;

const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (", env!("GIT_VERSION"), ")");

#[cfg(not(feature = "std"))]
#[unsafe(export_name = "main")]
#[inline(never)]
/// Entry point for the application when the `std` feature is not enabled.
pub extern "C" fn reset() -> ! {
    main();
    panic!("E1");
}

//#[link_section = ".data"]
static mut HEAP_TASK_DATA: tasks::TaskData = tasks::TaskData::new();

fn alloc_task_data() -> &'static mut tasks::TaskData {
    #[allow(static_mut_refs)]
    unsafe {
        &mut HEAP_TASK_DATA
    }
}

#[cfg(feature = "std")]
fn print_memory_sizes() {
    use crate::tasks::*;

    std::println!("Size of Msg enum: {}", std::mem::size_of::<Msg>());
    std::println!(
        "Size of tasks::TaskData: {}",
        std::mem::size_of::<tasks::TaskData>()
    );
    std::println!(
        "Size of text_edit_task::Data: {}",
        std::mem::size_of::<text_edit_task::Data>()
    );
}

/// Sends one log line to the console. The whole line goes out in a single
/// print, so it is a single packet on the link to the host. The host ends the
/// line after each packet, but the simulator has to do it here.
fn log_to_console(level: Level, line: &[u8]) {
    // nstd levels count from Error = 1, HALO's from Error = 0
    bsp::console::log(halo::LogLevel(level as u8 - 1), line);
    #[cfg(feature = "std")]
    std::println!();
}

#[inline(never)]
/// Main function that initializes the system and runs the task manager.
fn main() {
    //msg::test_msg();

    let mut bsp = bsp::BSP::new();

    // Do before bsp.init so that messages logged by it are not dropped. Nothing
    // may be logged until bsp.init has set up the console UART.
    log::init(log_to_console, Level::Debug);

    bsp.init();

    //#[cfg(debug_assertions)]
    #[cfg(not(feature = "std"))]
    bsp.validate();

    led::set(Color::Blue);

    #[cfg(feature = "std")]
    print_memory_sizes();

    let (mut sender, receiver): (mpsc::Sender<msg::Msg>, mpsc::Receiver<msg::Msg>) =
        mpsc::channel();

    let mut metrics = metrics::Metrics::new();

    let mut data: &mut tasks::TaskData = alloc_task_data();

    data.junk_data[0] = 1;

    let mut task_mgr = tasks::TaskMgr::new(&mut sender, &mut bsp, &mut data, &mut metrics);

    let chat_task = tasks::chat_task::ChatTask {};
    task_mgr.add_task(&chat_task);

    let crypto_task = tasks::crypto_task::CryptoTask {};
    task_mgr.add_task(&crypto_task);

    let keyboard_task = tasks::keyboard_task::KeyboardTask {};
    task_mgr.add_task(&keyboard_task);

    let button_task = tasks::buttons_task::ButtonTask {};
    task_mgr.add_task(&button_task);

    let netlink_task = tasks::netlink_task::NetLinkTask {};
    task_mgr.add_task(&netlink_task);

    let mgmtlink_task = tasks::mgmtlink_task::MgmtLinkTask {};
    task_mgr.add_task(&mgmtlink_task);

    let render_task = tasks::render_task::RenderTask {};
    task_mgr.add_task(&render_task);

    let text_edit_task = tasks::text_edit_task::TextEditTask {};
    task_mgr.add_task(&text_edit_task);

    let status_task = tasks::status_task::StatusTask {};
    task_mgr.add_task(&status_task);

    //let fib_task = tasks::fib_task::FibTask {};
    //task_mgr.add_task(&fib_task);

    // Keep this last. Stack usage is only reset at the start of each pass over
    // the tasks, so the stack used to print the metrics would be counted
    // against any task that ran after it.
    let metrics_task = tasks::metrics_task::MetricsTask {};
    task_mgr.add_task(&metrics_task);

    info!("Starting version {}", VERSION.as_bytes());

    let hardware_version = task_mgr.bsp.info.get_hardware_version();
    let device_id = task_mgr.bsp.info.get_device_id();
    if let (Ok(hardware_version), Ok(device_id)) = (hardware_version, device_id) {
        info!(
            "Hardware version {}, device ID {}",
            hardware_version, device_id
        );
    } else {
        info!("Hardware version and device ID not available");
    }
    
    let (stack_usage, stack_current, stack_reserved) = stack::usage(false);
    if cfg!(not(feature = "std")) {
        _ = stack_current;
        debug!(
            "Starting stack usage {} bytes of {}",
            stack_usage, stack_reserved
        );
    }

    if false {
        // Run quick performance test - historic results are in fib.rs file
        fib::fib_test();
    }

    // _ = task_mgr.bsp.info.set_device_id(1);
    // _ = task_mgr.bsp.info.set_hardware_version(19);


    #[cfg(feature = "exit")]
    task_mgr.sender.send(Msg::Keyboard { key: '\r' });

    loop {
        task_mgr.run();
        dispatch::process(receiver, &mut task_mgr);

        #[cfg(feature = "exit")]
        {
            info!("Stopping");
            #[cfg(not(feature = "std"))]
            crate::semihost::exit(0);
            #[cfg(feature = "std")]
            break;
        }
        #[cfg(test)]
        #[allow(unreachable_code)]
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::*;
    //use super::*;

    //#[test]
    //fn test_main() {
    //    main();
    //}

    #[test]
    fn test_tasks() {
        let mut bsp = bsp::BSP::new();
        bsp.init();
        log::init(log_to_console, Level::Info);

        led::set(Color::Blue);

        bsp.validate();

        let (mut sender, receiver): (mpsc::Sender<msg::Msg>, mpsc::Receiver<msg::Msg>) =
            mpsc::channel();

        let mut metrics = metrics::Metrics::new();

        let mut data: &mut tasks::TaskData = alloc_task_data();

        let mut task_mgr = tasks::TaskMgr::new(&mut sender, &mut bsp, &mut data, &mut metrics);

        let button_task = tasks::buttons_task::ButtonTask {};
        task_mgr.add_task(&button_task);

        let chat_task = tasks::chat_task::ChatTask {};
        task_mgr.add_task(&chat_task);

        let crypto_task = tasks::crypto_task::CryptoTask {};
        task_mgr.add_task(&crypto_task);

        let keyboard_task = tasks::keyboard_task::KeyboardTask {};
        task_mgr.add_task(&keyboard_task);

        let metrics_task = tasks::metrics_task::MetricsTask {};
        task_mgr.add_task(&metrics_task);

        let netlink_task = tasks::netlink_task::NetLinkTask {};
        task_mgr.add_task(&netlink_task);

        let mgmtlink_task = tasks::mgmtlink_task::MgmtLinkTask {};
        task_mgr.add_task(&mgmtlink_task);

        let render_task = tasks::render_task::RenderTask {};
        task_mgr.add_task(&render_task);

        let text_edit_task = tasks::text_edit_task::TextEditTask {};
        task_mgr.add_task(&text_edit_task);

        let status_task = tasks::status_task::StatusTask {};
        task_mgr.add_task(&status_task);

        let fib_task = tasks::fib_task::FibTask {};
        task_mgr.add_task(&fib_task);

        crate::fib::fib_test();

        for i in 0..100 {
            task_mgr.run();
            dispatch::process(receiver, &mut task_mgr);

            if i == 5 {
                task_mgr.sender.send(Msg::Keyboard { key: 'A' });
            }
            if i == 10 {
                task_mgr.sender.send(Msg::Keyboard { key: '\r' });
            }
            if i == 15 {
                task_mgr.sender.send(Msg::BatteryLevel { percent: 50 });
                task_mgr.sender.send(Msg::UsbConnected(true));
            }
        }

        let stack_usage = stack::usage(false).0 as u32;
        if true {
            info!("test stack usage: {} bytes", stack_usage);
        }
    }
}
