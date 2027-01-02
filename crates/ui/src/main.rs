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
mod clock;
mod crash;
mod dispatch;
mod fib;
mod font;
mod json;
mod metrics;
mod moq;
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

    tasks::random_task::init(&mut bsp, data);

    let mut task_mgr = tasks::TaskMgr::new(&mut sender, &mut bsp, &mut data, &mut metrics);

    let chat_mocha_task = tasks::chat_mocha_task::ChatMochaTask {};
    task_mgr.add_task(&chat_mocha_task);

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

    let random_task = tasks::random_task::RandomTask {};
    task_mgr.add_task(&random_task);

    let metrics_task = tasks::metrics_task::MetricsTask {};
    task_mgr.add_task(&metrics_task);

    info!("Starting version {}", VERSION.as_bytes());

    let hardware_version = task_mgr.bsp.info.get_hardware_version();
    let device_id = task_mgr.bsp.info.get_device_id();
    info!(
        "Hardware version {}, device ID {}",
        hardware_version, device_id
    );


    //let fib_task = tasks::fib_task::FibTask {};
    //task_mgr.add_task(&fib_task);

    let number = task_mgr.data.random.u128();
    info!(
        "Random number OK: {} {}",
        (number >> 64) as u64,
        number as u64
    );

    //panic!("test");

    if false {
        // Run quick performance test - historic results are in fib.rs file
        fib::fib_test();
    }

    #[cfg(feature = "exit")]
    task_mgr.sender.send(Msg::Keyboard { key: '\r' });

    if cfg!(not(feature = "std")) {
        debug!(
            "Starting stack usage is {} bytes out of {} reserved",
            stack::used_below(stack::base()),
            stack::reserved()
        );
    }

    // Quick performance test of the compression. This is after the log of the starting stack usage,
    // as it repaints the stack.
    json::perf_test();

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

        let chat_mocha_task = tasks::chat_mocha_task::ChatMochaTask {};
        task_mgr.add_task(&chat_mocha_task);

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

        let random_task = tasks::random_task::RandomTask {};
        task_mgr.add_task(&random_task);

        let fib_task = tasks::fib_task::FibTask {};
        task_mgr.add_task(&fib_task);

        info!("Start Fib");
        crate::fib::fib_test();
        info!("Done Fib");

        crate::json::perf_test();

        tasks::random_task::init(task_mgr.bsp, task_mgr.data);
        let id = task_mgr.data.random.u128();
        info!("Random id: {} {}", (id >> 64) as u64, id as u64);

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
                task_mgr.sender.send(Msg::MoqRelayStatus(true));
                task_mgr.sender.send(Msg::MoqChannelStatus {
                    channel_id: 0,
                    state: moq::MoqChannelState::Ready,
                });
            }
        }
    }
}
