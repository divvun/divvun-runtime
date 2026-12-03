#![cfg(feature = "ffi")]

//! Bytes the C ABI returns, freed as the allocation they came from.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering::SeqCst};

use cffi::ToForeign;
use divvun_runtime::ffi::DRT_Vec_drop;

/// The system allocator, watching the one allocation [`WATCHED`] points to:
/// the size it holds, through any reallocation, and the size it is freed as.
struct Watching;

static WATCHED: AtomicPtr<u8> = AtomicPtr::new(null_mut());
static HELD: AtomicUsize = AtomicUsize::new(0);
static FREED_AS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Watching {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if WATCHED
            .compare_exchange(ptr, null_mut(), SeqCst, SeqCst)
            .is_ok()
        {
            FREED_AS.store(layout.size(), SeqCst);
        }
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let moved = unsafe { System.realloc(ptr, layout, new_size) };
        if !moved.is_null() && WATCHED.compare_exchange(ptr, moved, SeqCst, SeqCst).is_ok() {
            HELD.store(new_size, SeqCst);
        }
        moved
    }
}

#[global_allocator]
static ALLOCATOR: Watching = Watching;

// [spec:drt:req:ffi.memory.exact/test]
#[test]
fn bytes_with_spare_capacity_are_freed_as_allocated() {
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(b"abc");
    HELD.store(bytes.capacity(), SeqCst);
    WATCHED.store(bytes.as_mut_ptr(), SeqCst);

    let slice = cffi::VecMarshaler::<u8>::to_foreign(bytes).unwrap();
    assert_eq!(slice.len, 3);
    unsafe { DRT_Vec_drop(slice) };

    assert!(WATCHED.load(SeqCst).is_null(), "the bytes were not freed");
    assert_eq!(FREED_AS.load(SeqCst), HELD.load(SeqCst));
}
