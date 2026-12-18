//! Cooperative task scheduler port of `tasks.c`.
//!
//! `TaskDescriptor`, `TaskRegisterState` and the embedded `Event` match the
//! packed 32-bit C layout in `openiboot.S.h` exactly, so the ARM `SwapTask` and
//! critical-section assembly can access them by the original offsets. The
//! task lists are intrusive circular lists; ARM context switching is performed
//! by `arch_arm::asmhelpers::swap_task`/`StartTask`. On the host the same list
//! and state transitions run with `swap_task` emulated by updating
//! `CurrentRunning`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::arch_arm::asmhelpers;
use crate::arch_arm::arm;
use crate::error::{success_value, EINVAL, SUCCESS};
use crate::event::{Event, LinkedList};
use crate::ptrcompat::{decode_ptr, encode_addr, encode_ptr};
use crate::util;

pub const TASK_DEFAULT_STACK_SIZE: usize = 1024 * 1024;
pub const TASK_DESCRIPTOR_IDENTIFIER_1: u32 = 0x7461736b;
pub const TASK_DESCRIPTOR_IDENTIFIER_2: u32 = 0x74736b32;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Ready = 1,
    Running = 2,
    Sleeping = 4,
    Stopped = 5,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TaskRegisterState {
    pub r4: u32,
    pub r5: u32,
    pub r6: u32,
    pub r7: u32,
    pub r8: u32,
    pub r9: u32,
    pub r10: u32,
    pub r11: u32,
    pub sp: u32,
    pub lr: u32,
}

pub type TaskRoutineFunction = fn(*mut u8);

/// Packed layout matching `struct TaskDescriptor` in `includes/openiboot.h`
/// and the offsets in `openiboot.S.h`. Pointer-bearing fields are fixed 32-bit
/// C pointers (see [`crate::ptrcompat`]).
#[repr(C, packed)]
pub struct TaskDescriptor {
    pub identifier1: u32,
    pub task_list: LinkedList,
    pub runqueue_list: LinkedList,
    pub state: TaskState,
    pub critical_section_nest_count: u32,
    pub saved_registers: TaskRegisterState,
    pub sleep_event: Event,
    pub linked_list_3: LinkedList,
    pub exit_state: u32,
    pub task_routine: u32,
    pub unknown_passed_value: u32,
    pub storage: u32,
    pub storage_size: u32,
    pub task_name: [u8; 16],
    pub identifier2: u32,
    pub was_woken: u32,
}

unsafe impl Send for TaskDescriptor {}

impl TaskDescriptor {
    pub fn state(&self) -> TaskState {
        unsafe { core::ptr::read_unaligned(core::ptr::addr_of!(self.state)) }
    }

    pub fn set_state(&mut self, state: TaskState) {
        unsafe { core::ptr::write_unaligned(core::ptr::addr_of_mut!(self.state), state) }
    }

    pub const fn empty() -> Self {
        TaskDescriptor {
            identifier1: 0,
            task_list: LinkedList::empty(),
            runqueue_list: LinkedList::empty(),
            state: TaskState::Stopped,
            critical_section_nest_count: 0,
            saved_registers: TaskRegisterState {
                r4: 0,
                r5: 0,
                r6: 0,
                r7: 0,
                r8: 0,
                r9: 0,
                r10: 0,
                r11: 0,
                sp: 0,
                lr: 0,
            },
            sleep_event: Event::new(),
            linked_list_3: LinkedList::empty(),
            exit_state: 0,
            task_routine: 0,
            unknown_passed_value: 0,
            storage: 0,
            storage_size: 0,
            task_name: [0; 16],
            identifier2: 0,
            was_woken: 0,
        }
    }
}

static mut BOOTSTRAP_TASK: TaskDescriptor = TaskDescriptor::empty();
static mut IRQ_TASK_DESCRIPTOR: TaskDescriptor = TaskDescriptor::empty();

#[no_mangle]
pub static mut CurrentRunning: *mut TaskDescriptor = core::ptr::null_mut();

#[no_mangle]
pub static mut IRQTask: *mut TaskDescriptor = core::ptr::null_mut();

#[no_mangle]
pub static mut IRQBackupTask: *mut TaskDescriptor = core::ptr::null_mut();

pub fn current_running() -> *mut TaskDescriptor {
    unsafe { CurrentRunning }
}

pub fn irq_task() -> *mut TaskDescriptor {
    unsafe { IRQTask }
}

#[inline]
unsafe fn td_read_state(td: *const TaskDescriptor) -> TaskState {
    core::ptr::read_unaligned(core::ptr::addr_of!((*td).state))
}

#[inline]
unsafe fn td_write_state(td: *mut TaskDescriptor, state: TaskState) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*td).state), state);
}

#[inline]
unsafe fn td_write_critical(td: *mut TaskDescriptor, value: u32) {
    core::ptr::write_unaligned(
        core::ptr::addr_of_mut!((*td).critical_section_nest_count),
        value,
    );
}

#[inline]
unsafe fn td_read_was_woken(td: *const TaskDescriptor) -> u32 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*td).was_woken))
}

#[inline]
unsafe fn td_write_was_woken(td: *mut TaskDescriptor, value: u32) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*td).was_woken), value);
}

#[inline]
unsafe fn td_read_storage(td: *const TaskDescriptor) -> u32 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*td).storage))
}

#[inline]
unsafe fn td_write_storage(td: *mut TaskDescriptor, value: u32) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*td).storage), value);
}

#[inline]
unsafe fn td_read_storage_size(td: *const TaskDescriptor) -> u32 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*td).storage_size))
}

#[inline]
unsafe fn td_write_storage_size(td: *mut TaskDescriptor, value: u32) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*td).storage_size), value);
}

#[inline]
unsafe fn td_read_task_list_prev(td: *const TaskDescriptor) -> u32 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*td).task_list.prev))
}

#[inline]
unsafe fn td_read_task_list_next(td: *const TaskDescriptor) -> u32 {
    core::ptr::read_unaligned(core::ptr::addr_of!((*td).task_list.next))
}

#[inline]
unsafe fn td_write_task_list_prev(td: *mut TaskDescriptor, value: u32) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*td).task_list.prev), value);
}

#[inline]
unsafe fn td_write_task_list_next(td: *mut TaskDescriptor, value: u32) {
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*td).task_list.next), value);
}

unsafe fn td_task_list_next(td: *mut TaskDescriptor) -> *mut TaskDescriptor {
    decode_ptr::<TaskDescriptor>(td_read_task_list_next(td))
}

pub fn task_name(td: &TaskDescriptor) -> String {
    let bytes: [u8; 16] =
        unsafe { core::ptr::read_unaligned(core::ptr::addr_of!(td.task_name)) };
    let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..len]).into_owned()
}

unsafe fn ensure_tasks_setup() {
    if CurrentRunning.is_null() {
        tasks_setup();
    }
}

fn task_add_after(_a: *mut TaskDescriptor, _b: *mut TaskDescriptor) {
    arm::enter_critical_section();
    unsafe {
        let a_handle = encode_ptr(_a);
        let b_handle = encode_ptr(_b);
        let next_handle = td_read_task_list_next(_b);
        let next = decode_ptr::<TaskDescriptor>(next_handle);

        td_write_task_list_next(_b, a_handle);
        td_write_task_list_prev(_a, b_handle);
        if !next.is_null() {
            td_write_task_list_prev(next, a_handle);
        }
        td_write_task_list_next(_a, next_handle);
    }
    arm::leave_critical_section();
}

fn task_add_before(_a: *mut TaskDescriptor, _b: *mut TaskDescriptor) {
    arm::enter_critical_section();
    unsafe {
        let a_handle = encode_ptr(_a);
        let b_handle = encode_ptr(_b);
        let prev_handle = td_read_task_list_prev(_b);
        let prev = decode_ptr::<TaskDescriptor>(prev_handle);

        if !prev.is_null() {
            td_write_task_list_next(prev, a_handle);
        }
        td_write_task_list_prev(_a, prev_handle);
        td_write_task_list_prev(_b, a_handle);
        td_write_task_list_next(_a, b_handle);
    }
    arm::leave_critical_section();
}

fn task_remove(_t: *mut TaskDescriptor) {
    arm::enter_critical_section();
    unsafe {
        let prev_handle = td_read_task_list_prev(_t);
        let next_handle = td_read_task_list_next(_t);
        let prev = decode_ptr::<TaskDescriptor>(prev_handle);
        let next = decode_ptr::<TaskDescriptor>(next_handle);

        if !prev.is_null() {
            td_write_task_list_next(prev, next_handle);
        }
        if !next.is_null() {
            td_write_task_list_prev(next, prev_handle);
        }
        let self_handle = encode_ptr(_t);
        td_write_task_list_next(_t, self_handle);
        td_write_task_list_prev(_t, self_handle);
    }
    arm::leave_critical_section();
}

unsafe fn task_init_at(td: *mut TaskDescriptor, name: &str, stack_size: usize) {
    core::ptr::write_bytes(td as *mut u8, 0, core::mem::size_of::<TaskDescriptor>());

    core::ptr::write_unaligned(
        core::ptr::addr_of_mut!((*td).identifier1),
        TASK_DESCRIPTOR_IDENTIFIER_1,
    );
    core::ptr::write_unaligned(
        core::ptr::addr_of_mut!((*td).identifier2),
        TASK_DESCRIPTOR_IDENTIFIER_2,
    );

    let mut name_buf = [0u8; 16];
    for (dst, &src) in name_buf.iter_mut().take(15).zip(name.as_bytes().iter()) {
        *dst = src;
    }
    core::ptr::write_unaligned(core::ptr::addr_of_mut!((*td).task_name), name_buf);

    td_write_critical(td, 1);
    td_write_state(td, TaskState::Stopped);
    td_write_storage_size(td, stack_size as u32);
    if stack_size > 0 {
        let boxed = vec![0u8; stack_size].into_boxed_slice();
        let ptr = Box::into_raw(boxed) as *mut u8;
        td_write_storage(td, encode_ptr(ptr));
    } else {
        td_write_storage(td, 0);
    }

    let self_handle = encode_ptr(td);
    td_write_task_list_next(td, self_handle);
    td_write_task_list_prev(td, self_handle);

    let name_len = name_buf.iter().position(|&b| b == 0).unwrap_or(16);
    util::buffer_printf(&format!(
        "tasks: Initialized {}.\n",
        String::from_utf8_lossy(&name_buf[..name_len])
    ));
}

pub fn tasks_setup() {
    #[cfg(not(target_arch = "arm"))]
    crate::arch_arm::host_context::reset();
    unsafe {
        let bootstrap = core::ptr::addr_of_mut!(BOOTSTRAP_TASK);
        let irq = core::ptr::addr_of_mut!(IRQ_TASK_DESCRIPTOR);

        task_init_at(bootstrap, "bootstrap", 0);
        td_write_state(bootstrap, TaskState::Running);

        task_init_at(irq, "irq", 0);
        td_write_state(irq, TaskState::Running);

        IRQTask = irq;
        IRQBackupTask = core::ptr::null_mut();
        CurrentRunning = bootstrap;
    }
}

/// Allocate and initialise a task descriptor at a stable heap address. The
/// original C callers used static `TaskDescriptor` globals; the Rust callers
/// keep the returned `Box` alive for at least as long as the task, preserving
/// the intrusive-list/self-pointer invariants.
pub fn task_init(name: &str, stack_size: usize) -> Box<TaskDescriptor> {
    let mut td = Box::new(TaskDescriptor::empty());
    let ptr = td.as_mut() as *mut TaskDescriptor;
    unsafe {
        task_init_at(ptr, name, stack_size);
    }
    td
}

pub fn task_destroy(_td: &mut TaskDescriptor) {
    let td = _td as *mut TaskDescriptor;
    #[cfg(not(target_arch = "arm"))]
    crate::arch_arm::host_context::forget(td);
    unsafe {
        let storage_handle = td_read_storage(td);
        let storage_size = td_read_storage_size(td);
        if storage_handle != 0 && storage_size > 0 {
            let raw = decode_ptr::<u8>(storage_handle);
            if !raw.is_null() {
                let slice = core::ptr::slice_from_raw_parts_mut(raw, storage_size as usize);
                drop(Box::from_raw(slice));
            }
        }
    }
}

/// Port of `tasks.c` `task_run`, called by ARM `StartTask` with R0 = function
/// pointer and R1 = argument.
#[no_mangle]
pub extern "C" fn task_run(_fn: usize, _arg: *mut u8) {
    arm::leave_critical_section();

    let routine: TaskRoutineFunction = unsafe { core::mem::transmute(_fn) };
    routine(_arg);

    arm::enter_critical_section();
    task_stop();
}

pub fn task_start(_td: &mut TaskDescriptor, _fn: TaskRoutineFunction, _arg: *mut u8) -> u32 {
    unsafe {
        ensure_tasks_setup();
    }
    arm::enter_critical_section();

    let td = _td as *mut TaskDescriptor;
    let result;
    unsafe {
        if td_read_state(td) == TaskState::Stopped {
            td_write_critical(td, 1);

            let saved = core::ptr::addr_of_mut!((*td).saved_registers);
            core::ptr::write_unaligned(
                core::ptr::addr_of_mut!((*saved).r4),
                encode_addr(_fn as usize),
            );
            core::ptr::write_unaligned(
                core::ptr::addr_of_mut!((*saved).r5),
                encode_addr(_arg as usize),
            );
            core::ptr::write_unaligned(
                core::ptr::addr_of_mut!((*saved).lr),
                asmhelpers::start_task_address(),
            );
            let storage_ptr = decode_ptr::<u8>(td_read_storage(td));
            let stack_top = storage_ptr.wrapping_add(td_read_storage_size(td) as usize) as usize;
            let sp = encode_addr(stack_top);
            core::ptr::write_unaligned(core::ptr::addr_of_mut!((*saved).sp), sp);

            td_write_state(td, TaskState::Running);

            #[cfg(not(target_arch = "arm"))]
            crate::arch_arm::host_context::prepare(td, _fn as usize, _arg as usize, stack_top);

            if CurrentRunning == IRQTask {
                task_add_after(td, IRQBackupTask);
            } else {
                task_add_before(td, CurrentRunning);
                asmhelpers::swap_task(td);
            }

            arm::leave_critical_section();
            result = SUCCESS;
        } else {
            arm::leave_critical_section();
            result = EINVAL;
        }
    }
    result
}

pub fn task_stop() {
    unsafe {
        ensure_tasks_setup();
    }
    arm::enter_critical_section();

    unsafe {
        let current = CurrentRunning;
        if current == IRQTask {
            arm::leave_critical_section();
            util::buffer_printf("tasks: Cannot stop IRQ task.\r\n");
            return;
        }

        let next = td_task_list_next(current);
        if next == current || next.is_null() {
            arm::leave_critical_section();
            util::buffer_printf("tasks: Cannot stop last task! Expect hell to break loose now!\n");
            return;
        }

        td_write_state(current, TaskState::Stopped);
        task_remove(current);

        asmhelpers::swap_task(next);
    }
}

pub fn task_yield() -> u32 {
    unsafe {
        ensure_tasks_setup();
    }
    arm::enter_critical_section();

    unsafe {
        let current = CurrentRunning;
        if current == IRQTask {
            arm::leave_critical_section();
            util::buffer_printf("tasks: Can't swap during ISR!\r\n");
            return EINVAL;
        }

        let next = td_task_list_next(current);
        if !next.is_null() && next != current {
            asmhelpers::swap_task(next);
            arm::leave_critical_section();
            success_value(1)
        } else {
            arm::leave_critical_section();
            success_value(0)
        }
    }
}

pub fn tasks_run() {
    loop {
        if task_yield() == 0 {
            asmhelpers::wait_for_interrupt();
        }
    }
}

pub fn task_wake_event(_evt: &mut Event, _obj: *mut u8) {
    let task = _obj as *mut TaskDescriptor;
    unsafe {
        if CurrentRunning == IRQTask {
            task_add_before(task, IRQBackupTask);
        } else {
            task_add_before(task, CurrentRunning);
        }
    }
}

pub fn task_sleep(_ms: i32) -> u32 {
    unsafe {
        ensure_tasks_setup();
    }
    arm::enter_critical_section();

    unsafe {
        let current = CurrentRunning;
        if current == IRQTask {
            arm::leave_critical_section();
            util::buffer_printf("tasks: You can't suspend an ISR.\r\n");
            return EINVAL;
        }

        let next = td_task_list_next(current);
        if next == current || next.is_null() {
            arm::leave_critical_section();
            util::buffer_printf("tasks: Last thread cannot sleep!\n");
            let start = crate::platforms::timer_now_microseconds();
            let wait = (_ms as u64).wrapping_mul(1000);
            while crate::platforms::has_elapsed(start, wait) == 0 {
                asmhelpers::wait_for_interrupt();
            }
            return SUCCESS;
        }

        let ticks = (_ms as u32).wrapping_mul(1000) as u64;
        let task = current;
        task_remove(task);
        let sleep_event = core::ptr::addr_of_mut!((*task).sleep_event);
        crate::platforms::event_add(
            &mut *sleep_event,
            ticks,
            task_wake_event,
            task as *mut u8,
        );
        asmhelpers::swap_task(next);
        arm::leave_critical_section();
        SUCCESS
    }
}

pub fn task_suspend() {
    unsafe {
        ensure_tasks_setup();
    }
    arm::enter_critical_section();

    unsafe {
        let current = CurrentRunning;
        if current == IRQTask {
            arm::leave_critical_section();
            util::buffer_printf("tasks: You can't suspend an ISR.\r\n");
            return;
        }

        let next = td_task_list_next(current);
        if next == current || next.is_null() {
            arm::leave_critical_section();
            util::buffer_printf("tasks: Last task cannot be suspended!\r\n");
            return;
        }

        task_remove(current);
        asmhelpers::swap_task(next);
        arm::leave_critical_section();
    }
}

pub fn task_wait() {
    unsafe {
        public_ensure_setup_for_wait();
        let current = CurrentRunning;
        if !current.is_null() {
            td_write_was_woken(current, 0);
        }
    }
    task_suspend();
}

unsafe fn public_ensure_setup_for_wait() {
    ensure_tasks_setup();
}

pub fn task_wait_timeout(_ms: i32) -> u32 {
    unsafe {
        public_ensure_setup_for_wait();
        let current = CurrentRunning;
        if !current.is_null() {
            td_write_was_woken(current, 0);
        }
    }
    let _ = task_sleep(_ms);
    unsafe {
        let current = CurrentRunning;
        if current.is_null() {
            0
        } else {
            success_value(td_read_was_woken(current))
        }
    }
}

pub fn task_wake(_task: &mut TaskDescriptor) {
    unsafe {
        ensure_tasks_setup();
    }
    arm::enter_critical_section();
    unsafe {
        let task = _task as *mut TaskDescriptor;
        td_write_was_woken(task, 1);
        task_add_after(task, CurrentRunning);
        asmhelpers::swap_task(task);
        arm::leave_critical_section();
    }
}
