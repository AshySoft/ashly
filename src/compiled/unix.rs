#[cfg(target_os = "macos")]
use std::ffi::c_void;
use std::io;
use std::ptr::{self, NonNull};

use rustix::mm::{MapFlags, ProtFlags, mmap_anonymous};
#[cfg(not(target_os = "macos"))]
use rustix::mm::{MprotectFlags, mprotect};
pub(super) use rustix::param::page_size;

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn sys_icache_invalidate(start: *mut c_void, size: usize);
}

pub(super) fn reserve(size: usize) -> io::Result<NonNull<u8>> {
    #[cfg(not(any(target_os = "macos", target_os = "netbsd")))]
    let (protection, flags) = (ProtFlags::empty(), MapFlags::PRIVATE);
    #[cfg(target_os = "netbsd")]
    let (protection, flags) = {
        let reserved = unsafe { libc::PROT_MPROTECT(libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC) };
        (ProtFlags::from_bits_retain(reserved.cast_unsigned()), MapFlags::PRIVATE)
    };
    #[cfg(target_os = "macos")]
    let (protection, flags) = (
        ProtFlags::READ | ProtFlags::WRITE | ProtFlags::EXEC,
        MapFlags::PRIVATE | MapFlags::from_bits_retain(libc::MAP_JIT.cast_unsigned()),
    );
    let at = unsafe { mmap_anonymous(ptr::null_mut(), size, protection, flags) }?;
    Ok(NonNull::new(at.cast()).expect("a mapping is never at address zero"))
}

#[cfg(not(target_os = "macos"))]
pub(super) unsafe fn writable(at: NonNull<u8>, size: usize) -> io::Result<()> {
    Ok(unsafe { mprotect(at.as_ptr().cast(), size, MprotectFlags::READ | MprotectFlags::WRITE) }?)
}

#[cfg(not(target_os = "macos"))]
pub(super) unsafe fn executable(at: NonNull<u8>, size: usize) -> io::Result<()> {
    Ok(unsafe { mprotect(at.as_ptr().cast(), size, MprotectFlags::READ | MprotectFlags::EXEC) }?)
}

#[cfg(target_os = "macos")]
#[expect(clippy::unnecessary_wraps, reason = "macOS refuses at its mapping, where the other systems refuse here")]
pub(super) unsafe fn writable(_: NonNull<u8>, _: usize) -> io::Result<()> {
    unsafe { libc::pthread_jit_write_protect_np(0) };
    Ok(())
}

#[cfg(target_os = "macos")]
#[expect(clippy::unnecessary_wraps, reason = "macOS refuses at its mapping, where the other systems refuse here")]
pub(super) unsafe fn executable(at: NonNull<u8>, size: usize) -> io::Result<()> {
    unsafe {
        libc::pthread_jit_write_protect_np(1);
        sys_icache_invalidate(at.as_ptr().cast(), size);
    }
    Ok(())
}
