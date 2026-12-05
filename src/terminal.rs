use std::io::{self, IsTerminal};

use ashly::{StandardStream, Terminal};

pub(crate) fn answer(stream: StandardStream) -> Option<Terminal> {
    let (terminal, width) = match stream {
        StandardStream::Input => (io::stdin().is_terminal(), None),
        StandardStream::Output => (io::stdout().is_terminal(), system::width(&io::stdout())),
        StandardStream::Error => (io::stderr().is_terminal(), system::width(&io::stderr())),
    };
    terminal.then_some(Terminal { width })
}

#[cfg(unix)]
mod system {
    use std::ffi::{c_int, c_ulong};
    use std::os::fd::AsRawFd;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    const TIOCGWINSZ: c_ulong = 0x5413;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const TIOCGWINSZ: c_ulong = 0x4008_7468;
    const COLUMNS: usize = 1;

    unsafe extern "C" {
        fn ioctl(descriptor: c_int, request: c_ulong, ...) -> c_int;
    }

    pub(super) fn width(stream: &impl AsRawFd) -> Option<usize> {
        let mut size = [0_u16; 4];
        let asked = unsafe { ioctl(stream.as_raw_fd(), TIOCGWINSZ, &raw mut size) };
        (asked == 0).then(|| usize::from(size[COLUMNS]))
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    const LEFT: usize = 5;
    const RIGHT: usize = 7;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleScreenBufferInfo(console: *mut c_void, info: *mut [i16; 11]) -> i32;
    }

    pub(super) fn width(stream: &impl AsRawHandle) -> Option<usize> {
        let mut info = [0_i16; 11];
        let asked = unsafe { GetConsoleScreenBufferInfo(stream.as_raw_handle(), &raw mut info) };
        let columns = i32::from(info[RIGHT]) - i32::from(info[LEFT]) + 1;
        if asked == 0 { None } else { usize::try_from(columns).ok() }
    }
}
