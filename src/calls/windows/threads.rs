use std::ptr;
use std::sync::atomic::AtomicU32;
use std::time::Duration;

use windows_sys::Win32::System::Threading::{INFINITE, WaitOnAddress, WakeByAddressAll};

use super::milliseconds;

pub(in crate::calls) fn wait(address: &AtomicU32, seen: u32, within: Option<Duration>) {
    let within = within.map_or(INFINITE, milliseconds);
    unsafe { WaitOnAddress(address.as_ptr().cast(), (&raw const seen).cast(), size_of::<u32>(), within) };
}

pub(in crate::calls) fn wake(address: &AtomicU32) {
    unsafe { WakeByAddressAll(ptr::from_ref(address).cast()) };
}
