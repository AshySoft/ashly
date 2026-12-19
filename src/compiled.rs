#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::io;
use std::ops::Range;
use std::ptr::NonNull;

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;

use crate::calls::Lock;

const RESERVED: usize = 1 << 30;

static REGION: Lock<Option<Region>> = Lock::new(None);

struct Region {
    base: NonNull<u8>,
    free: Vec<Range<usize>>,
}

unsafe impl Send for Region {}

pub(crate) struct Placed {
    at: NonNull<u8>,
    size: usize,
}

impl Placed {
    pub(crate) fn new(code: &[u8]) -> io::Result<Self> {
        let size = code.len().max(1).next_multiple_of(system::page_size());
        let placed = Self { at: taken(size)?, size };
        unsafe {
            system::writable(placed.at, size)?;
            placed.at.copy_from_nonoverlapping(NonNull::from(code).cast(), code.len());
            system::executable(placed.at, size)?;
        }
        Ok(placed)
    }

    pub(crate) fn entry(&self) -> *const u8 {
        self.at.as_ptr()
    }
}

impl Drop for Placed {
    fn drop(&mut self) {
        let mut region = REGION.lock();
        let region = region.as_mut().expect("the region of placed code stays to the end");
        let start = self.at.addr().get() - region.base.addr().get();
        let at = region.free.partition_point(|free| free.start < start);
        region.free.insert(at, start..start + self.size);
        region.free.dedup_by(|later, earlier| {
            let joined = earlier.end == later.start;
            if joined {
                earlier.end = later.end;
            }
            joined
        });
    }
}

#[expect(clippy::single_range_in_vec_init, reason = "the region starts as one free run of pages")]
fn taken(size: usize) -> io::Result<NonNull<u8>> {
    let mut region = REGION.lock();
    let region = match &mut *region {
        Some(region) => region,
        empty => empty.insert(Region { base: system::reserve(RESERVED)?, free: vec![0..RESERVED] }),
    };
    let free = region.free.iter_mut().find(|free| free.len() >= size).ok_or(io::ErrorKind::OutOfMemory)?;
    let start = free.start;
    free.start += size;
    region.free.retain(|free| !free.is_empty());
    Ok(unsafe { region.base.add(start) })
}

#[cfg(test)]
mod tests {
    use std::{io, slice};

    use super::{Placed, REGION, RESERVED, system, taken};
    use crate::tests::{alone, passed};

    const FORTY_TWO: [u8; 10] = [0xf3, 0x0f, 0x1e, 0xfa, 0xb8, 0x2a, 0x00, 0x00, 0x00, 0xc3];

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    fn refused() -> Option<i32> {
        Placed::new(&FORTY_TWO).err().and_then(|refused| refused.raw_os_error())
    }

    #[test]
    fn placed_code_holds_its_bytes_and_runs_through_a_function_pointer_on_x86_64() {
        let placed = Placed::new(&FORTY_TWO).unwrap();
        assert_eq!(unsafe { slice::from_raw_parts(placed.entry(), FORTY_TWO.len()) }, FORTY_TWO);
        #[cfg(target_arch = "x86_64")]
        {
            let run: extern "C" fn() -> i32 = unsafe { std::mem::transmute(placed.entry()) };
            assert_eq!(run(), 42);
        }
    }

    #[test]
    #[expect(clippy::single_range_in_vec_init, reason = "the region ends as one free run of pages")]
    fn each_placed_code_takes_whole_pages_of_its_own_which_go_back_to_the_region_as_it_drops() {
        if let Some(mut child) = alone(
            "compiled::tests::each_placed_code_takes_whole_pages_of_its_own_which_go_back_to_the_region_as_it_drops",
        ) {
            return passed(&child.output().unwrap());
        }
        let page = system::page_size();
        let placed = [&FORTY_TWO[..], &vec![0xc3; page + 1][..], &FORTY_TWO[..]].map(|code| Placed::new(code).unwrap());
        let [first, long, last] = placed.each_ref().map(|placed| placed.entry().addr());
        assert_eq!([long - first, last - long], [page, 2 * page]);
        let [freed, long, last] = placed;
        drop(freed);
        assert_eq!(Placed::new(&FORTY_TWO).unwrap().entry().addr(), first);
        drop((long, last));
        assert_eq!(REGION.lock().as_ref().unwrap().free, [0..RESERVED]);
    }

    #[test]
    fn code_the_region_has_no_room_for_is_refused_as_out_of_memory() {
        assert_eq!(taken(RESERVED + 1).unwrap_err().kind(), io::ErrorKind::OutOfMemory);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_process_that_denies_itself_memory_made_executable_has_placing_code_refused_with_the_systems_reason() {
        if let Some(mut child) = alone(
            "compiled::tests::a_process_that_denies_itself_memory_made_executable_has_placing_code_refused_with_the_systems_reason",
        ) {
            return passed(&child.output().unwrap());
        }
        let (refusing, none) = (libc::c_ulong::from(libc::PR_MDWE_REFUSE_EXEC_GAIN), libc::c_ulong::MIN);
        let denied = unsafe { libc::prctl(libc::PR_SET_MDWE, refusing, none, none, none) };
        assert_eq!(denied, 0, "{}", io::Error::last_os_error());
        assert_eq!(refused(), Some(libc::EACCES));
    }

    #[cfg(windows)]
    #[test]
    fn a_process_that_prohibits_dynamic_code_has_placing_code_refused_with_the_systems_reason() {
        use windows_sys::Win32::Foundation::ERROR_DYNAMIC_CODE_BLOCKED;
        use windows_sys::Win32::System::SystemServices::{
            PROCESS_MITIGATION_DYNAMIC_CODE_POLICY, PROCESS_MITIGATION_DYNAMIC_CODE_POLICY_0,
        };
        use windows_sys::Win32::System::Threading::{ProcessDynamicCodePolicy, SetProcessMitigationPolicy};

        if let Some(mut child) = alone(
            "compiled::tests::a_process_that_prohibits_dynamic_code_has_placing_code_refused_with_the_systems_reason",
        ) {
            return passed(&child.output().unwrap());
        }
        let prohibited =
            PROCESS_MITIGATION_DYNAMIC_CODE_POLICY { Anonymous: PROCESS_MITIGATION_DYNAMIC_CODE_POLICY_0 { Flags: 1 } };
        let size = size_of_val(&prohibited);
        let set = unsafe { SetProcessMitigationPolicy(ProcessDynamicCodePolicy, (&raw const prohibited).cast(), size) };
        assert_ne!(set, 0, "{}", io::Error::last_os_error());
        assert_eq!(refused(), i32::try_from(ERROR_DYNAMIC_CODE_BLOCKED).ok());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_hardened_runtime_with_sip_on_refuses_map_jit_to_a_program_without_its_entitlement_with_the_systems_reason() {
        use std::fs;
        use std::io::Write;
        use std::path::Path;
        use std::process::Command;

        let Some(child) = alone(
            "compiled::tests::the_hardened_runtime_with_sip_on_refuses_map_jit_to_a_program_without_its_entitlement_with_the_systems_reason",
        ) else {
            return assert!(refused().is_some());
        };
        let copy = Path::new("target/tests/compiled/hardened");
        fs::create_dir_all(copy.parent().unwrap()).unwrap();
        fs::copy(child.get_program(), copy).unwrap();
        let mut signing = Command::new("codesign");
        let signed = signing.args(["--force", "--sign", "-", "--options", "runtime"]).arg(copy).output().unwrap();
        assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
        let protection = Command::new("csrutil").arg("status").output().ok().filter(|ran| ran.status.success());
        let protection = protection.map(|ran| String::from_utf8_lossy(&ran.stdout).trim().to_owned());
        if let Some(off) = protection.filter(|status| status == "System Integrity Protection status: disabled.") {
            let shown = Command::new("codesign").arg("-dv").arg(copy).output().unwrap();
            let shown = String::from_utf8_lossy(&shown.stderr);
            let skipped = "MAP_JIT's refusal is not checked where SIP is off";
            writeln!(io::stderr(), "{skipped}: {off}\n{shown}").unwrap();
            return;
        }
        let mut hardened = Command::new(copy);
        hardened.args(child.get_args()).envs(child.get_envs().filter_map(|(name, value)| Some((name, value?))));
        passed(&hardened.output().unwrap());
    }
}
