//! Event/timer intrusive list (port of `plat-*/event.c` and `event.h`).
//!
//! `Event` and `LinkedList` use the exact packed 32-bit-pointer C layout so
//! they can be embedded in the C-compatible `TaskDescriptor` (and inspected by
//! the original offsets). Operations mirror the original circular intrusive
//! list, sorted by deadline.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::arch_arm::arm;
use crate::ptrcompat::{decode_addr, decode_ptr, encode_addr, encode_ptr};

pub type EventHandler = fn(&mut Event, *mut u8);

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LinkedList {
    pub prev: u32,
    pub next: u32,
}

impl LinkedList {
    pub const fn empty() -> Self {
        LinkedList { prev: 0, next: 0 }
    }
}

#[repr(C, packed)]
pub struct Event {
    pub list: LinkedList,
    pub deadline: u64,
    pub interval: u64,
    pub handler: u32,
    pub opaque: u32,
}

impl Event {
    pub const fn new() -> Self {
        Event {
            list: LinkedList::empty(),
            deadline: 0,
            interval: 0,
            handler: 0,
            opaque: 0,
        }
    }
}

impl Default for Event {
    fn default() -> Self {
        Event::new()
    }
}

impl Event {
    pub fn deadline(&self) -> u64 {
        unsafe { read_deadline(self as *const Event) }
    }

    pub fn interval(&self) -> u64 {
        unsafe { read_interval(self as *const Event) }
    }

    pub fn handler_addr(&self) -> u32 {
        unsafe { read_handler(self as *const Event) }
    }

    pub fn opaque_addr(&self) -> u32 {
        unsafe { read_opaque(self as *const Event) }
    }
}

/// Global event queue head. The original C tree named this `EventList` in each
/// platform `event.c`; a single active platform is used per firmware build, so
/// the shared list is exposed under the same symbol and layout.
#[no_mangle]
pub static mut EventList: Event = Event::new();

#[inline]
unsafe fn read_deadline(e: *const Event) -> u64 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*e).deadline))
}

#[inline]
unsafe fn write_deadline(e: *mut Event, v: u64) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*e).deadline), v);
}

#[inline]
unsafe fn read_interval(e: *const Event) -> u64 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*e).interval))
}

#[inline]
unsafe fn write_interval(e: *mut Event, v: u64) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*e).interval), v);
}

#[inline]
unsafe fn read_handler(e: *const Event) -> u32 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*e).handler))
}

#[inline]
unsafe fn write_handler(e: *mut Event, v: u32) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*e).handler), v);
}

#[inline]
unsafe fn read_opaque(e: *const Event) -> u32 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*e).opaque))
}

#[inline]
unsafe fn write_opaque(e: *mut Event, v: u32) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*e).opaque), v);
}

#[inline]
unsafe fn read_prev_handle(e: *const Event) -> u32 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*e).list.prev))
}

#[inline]
unsafe fn read_next_handle(e: *const Event) -> u32 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*e).list.next))
}

#[inline]
unsafe fn write_prev_handle(e: *mut Event, v: u32) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*e).list.prev), v);
}

#[inline]
unsafe fn write_next_handle(e: *mut Event, v: u32) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*e).list.next), v);
}

#[inline]
unsafe fn event_prev(e: *mut Event) -> *mut Event {
    decode_ptr::<Event>(read_prev_handle(e))
}

#[inline]
unsafe fn event_next(e: *mut Event) -> *mut Event {
    decode_ptr::<Event>(read_next_handle(e))
}

#[inline]
unsafe fn head_ptr() -> *mut Event {
    core::ptr::addr_of_mut!(EventList)
}

unsafe fn set_head_links_to_self() {
    let head = head_ptr();
    let handle = encode_ptr(head);
    write_prev_handle(head, handle);
    write_next_handle(head, handle);
    write_deadline(head, 0);
    write_interval(head, 0);
    write_handler(head, 0);
    write_opaque(head, 0);
}

unsafe fn ensure_list() {
    let head = head_ptr();
    if read_prev_handle(head) == 0 || read_next_handle(head) == 0 {
        set_head_links_to_self();
    }
}

unsafe fn unlink_event(event: *mut Event) {
    let prev_handle = read_prev_handle(event);
    let next_handle = read_next_handle(event);
    if next_handle != 0 {
        let next = decode_ptr::<Event>(next_handle);
        write_prev_handle(next, prev_handle);
    }
    if prev_handle != 0 {
        let prev = decode_ptr::<Event>(prev_handle);
        write_next_handle(prev, next_handle);
    }
    write_prev_handle(event, 0);
    write_next_handle(event, 0);
}

pub fn event_setup() -> i32 {
    unsafe {
        set_head_links_to_self();
    }
    0
}

fn add_locked(
    new_event: &mut Event,
    timeout: u64,
    handler: EventHandler,
    opaque: *mut u8,
    set_opaque: bool,
    on_first: &mut Option<&mut dyn FnMut(u64)>,
) -> i32 {
    let e = new_event as *mut Event;
    unsafe {
        ensure_list();
        if read_prev_handle(e) != 0 || read_next_handle(e) != 0 {
            unlink_event(e);
        }

        write_handler(e, encode_addr(handler as usize));
        write_interval(e, timeout);
        let now = crate::platforms::timer_now_microseconds();
        write_deadline(e, now.wrapping_add(timeout));
        if set_opaque {
            write_opaque(e, encode_ptr(opaque));
        }

        let head = head_ptr();
        let mut insert_at = head;
        let mut first = true;
        while insert_at != event_next(insert_at) {
            if read_deadline(insert_at) > read_deadline(e) {
                break;
            }
            first = false;
            insert_at = event_next(insert_at);
            if insert_at == head {
                break;
            }
        }

        let new_handle = encode_ptr(e);
        let prev = event_prev(insert_at);
        let prev_handle = read_prev_handle(insert_at);
        let insert_handle = encode_ptr(insert_at);
        write_prev_handle(e, prev_handle);
        write_next_handle(e, insert_handle);
        if !prev.is_null() {
            write_next_handle(prev, new_handle);
        }
        write_prev_handle(insert_at, new_handle);

        if first {
            if let Some(cb) = on_first.as_mut() {
                cb(timeout);
            }
        }
    }
    0
}

/// Shared `event_add` implementation.
///
/// `set_opaque` mirrors the S5L8720 C implementation which notably omits the
/// `newEvent->opaque = opaque` assignment. `on_first` is invoked inside the
/// critical section when the original insertion loop's `first` flag remains
/// set (used by the A4/S5L8920 one-shot timer arming code).
pub fn event_add_with(
    new_event: &mut Event,
    timeout: u64,
    handler: EventHandler,
    opaque: *mut u8,
    set_opaque: bool,
    mut on_first: Option<&mut dyn FnMut(u64)>,
) -> i32 {
    arm::enter_critical_section();
    let r = add_locked(
        new_event,
        timeout,
        handler,
        opaque,
        set_opaque,
        &mut on_first,
    );
    arm::leave_critical_section();
    r
}

pub fn event_add(
    new_event: &mut Event,
    timeout: u64,
    handler: EventHandler,
    opaque: *mut u8,
) -> i32 {
    event_add_with(new_event, timeout, handler, opaque, true, None)
}

/// Shared `event_readd` implementation. The callback performs the platform
/// `event_add` call; the C implementations call `event_add` from inside an
/// already-entered critical section, so the nested enter/leave is preserved.
pub fn event_readd_with<F>(event: &mut Event, new_interval: u64, add: F) -> i32
where
    F: FnOnce(&mut Event, u64, EventHandler, *mut u8) -> i32,
{
    arm::enter_critical_section();
    let result;
    unsafe {
        ensure_list();
        let e = event as *mut Event;
        if read_prev_handle(e) != 0 || read_next_handle(e) != 0 {
            unlink_event(e);
        }
        let interval = if new_interval == 0 {
            let old = read_interval(e);
            if old == 0 {
                arm::leave_critical_section();
                return -1;
            }
            old
        } else {
            new_interval
        };
        let handler_addr = read_handler(e);
        let opaque_handle = read_opaque(e);
        let handler: EventHandler =
            core::mem::transmute::<usize, EventHandler>(decode_addr(handler_addr));
        let opaque = decode_ptr::<u8>(opaque_handle);
        let _ = add(&mut *e, interval, handler, opaque);
        result = 0;
    }
    arm::leave_critical_section();
    result
}

pub fn event_readd(event: &mut Event, new_interval: u64) -> i32 {
    event_readd_with(event, new_interval, |e, interval, handler, opaque| {
        event_add(e, interval, handler, opaque)
    })
}

/// Next pending event deadline, if any. Used by platforms which program a
/// one-shot timer to the head of the event queue.
pub fn next_deadline() -> Option<u64> {
    unsafe {
        ensure_list();
        let head = head_ptr();
        let first = event_next(head);
        if first.is_null() || first == head {
            None
        } else {
            Some(read_deadline(first))
        }
    }
}

/// Fire all events whose deadline has elapsed. Events are removed before
/// dispatch, exactly like the C implementation; handlers which want to run
/// again must call [`event_readd`]. Returns the number of events fired.
pub fn event_poll(now: u64) -> usize {
    let mut fired = 0;
    unsafe {
        ensure_list();
        let head = head_ptr();
        loop {
            let first = event_next(head);
            if first.is_null() || first == head {
                break;
            }
            if now >= read_deadline(first) {
                unlink_event(first);
                let handler_addr = read_handler(first);
                let opaque_handle = read_opaque(first);
                if handler_addr != 0 {
                    let handler: EventHandler =
                        core::mem::transmute::<usize, EventHandler>(decode_addr(handler_addr));
                    let opaque = decode_ptr::<u8>(opaque_handle);
                    handler(&mut *first, opaque);
                    fired += 1;
                }
            } else {
                break;
            }
        }
    }
    fired
}
