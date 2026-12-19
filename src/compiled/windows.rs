use std::ffi::c_void;
use std::io;
use std::ptr::{self, NonNull};

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_NOACCESS, PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualAlloc,
    VirtualProtect,
};
use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::calls::done;

pub(super) fn page_size() -> usize {
    let mut system = SYSTEM_INFO::default();
    unsafe { GetSystemInfo(&raw mut system) };
    system.dwPageSize as usize
}

pub(super) fn reserve(size: usize) -> io::Result<NonNull<u8>> {
    allocated(unsafe { VirtualAlloc(ptr::null(), size, MEM_RESERVE, PAGE_NOACCESS) })
}

pub(super) unsafe fn writable(at: NonNull<u8>, size: usize) -> io::Result<()> {
    allocated(unsafe { VirtualAlloc(at.as_ptr().cast(), size, MEM_COMMIT, PAGE_READWRITE) })?;
    unsafe { protect(at, size, PAGE_READWRITE) }
}

pub(super) unsafe fn executable(at: NonNull<u8>, size: usize) -> io::Result<()> {
    unsafe { protect(at, size, PAGE_EXECUTE_READ) }?;
    done(unsafe { FlushInstructionCache(GetCurrentProcess(), at.as_ptr().cast(), size) })
}

unsafe fn protect(at: NonNull<u8>, size: usize, protection: PAGE_PROTECTION_FLAGS) -> io::Result<()> {
    let mut was = 0;
    done(unsafe { VirtualProtect(at.as_ptr().cast(), size, protection, &raw mut was) })
}

fn allocated(at: *mut c_void) -> io::Result<NonNull<u8>> {
    NonNull::new(at.cast()).ok_or_else(io::Error::last_os_error)
}
