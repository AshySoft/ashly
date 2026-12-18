use std::alloc::{self, Layout};
use std::ptr::NonNull;

pub(super) fn take(shape: Layout) -> NonNull<u8> {
    NonNull::new(unsafe { alloc::alloc(shape) }).unwrap_or_else(|| alloc::handle_alloc_error(shape))
}

pub(super) unsafe fn give(object: NonNull<u8>, shape: Layout) {
    unsafe { alloc::dealloc(object.as_ptr(), shape) };
}
