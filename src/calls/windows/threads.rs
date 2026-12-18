use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::atomic::AtomicU32;
use std::time::Duration;

use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Threading::{
    CreateThread, INFINITE, STACK_SIZE_PARAM_IS_A_RESERVATION, WaitForSingleObject, WaitOnAddress, WakeByAddressAll,
};

use super::{Handle, failed, last_code, milliseconds};

pub(in crate::calls) struct Thread(Handle);

impl Thread {
    pub(in crate::calls) fn start(stack: usize, work: Box<dyn FnOnce() + Send>) -> io::Result<Self> {
        let (given, reserved) = (Box::into_raw(Box::new(work)), STACK_SIZE_PARAM_IS_A_RESERVATION);
        let made =
            unsafe { CreateThread(ptr::null(), stack, Some(run), given.cast::<c_void>(), reserved, ptr::null_mut()) };
        if made.is_null() {
            let refused = failed(last_code());
            drop(unsafe { Box::from_raw(given) });
            return Err(refused);
        }
        Ok(Self(Handle(made)))
    }

    pub(in crate::calls) fn ended(&self, within: Duration) -> bool {
        unsafe { WaitForSingleObject(self.0.0, milliseconds(within)) == WAIT_OBJECT_0 }
    }
}

unsafe extern "system" fn run(given: *mut c_void) -> u32 {
    let work = unsafe { Box::from_raw(given.cast::<Box<dyn FnOnce() + Send>>()) };
    work();
    0
}

pub(in crate::calls) fn wait(address: &AtomicU32, seen: u32, within: Option<Duration>) {
    let within = within.map_or(INFINITE, milliseconds);
    unsafe { WaitOnAddress(address.as_ptr().cast(), (&raw const seen).cast(), size_of::<u32>(), within) };
}

pub(in crate::calls) fn wake(address: &AtomicU32) {
    unsafe { WakeByAddressAll(ptr::from_ref(address).cast()) };
}
