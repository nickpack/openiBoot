//! Host-side cooperative task context switching.
//!
//! The bare-metal build uses the original ARM `SwapTask`/`StartTask`
//! assembly. On 64-bit hosts the C-compatible `TaskDescriptor` can only hold
//! 32-bit register fields, so the host simulator keeps the actual callee-saved
//! host register state in an out-of-band [`HostContext`] attached to each task
//! descriptor. Each task runs on the stack allocated by `task_init`, mirroring
//! the original `storage`/`storageSize` stack semantics.

#![cfg(not(target_arch = "arm"))]


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::tasks::TaskDescriptor;
use crate::alloc::collections::HashMap;
use crate::alloc::sync::{Mutex, OnceLock};

/// Fixed-size register save area. Layout is architecture-specific and matches
/// the assembly below.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct HostContext {
    regs: [u64; 24],
}

impl HostContext {
    const fn zeroed() -> Self {
        HostContext { regs: [0; 24] }
    }
}

static CONTEXTS: OnceLock<Mutex<HashMap<usize, usize>>> = OnceLock::new();

fn contexts() -> &'static Mutex<HashMap<usize, usize>> {
    CONTEXTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn context_for(td: *mut TaskDescriptor) -> *mut HostContext {
    let key = td as usize;
    let mut map = match contexts().lock() {
        Ok(v) => v,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some(&ctx) = map.get(&key) {
        return ctx as *mut HostContext;
    }
    let ctx = Box::into_raw(Box::new(HostContext::zeroed()));
    map.insert(key, ctx as usize);
    ctx
}

/// Clear all saved host contexts (used when the scheduler is reinitialised).
pub fn reset() {
    let drained = {
        let mut map = match contexts().lock() {
            Ok(v) => v,
            Err(poisoned) => poisoned.into_inner(),
        };
        map.drain().map(|(_, ctx)| ctx).collect::<Vec<_>>()
    };
    for ctx in drained {
        unsafe {
            drop(Box::from_raw(ctx as *mut HostContext));
        }
    }
}

/// Drop any saved host context associated with a descriptor that is being
/// destroyed. The next `task_start` recreates it from scratch.
pub fn forget(td: *mut TaskDescriptor) {
    let key = td as usize;
    let removed = {
        let mut map = match contexts().lock() {
            Ok(v) => v,
            Err(poisoned) => poisoned.into_inner(),
        };
        map.remove(&key)
    };
    if let Some(ctx) = removed {
        unsafe {
            drop(Box::from_raw(ctx as *mut HostContext));
        }
    }
}

#[cfg(target_arch = "aarch64")]
impl HostContext {
    fn init_new(&mut self, fn_addr: usize, arg_addr: usize, stack_top: usize) {
        self.regs = [0; 24];
        // x19 = task routine, x20 = argument. The assembly trampoline moves
        // them into x0/x1 and calls `oib_host_task_entry`.
        self.regs[0] = fn_addr as u64;
        self.regs[1] = arg_addr as u64;
        self.regs[11] = host_task_trampoline_address() as u64; // x30 (LR)
        self.regs[12] = (stack_top & !15) as u64; // SP
    }
}

#[cfg(target_arch = "x86_64")]
impl HostContext {
    fn init_new(&mut self, fn_addr: usize, arg_addr: usize, stack_top: usize) {
        self.regs = [0; 24];
        // r12 = task routine, r13 = argument. The assembly trampoline moves
        // them into rdi/rsi and calls `oib_host_task_entry`.
        self.regs[2] = fn_addr as u64;
        self.regs[3] = arg_addr as u64;
        self.regs[7] = host_task_trampoline_address() as u64; // RIP
        // SysV function entry expects rsp % 16 == 8 (as if reached by CALL).
        self.regs[6] = (((stack_top & !15) as u64).wrapping_sub(8)) as u64; // RSP
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
impl HostContext {
    fn init_new(&mut self, _fn_addr: usize, _arg_addr: usize, _stack_top: usize) {}
}

/// Prepare a fresh host context for a task that is about to start.
pub fn prepare(td: *mut TaskDescriptor, fn_addr: usize, arg_addr: usize, stack_top: usize) {
    #[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
    {
        let ctx = context_for(td);
        unsafe {
            (*ctx).init_new(fn_addr, arg_addr, stack_top);
        }
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        let _ = (td, fn_addr, arg_addr, stack_top);
    }
}

/// Switch execution to `td`, saving the current task's host context.
pub fn swap_to(td: *mut TaskDescriptor) {
    #[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
    unsafe {
        let from = crate::tasks::CurrentRunning;
        if from.is_null() {
            crate::tasks::CurrentRunning = td;
            return;
        }
        if from == td {
            return;
        }
        let from_ctx = context_for(from);
        let to_ctx = context_for(td);
        crate::tasks::CurrentRunning = td;
        host_context_switch(from_ctx, to_ctx);
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    unsafe {
        crate::tasks::CurrentRunning = td;
    }
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
extern "C" {
    fn host_context_switch(from: *mut HostContext, to: *const HostContext);
    fn host_task_trampoline();
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn host_task_trampoline_address() -> usize {
    host_task_trampoline as *const () as usize
}

/// Entry called on the new task's stack. Mirrors ARM `StartTask`: passes the
/// prepared routine/argument to `task_run`.
#[no_mangle]
pub extern "C" fn oib_host_task_entry(fn_addr: usize, arg_addr: usize) {
    crate::tasks::task_run(fn_addr, arg_addr as *mut u8);
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
core::arch::global_asm!(
    r#"
    .text
    .p2align 2
    .globl _host_context_switch
_host_context_switch:
    stp x19, x20, [x0, #0]
    stp x21, x22, [x0, #16]
    stp x23, x24, [x0, #32]
    stp x25, x26, [x0, #48]
    stp x27, x28, [x0, #64]
    stp x29, x30, [x0, #80]
    mov x9, sp
    str x9, [x0, #96]
    stp d8, d9, [x0, #112]
    stp d10, d11, [x0, #128]
    stp d12, d13, [x0, #144]
    stp d14, d15, [x0, #160]
    mrs x9, fpcr
    mrs x10, fpsr
    stp x9, x10, [x0, #176]

    ldp x19, x20, [x1, #0]
    ldp x21, x22, [x1, #16]
    ldp x23, x24, [x1, #32]
    ldp x25, x26, [x1, #48]
    ldp x27, x28, [x1, #64]
    ldp x29, x30, [x1, #80]
    ldr x9, [x1, #96]
    mov sp, x9
    ldp d8, d9, [x1, #112]
    ldp d10, d11, [x1, #128]
    ldp d12, d13, [x1, #144]
    ldp d14, d15, [x1, #160]
    ldp x9, x10, [x1, #176]
    msr fpcr, x9
    msr fpsr, x10
    ret

    .p2align 2
    .globl _host_task_trampoline
_host_task_trampoline:
    mov x0, x19
    mov x1, x20
    bl _oib_host_task_entry
1:  b 1b
"#
);

#[cfg(all(target_arch = "aarch64", not(target_vendor = "apple")))]
core::arch::global_asm!(
    r#"
    .text
    .p2align 2
    .globl host_context_switch
host_context_switch:
    stp x19, x20, [x0, #0]
    stp x21, x22, [x0, #16]
    stp x23, x24, [x0, #32]
    stp x25, x26, [x0, #48]
    stp x27, x28, [x0, #64]
    stp x29, x30, [x0, #80]
    mov x9, sp
    str x9, [x0, #96]
    stp d8, d9, [x0, #112]
    stp d10, d11, [x0, #128]
    stp d12, d13, [x0, #144]
    stp d14, d15, [x0, #160]
    mrs x9, fpcr
    mrs x10, fpsr
    stp x9, x10, [x0, #176]

    ldp x19, x20, [x1, #0]
    ldp x21, x22, [x1, #16]
    ldp x23, x24, [x1, #32]
    ldp x25, x26, [x1, #48]
    ldp x27, x28, [x1, #64]
    ldp x29, x30, [x1, #80]
    ldr x9, [x1, #96]
    mov sp, x9
    ldp d8, d9, [x1, #112]
    ldp d10, d11, [x1, #128]
    ldp d12, d13, [x1, #144]
    ldp d14, d15, [x1, #160]
    ldp x9, x10, [x1, #176]
    msr fpcr, x9
    msr fpsr, x10
    ret

    .p2align 2
    .globl host_task_trampoline
host_task_trampoline:
    mov x0, x19
    mov x1, x20
    bl oib_host_task_entry
1:  b 1b
"#
);

#[cfg(all(target_arch = "x86_64", target_vendor = "apple"))]
core::arch::global_asm!(
    r#"
    .text
    .p2align 4
    .globl _host_context_switch
_host_context_switch:
    mov [rdi + 0], rbx
    mov [rdi + 8], rbp
    mov [rdi + 16], r12
    mov [rdi + 24], r13
    mov [rdi + 32], r14
    mov [rdi + 40], r15
    lea rax, [rsp + 8]
    mov [rdi + 48], rax
    mov rax, [rsp]
    mov [rdi + 56], rax
    stmxcsr dword ptr [rdi + 64]
    fnstcw word ptr [rdi + 68]

    mov rbx, [rsi + 0]
    mov rbp, [rsi + 8]
    mov r12, [rsi + 16]
    mov r13, [rsi + 24]
    mov r14, [rsi + 32]
    mov r15, [rsi + 40]
    mov rsp, [rsi + 48]
    ldmxcsr dword ptr [rsi + 64]
    fldcw word ptr [rsi + 68]
    jmp qword ptr [rsi + 56]

    .p2align 4
    .globl _host_task_trampoline
_host_task_trampoline:
    sub rsp, 8
    mov rdi, r12
    mov rsi, r13
    call _oib_host_task_entry
1:  jmp 1b
"#
);

#[cfg(all(target_arch = "x86_64", not(target_vendor = "apple")))]
core::arch::global_asm!(
    r#"
    .text
    .p2align 4
    .globl host_context_switch
host_context_switch:
    mov [rdi + 0], rbx
    mov [rdi + 8], rbp
    mov [rdi + 16], r12
    mov [rdi + 24], r13
    mov [rdi + 32], r14
    mov [rdi + 40], r15
    lea rax, [rsp + 8]
    mov [rdi + 48], rax
    mov rax, [rsp]
    mov [rdi + 56], rax
    stmxcsr dword ptr [rdi + 64]
    fnstcw word ptr [rdi + 68]

    mov rbx, [rsi + 0]
    mov rbp, [rsi + 8]
    mov r12, [rsi + 16]
    mov r13, [rsi + 24]
    mov r14, [rsi + 32]
    mov r15, [rsi + 40]
    mov rsp, [rsi + 48]
    ldmxcsr dword ptr [rsi + 64]
    fldcw word ptr [rsi + 68]
    jmp qword ptr [rsi + 56]

    .p2align 4
    .globl host_task_trampoline
host_task_trampoline:
    sub rsp, 8
    mov rdi, r12
    mov rsi, r13
    call oib_host_task_entry
1:  jmp 1b
"#
);
