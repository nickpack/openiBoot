//! Host-side unit tests for the core, dependency-free routines.

use openiboot::aes::{decrypt_block_raw, encrypt_block_raw, AesKeyLen};
use openiboot::aes_wrap::{aes_unwrap_key, aes_wrap_key};
use openiboot::error::*;
use openiboot::printf::{sprintf, FormatArg};
use openiboot::sha1::sha1;
use openiboot::util;

#[test]
fn error_codes_round_trip() {
    assert!(!failed(SUCCESS));
    assert!(failed(EIO));
    assert_eq!(error_code(EIO), 2);
    assert_eq!(success_value(EIO), 2);
    assert!(succeeded(0x1234));
    assert!(failed(error(0x1234)));
}

#[test]
fn parse_numbers_match_c_style() {
    assert_eq!(util::parse_number_u32("123"), 123);
    assert_eq!(util::parse_number_u32("0x10"), 16);
    assert_eq!(util::parse_number_u32("0b1010"), 10);
    assert_eq!(util::parse_number_u32("010"), 8);
    assert_eq!(util::parse_number_u32("-1"), u32::MAX);
}

#[test]
fn hex_round_trip() {
    assert_eq!(util::hex_to_bytes("deadbeef"), vec![0xde, 0xad, 0xbe, 0xef]);
    assert_eq!(util::bytes_to_hex(&[0xde, 0xad, 0xbe, 0xef]), "deadbeef");
}

#[test]
fn tokenize_handles_quotes_and_escapes() {
    let args = util::tokenize("boot \"hello world\" a\\ b");
    assert_eq!(args.len(), 3);
    assert_eq!(args[0], "boot");
    assert_eq!(args[1], "hello world");
    assert!(args[2].starts_with('a'));
}

#[test]
fn crc32_and_adler32_match_reference() {
    assert_eq!(util::crc32(None, b"123456789"), 0xCBF4_3926);
    assert_eq!(util::adler32(b"Wikipedia"), 0x11E6_0398);
}

#[test]
fn power_of_two_rounding() {
    assert_eq!(util::next_power_of_two(0), 1);
    assert_eq!(util::next_power_of_two(1), 1);
    assert_eq!(util::next_power_of_two(3), 4);
    assert_eq!(util::next_power_of_two(4), 4);
    assert_eq!(util::next_power_of_two(5), 8);
}

#[test]
fn sha1_known_vectors() {
    assert_eq!(
        util::bytes_to_hex(&sha1(b"")),
        "da39a3ee5e6b4b0d3255bfef95601890afd80709"
    );
    assert_eq!(
        util::bytes_to_hex(&sha1(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        util::bytes_to_hex(&sha1(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
    );
}

#[test]
fn aes128_ecb_vector() {
    let key = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f,
    ];
    let mut block = [
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ];
    encrypt_block_raw(&key, AesKeyLen::Aes128, &mut block);
    assert_eq!(
        util::bytes_to_hex(&block),
        "69c4e0d86a7b0430d8cdb78070b4c55a"
    );
    decrypt_block_raw(&key, AesKeyLen::Aes128, &mut block);
    assert_eq!(
        util::bytes_to_hex(&block),
        "00112233445566778899aabbccddeeff"
    );
}

#[test]
fn aes256_ecb_vector() {
    let key = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
        0x1e, 0x1f,
    ];
    let mut block = [
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ];
    encrypt_block_raw(&key, AesKeyLen::Aes256, &mut block);
    assert_eq!(
        util::bytes_to_hex(&block),
        "8ea2b7ca516745bfeafc49904b496089"
    );
    decrypt_block_raw(&key, AesKeyLen::Aes256, &mut block);
    assert_eq!(
        util::bytes_to_hex(&block),
        "00112233445566778899aabbccddeeff"
    );
}

#[test]
fn aes_key_wrap_round_trip() {
    let kek = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f,
    ];
    let plaintext = [
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ];
    let mut wrapped = [0u8; 24];
    assert_eq!(
        aes_wrap_key(
            &kek,
            AesKeyLen::Aes128,
            None,
            &mut wrapped,
            &plaintext
        ),
        24
    );
    assert_eq!(
        util::bytes_to_hex(&wrapped),
        "1fa68b0a8112b447aef34bd8fb5a7b829d3e862371d2cfe5"
    );
    // The original unwrap verifies the first eight bytes of the recovered
    // output against the IV, so exercise the inverse with the default IV.
    let mut unwrapped = [0u8; 16];
    assert_eq!(
        aes_unwrap_key(
            &kek,
            AesKeyLen::Aes128,
            None,
            &mut unwrapped,
            &wrapped
        ),
        0
    );
}

#[test]
fn script_split_file_splits_lines_and_terminators() {
    let mut data = b"title Linux\nkernel zImage\n".to_vec();
    let cmds = openiboot::scripting::script_split_file(&mut data);
    assert_eq!(cmds, vec![b"title Linux".to_vec(), b"kernel zImage".to_vec()]);

    let mut unterminated = b"echo hi".to_vec();
    assert_eq!(
        openiboot::scripting::script_split_file(&mut unterminated),
        vec![b"echo hi".to_vec()]
    );
}

#[test]
fn boot_entries_form_circular_list() {
    use openiboot::actions;
    actions::setup_init();
    actions::setup_title("first");
    actions::setup_title("second");
    assert_eq!(actions::setup_current().title.as_deref(), Some("second"));
    let titles: Vec<_> = actions::setup_entries()
        .into_iter()
        .map(|e| e.title.unwrap_or_default())
        .collect();
    assert_eq!(titles, vec!["first", "second"]);

    actions::setup_next(); // wraps to root/console
    assert_eq!(actions::setup_current().title.as_deref(), Some(""));
    actions::setup_next();
    assert_eq!(actions::setup_current().title.as_deref(), Some("first"));
    actions::setup_prev();
    assert_eq!(actions::setup_current().title.as_deref(), Some(""));
    actions::setup_prev();
    assert_eq!(actions::setup_current().title.as_deref(), Some("second"));
}

#[test]
fn sprintf_formats_integers_strings_and_hex() {
    assert_eq!(
        sprintf("%s %d %u %x", &[
            FormatArg::Str("hi"),
            FormatArg::Int(-5),
            FormatArg::UInt(42),
            FormatArg::UInt(0xbeef),
        ]),
        "hi -5 42 beef"
    );
    assert_eq!(sprintf("%5d", &[FormatArg::Int(42)]), "   42");
    assert_eq!(sprintf("%-5d", &[FormatArg::Int(42)]), "42   ");
    assert_eq!(sprintf("%05d", &[FormatArg::Int(-5)]), "-0005");
    assert_eq!(sprintf("%6s|", &[FormatArg::Str("ab")]), "    ab|");
    assert_eq!(sprintf("%-6s|", &[FormatArg::Str("ab")]), "ab    |");
    assert_eq!(sprintf("%3c", &[FormatArg::Char('x')]), "  x");
}

#[test]
fn c_struct_layouts_match_assembly_offsets() {
    use openiboot::event::{Event, LinkedList};
    use openiboot::tasks::{TaskDescriptor, TaskRegisterState};
    use std::mem::offset_of;

    assert_eq!(std::mem::size_of::<LinkedList>(), 8);
    assert_eq!(std::mem::size_of::<Event>(), 0x20);
    assert_eq!(offset_of!(Event, deadline), 0x08);
    assert_eq!(offset_of!(Event, interval), 0x10);
    assert_eq!(offset_of!(Event, handler), 0x18);
    assert_eq!(offset_of!(Event, opaque), 0x1c);

    assert_eq!(std::mem::size_of::<TaskRegisterState>(), 0x28);
    assert_eq!(std::mem::size_of::<TaskDescriptor>(), 0x98);
    assert_eq!(offset_of!(TaskDescriptor, identifier1), 0x00);
    assert_eq!(offset_of!(TaskDescriptor, task_list), 0x04);
    assert_eq!(offset_of!(TaskDescriptor, runqueue_list), 0x0c);
    assert_eq!(offset_of!(TaskDescriptor, state), 0x14);
    assert_eq!(offset_of!(TaskDescriptor, critical_section_nest_count), 0x18);
    assert_eq!(offset_of!(TaskDescriptor, saved_registers), 0x1c);
    assert_eq!(offset_of!(TaskDescriptor, sleep_event), 0x44);
    assert_eq!(offset_of!(TaskDescriptor, linked_list_3), 0x64);
    assert_eq!(offset_of!(TaskDescriptor, exit_state), 0x6c);
    assert_eq!(offset_of!(TaskDescriptor, task_routine), 0x70);
    assert_eq!(offset_of!(TaskDescriptor, unknown_passed_value), 0x74);
    assert_eq!(offset_of!(TaskDescriptor, storage), 0x78);
    assert_eq!(offset_of!(TaskDescriptor, storage_size), 0x7c);
    assert_eq!(offset_of!(TaskDescriptor, task_name), 0x80);
    assert_eq!(offset_of!(TaskDescriptor, identifier2), 0x90);
    assert_eq!(offset_of!(TaskDescriptor, was_woken), 0x94);

    assert_eq!(std::mem::size_of::<openiboot::platforms::types::InterruptHandler>(), 12);
}

use std::sync::Mutex;

static SCHEDULER_SERIAL: Mutex<()> = Mutex::new(());

static EVENT_LOG: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn record_event(_event: &mut openiboot::event::Event, opaque: *mut u8) {
    EVENT_LOG.lock().unwrap().push(opaque as usize);
}

#[test]
fn event_queue_sorts_polls_and_readds_like_c() {
    use openiboot::event::{
        event_add, event_add_with, event_poll, event_readd, event_readd_with, event_setup,
        next_deadline, Event,
    };

    let _guard = SCHEDULER_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    event_setup();
    EVENT_LOG.lock().unwrap().clear();

    let mut a = Event::new();
    let mut b = Event::new();
    let mut c = Event::new();
    assert_eq!(event_add(&mut a, 3_000_000, record_event, 1 as *mut u8), 0);
    assert_eq!(event_add(&mut b, 1_000_000, record_event, 2 as *mut u8), 0);
    assert_eq!(event_add(&mut c, 2_000_000, record_event, 3 as *mut u8), 0);
    assert!(b.deadline() <= c.deadline());
    assert!(c.deadline() <= a.deadline());
    assert_eq!(next_deadline(), Some(b.deadline()));

    // Adding an already-queued event unlinks it first, matching C.
    assert_eq!(event_add(&mut a, 4_000_000, record_event, 4 as *mut u8), 0);
    assert_eq!(event_poll(0), 0);
    assert_eq!(event_poll(u64::MAX), 3);
    assert_eq!(*EVENT_LOG.lock().unwrap(), vec![2, 3, 4]);
    assert_eq!(next_deadline(), None);

    // event_readd(0) preserves the existing interval and handler/opaque.
    assert_eq!(event_readd(&mut b, 0), 0);
    assert_eq!(b.interval(), 1_000_000);
    assert_eq!(b.handler_addr(), openiboot::ptrcompat::encode_addr(record_event as *const () as usize));
    assert_eq!(event_poll(u64::MAX), 1);
    assert_eq!(*EVENT_LOG.lock().unwrap(), vec![2, 3, 4, 2]);

    // readd on an event with interval 0 returns -1.
    let mut empty = Event::new();
    assert_eq!(event_readd(&mut empty, 0), -1);

    // The S5L8720 C implementation omits `newEvent->opaque = opaque`.
    let mut s = Event::new();
    assert_eq!(
        event_add_with(&mut s, 2_000_000, record_event, 9 as *mut u8, true, None),
        0
    );
    let saved_opaque = s.opaque_addr();
    assert_eq!(
        event_add_with(&mut s, 2_000_000, record_event, 10 as *mut u8, false, None),
        0
    );
    assert_eq!(s.opaque_addr(), saved_opaque);
    EVENT_LOG.lock().unwrap().clear();
    assert_eq!(event_poll(u64::MAX), 1);
    assert_eq!(*EVENT_LOG.lock().unwrap(), vec![9]);

    // A4/S5L8920 arm the one-shot timer only when the C `first` flag stays set;
    // in practice that is an insertion into an empty list.
    let mut first_calls = Vec::new();
    {
        let mut cb = |timeout: u64| first_calls.push(timeout);
        let mut first = Event::new();
        let mut second = Event::new();
        assert_eq!(
            event_add_with(
                &mut first,
                5_000_000,
                record_event,
                21 as *mut u8,
                true,
                Some(&mut cb)
            ),
            0
        );
        assert_eq!(
            event_add_with(
                &mut second,
                1_000_000,
                record_event,
                22 as *mut u8,
                true,
                Some(&mut cb)
            ),
            0
        );
    }
    assert_eq!(first_calls, vec![5_000_000]);
    let _ = event_poll(u64::MAX);

    let mut readd_calls = Vec::new();
    {
        let mut add = |ev: &mut Event, timeout, handler, opaque| {
            let mut cb = |t: u64| readd_calls.push(t);
            event_add_with(ev, timeout, handler, opaque, true, Some(&mut cb))
        };
        assert_eq!(event_readd_with(&mut b, 0, &mut add), 0);
    }
    assert_eq!(readd_calls, vec![1_000_000]);
    let _ = event_poll(u64::MAX);
}

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static TASK_STAGE: AtomicU32 = AtomicU32::new(0);
static TASK_CRITICAL_AFTER_START: AtomicU32 = AtomicU32::new(0);
static TASK_CRITICAL_AFTER_YIELD: AtomicU32 = AtomicU32::new(0);
static TASK_RESUMED: AtomicBool = AtomicBool::new(false);

unsafe fn task_critical_count(td: *const openiboot::tasks::TaskDescriptor) -> u32 {
    std::ptr::read_unaligned(std::ptr::addr_of!((*td).critical_section_nest_count))
}

fn host_test_task(_arg: *mut u8) {
    let cur = openiboot::tasks::current_running();
    TASK_CRITICAL_AFTER_START.store(unsafe { task_critical_count(cur) }, Ordering::SeqCst);
    TASK_STAGE.store(1, Ordering::SeqCst);
    let yielded = openiboot::tasks::task_yield();
    TASK_STAGE.store(yielded, Ordering::SeqCst);
    let cur = openiboot::tasks::current_running();
    TASK_CRITICAL_AFTER_YIELD.store(unsafe { task_critical_count(cur) }, Ordering::SeqCst);
    TASK_RESUMED.store(true, Ordering::SeqCst);
    // Returning enters task_stop, which removes and swaps back out.
}

#[test]
fn host_tasks_switch_run_yield_and_stop() {
    use openiboot::tasks::{self, TaskState};

    let _guard = SCHEDULER_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    TASK_STAGE.store(0, Ordering::SeqCst);
    TASK_CRITICAL_AFTER_START.store(99, Ordering::SeqCst);
    TASK_CRITICAL_AFTER_YIELD.store(99, Ordering::SeqCst);
    TASK_RESUMED.store(false, Ordering::SeqCst);

    tasks::tasks_setup();
    // platform_init calls LeaveCriticalSection after initialising the
    // scheduler, bringing the bootstrap task's nest count from 1 to 0.
    openiboot::arch_arm::asmhelpers::leave_critical_section();
    let bootstrap = tasks::current_running();
    assert!(!bootstrap.is_null());

    let mut task = tasks::task_init("host test", 256 * 1024);
    let task_ptr = task.as_mut() as *mut tasks::TaskDescriptor;
    assert_eq!(
        tasks::task_start(task.as_mut(), host_test_task, std::ptr::null_mut()),
        SUCCESS
    );

    // The task ran until its first task_yield, which switched back to the
    // bootstrap task at the suspension point inside task_start.
    assert_eq!(TASK_STAGE.load(Ordering::SeqCst), 1);
    assert_eq!(TASK_CRITICAL_AFTER_START.load(Ordering::SeqCst), 0);
    assert!(!TASK_RESUMED.load(Ordering::SeqCst));
    assert_eq!(tasks::current_running(), bootstrap);
    assert_eq!(task.state(), TaskState::Running);
    assert_eq!(unsafe { task_critical_count(task_ptr) }, 1);
    assert_eq!(unsafe { task_critical_count(bootstrap) }, 0);

    // Yielding from bootstrap resumes the suspended task; it returns and
    // task_stop removes it and switches back.
    assert_eq!(tasks::task_yield(), success_value(1));
    assert!(TASK_RESUMED.load(Ordering::SeqCst));
    assert_eq!(TASK_STAGE.load(Ordering::SeqCst), success_value(1));
    assert_eq!(TASK_CRITICAL_AFTER_YIELD.load(Ordering::SeqCst), 0);
    assert_eq!(tasks::current_running(), bootstrap);
    assert_eq!(task.state(), TaskState::Stopped);
    assert_eq!(unsafe { task_critical_count(bootstrap) }, 0);

    // With only bootstrap left, yielding reports no switch.
    assert_eq!(tasks::task_yield(), success_value(0));
    tasks::task_destroy(&mut task);
}
