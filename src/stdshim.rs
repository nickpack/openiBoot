//! Minimal stand-ins for the `std::sync` and `std::collections` items the
//! port relies on but the bare `alloc` crate does not carry.
//!
//! OpeniBoot is single-core, interrupt-driven code: a spin lock matches the
//! semantics of the original C critical sections (which disabled nothing and
//! simply assumed non-reentrancy), and the tiny hash map only backs small
//! register/pair tables. These types are wired in through `crate::alloc`
//! (`sync`/`collections`) on bare-metal builds.

use core::cell::UnsafeCell;
use core::hash::{Hash, Hasher};
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use crate::alloc::vec::Vec;

#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;

//
// Mutex
//

pub struct Mutex<T: ?Sized> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

// Single-core, spin-guarded access: `T` needs no `Send` bound.
unsafe impl<T> Sync for Mutex<T> {}

/// Poisoning does not exist here, but `std`'s `lock()` returns a `Result`,
/// and several call sites unwrap it or recover via `into_inner()`.
pub struct LockError<'a, T: ?Sized> {
    guard: MutexGuard<'a, T>,
}

impl<'a, T> LockError<'a, T> {
    pub fn into_inner(self) -> MutexGuard<'a, T> {
        self.guard
    }
}

// Mirrors `std`'s blanket `Debug` impl for `PoisonError`.
impl<T: ?Sized> core::fmt::Debug for LockError<'_, T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("LockError { .. }")
    }
}

pub struct MutexGuard<'a, T: ?Sized> {
    mutex: &'a Mutex<T>,
}

impl<T: ?Sized> Deref for MutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.mutex.data.get() }
    }
}

impl<T: ?Sized> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.mutex.data.get() }
    }
}

impl<T: ?Sized> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        self.mutex.locked.store(false, Ordering::Release);
    }
}

impl<T> Mutex<T> {
    pub const fn new(data: T) -> Self {
        Mutex { locked: AtomicBool::new(false), data: UnsafeCell::new(data) }
    }

    pub fn into_inner(self) -> T {
        self.data.into_inner()
    }
}

impl<T: ?Sized> Mutex<T> {
    pub fn lock(&self) -> Result<MutexGuard<'_, T>, LockError<'_, T>> {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        Ok(MutexGuard { mutex: self })
    }
}

//
// OnceLock
//

const UNINIT: u8 = 0;
const INITIALIZING: u8 = 1;
const READY: u8 = 2;

pub struct OnceLock<T> {
    state: AtomicU8,
    data: UnsafeCell<Option<T>>,
}

unsafe impl<T> Sync for OnceLock<T> {}

impl<T> OnceLock<T> {
    pub const fn new() -> Self {
        OnceLock { state: AtomicU8::new(UNINIT), data: UnsafeCell::new(None) }
    }

    pub fn get(&self) -> Option<&T> {
        if self.state.load(Ordering::Acquire) == READY {
            unsafe { (*self.data.get()).as_ref() }
        } else {
            None
        }
    }

    pub fn get_or_init<F: FnOnce() -> T>(&self, f: F) -> &T {
        if let Some(v) = self.get() {
            return v;
        }
        match self
            .state
            .compare_exchange(UNINIT, INITIALIZING, Ordering::Acquire, Ordering::Relaxed)
        {
            Ok(_) => {
                let value = f();
                unsafe { *self.data.get() = Some(value) };
                self.state.store(READY, Ordering::Release);
                unsafe { (*self.data.get()).as_ref().unwrap() }
            }
            Err(INITIALIZING) => {
                while self.state.load(Ordering::Acquire) != READY {
                    core::hint::spin_loop();
                }
                unsafe { (*self.data.get()).as_ref().unwrap() }
            }
            Err(_) => unsafe { (*self.data.get()).as_ref().unwrap() },
        }
    }

    pub fn set(&self, value: T) -> Result<(), T> {
        if self
            .state
            .compare_exchange(UNINIT, READY, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return Err(value);
        }
        unsafe { *self.data.get() = Some(value) };
        Ok(())
    }
}

//
// HashMap
//

/// FxHash-style multiplier hash; keys are small integers or short strings.
struct MulHasher {
    hash: usize,
}

const SEED: usize = 0x51_7c_c1_b7;

impl MulHasher {
    fn add(&mut self, word: usize) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(SEED);
    }
}

impl Hasher for MulHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(core::mem::size_of::<usize>());
        for chunk in &mut chunks {
            let mut w = [0u8; core::mem::size_of::<usize>()];
            w.copy_from_slice(chunk);
            self.add(usize::from_ne_bytes(w));
        }
        let mut tail = 0usize;
        for &b in chunks.remainder() {
            tail = (tail << 8) | b as usize;
        }
        self.add(tail);
    }

    fn write_u8(&mut self, i: u8) {
        self.add(i as usize);
    }
    fn write_u16(&mut self, i: u16) {
        self.add(i as usize);
    }
    fn write_u32(&mut self, i: u32) {
        self.add(i as usize);
    }
    fn write_u64(&mut self, i: u64) {
        self.add(i as usize);
        self.add((i >> 32) as usize);
    }
    fn write_usize(&mut self, i: usize) {
        self.add(i);
    }

    fn finish(&self) -> u64 {
        self.hash as u64
    }
}

fn hash_of<K: Hash>(key: &K) -> usize {
    let mut h = MulHasher { hash: SEED };
    key.hash(&mut h);
    h.finish() as usize
}

const INITIAL_BUCKETS: usize = 16;
const MAX_LOAD_NUM: usize = 3;
const MAX_LOAD_DEN: usize = 4;

/// Open-addressing hash map with linear probing and backward-shift delete.
pub struct HashMap<K, V> {
    buckets: Vec<Option<(K, V)>>,
    len: usize,
}

impl<K: Eq + Hash, V> Default for HashMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash, V> HashMap<K, V> {
    pub fn new() -> Self {
        HashMap { buckets: Vec::new(), len: 0 }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.buckets.clear();
        self.len = 0;
    }

    fn find(&self, key: &K) -> Option<usize> {
        if self.buckets.is_empty() {
            return None;
        }
        let mask = self.buckets.len() - 1;
        let mut i = hash_of(key) & mask;
        loop {
            match &self.buckets[i] {
                None => return None,
                Some((k, _)) if k == key => return Some(i),
                Some(_) => i = (i + 1) & mask,
            }
        }
    }

    fn grow(&mut self) {
        let new_cap = if self.buckets.is_empty() {
            INITIAL_BUCKETS
        } else {
            self.buckets.len() * 2
        };
        let old = core::mem::replace(
            &mut self.buckets,
            (0..new_cap).map(|_| None).collect::<Vec<Option<(K, V)>>>(),
        );
        let mask = new_cap - 1;
        for (k, v) in old.into_iter().flatten() {
            let mut i = hash_of(&k) & mask;
            while self.buckets[i].is_some() {
                i = (i + 1) & mask;
            }
            self.buckets[i] = Some((k, v));
        }
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        if let Some(i) = self.find(&key) {
            return Some(core::mem::replace(&mut self.buckets[i].as_mut().unwrap().1, value));
        }
        if self.len * MAX_LOAD_DEN >= self.buckets.len() * MAX_LOAD_NUM {
            self.grow();
        }
        let mask = self.buckets.len() - 1;
        let mut i = hash_of(&key) & mask;
        while self.buckets[i].is_some() {
            i = (i + 1) & mask;
        }
        self.buckets[i] = Some((key, value));
        self.len += 1;
        None
    }

    pub fn contains_key(&self, key: &K) -> bool {
        self.find(key).is_some()
    }

    pub fn get<Q: Eq + Hash>(&self, key: &Q) -> Option<&V>
    where
        K: core::borrow::Borrow<Q>,
    {
        let mask = if self.buckets.is_empty() {
            return None;
        } else {
            self.buckets.len() - 1
        };
        let mut i = hash_of(key) & mask;
        loop {
            match &self.buckets[i] {
                None => return None,
                Some((k, v)) if k.borrow() == key => return Some(v),
                Some(_) => i = (i + 1) & mask,
            }
        }
    }

    pub fn get_mut<Q: Eq + Hash>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: core::borrow::Borrow<Q>,
    {
        let mask = if self.buckets.is_empty() {
            return None;
        } else {
            self.buckets.len() - 1
        };
        let mut i = hash_of(key) & mask;
        loop {
            match &self.buckets[i] {
                None => return None,
                Some((k, _)) if k.borrow() == key => break,
                Some(_) => i = (i + 1) & mask,
            }
        }
        Some(&mut self.buckets[i].as_mut().unwrap().1)
    }

    pub fn remove<Q: Eq + Hash>(&mut self, key: &Q) -> Option<V>
    where
        K: core::borrow::Borrow<Q>,
    {
        if self.buckets.is_empty() {
            return None;
        }
        let mask = self.buckets.len() - 1;
        let mut i = hash_of(key) & mask;
        loop {
            match &self.buckets[i] {
                None => return None,
                Some((k, _)) if k.borrow() == key => break,
                Some(_) => i = (i + 1) & mask,
            }
        }
        let entry = self.buckets[i].take();
        self.len -= 1;
        // Backward-shift the following probe run back into the hole.
        let mut hole = i;
        let mut j = (i + 1) & mask;
        while let Some((k, v)) = self.buckets[j].take() {
            let ideal = hash_of(&k) & mask;
            // Distance check: re-place `k` only if the hole shortens its run.
            let wrapped = |x: usize, y: usize| (y.wrapping_sub(x)) & mask;
            if wrapped(hole, j) >= wrapped(ideal, j) {
                self.buckets[hole] = Some((k, v));
                hole = j;
            } else {
                self.buckets[j] = Some((k, v));
            }
            j = (j + 1) & mask;
        }
        entry.map(|(_, v)| v)
    }
}
