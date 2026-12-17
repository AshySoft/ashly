pub(crate) use system::trusted_certificates;

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::c_void;
    use std::{ptr, slice};

    type Reference = *const c_void;

    const USER: u32 = 0;
    const ADMIN: u32 = 1;
    const SYSTEM: u32 = 2;
    const DONE: i32 = 0;
    const TRUST_ROOT: i64 = 1;
    const TRUST_AS_ROOT: i64 = 2;
    const DENY: i64 = 3;
    const INT64: isize = 4;
    const UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(value: Reference);
        fn CFEqual(left: Reference, right: Reference) -> u8;
        fn CFArrayGetCount(array: Reference) -> isize;
        fn CFArrayGetValueAtIndex(array: Reference, at: isize) -> Reference;
        fn CFDataGetLength(data: Reference) -> isize;
        fn CFDataGetBytePtr(data: Reference) -> *const u8;
        fn CFDictionaryGetValue(dictionary: Reference, key: Reference) -> Reference;
        fn CFNumberGetValue(number: Reference, kind: isize, into: *mut c_void) -> u8;
        fn CFStringCreateWithBytes(
            allocator: Reference,
            bytes: *const u8,
            length: isize,
            encoding: u32,
            external: u8,
        ) -> Reference;
    }

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecCertificateCopyData(certificate: Reference) -> Reference;
        fn SecTrustSettingsCopyCertificates(domain: u32, certificates: *mut Reference) -> i32;
        fn SecTrustSettingsCopyTrustSettings(certificate: Reference, domain: u32, settings: *mut Reference) -> i32;
    }

    struct Owned(Reference);

    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) };
        }
    }

    impl Owned {
        fn made(copy: impl FnOnce(*mut Reference) -> i32) -> Option<Self> {
            let mut made = ptr::null();
            let status = copy(&raw mut made);
            (status == DONE && !made.is_null()).then(|| Self(made))
        }

        fn text(text: &str) -> Self {
            let length = isize::try_from(text.len()).expect("a setting's name is short");
            let made = unsafe { CFStringCreateWithBytes(ptr::null(), text.as_ptr(), length, UTF8, 0) };
            assert!(!made.is_null(), "the system makes a string of a setting's name");
            Self(made)
        }

        fn items(&self) -> impl Iterator<Item = Reference> {
            let count = unsafe { CFArrayGetCount(self.0) };
            (0..count).map(|at| unsafe { CFArrayGetValueAtIndex(self.0, at) })
        }
    }

    pub(crate) fn trusted_certificates() -> Vec<Vec<u8>> {
        let mut settled: Vec<(Vec<u8>, bool)> = Vec::new();
        for domain in [USER, ADMIN, SYSTEM] {
            let listed = Owned::made(|made| unsafe { SecTrustSettingsCopyCertificates(domain, made) });
            let Some(listed) = listed else { continue };
            for certificate in listed.items() {
                let (Some(encoded), Some(trusted)) = (encoded(certificate), trusts(certificate, domain)) else {
                    continue;
                };
                if !settled.iter().any(|(known, _)| *known == encoded) {
                    settled.push((encoded, trusted));
                }
            }
        }
        settled.into_iter().filter(|(_, trusted)| *trusted).map(|(encoded, _)| encoded).collect()
    }

    fn encoded(certificate: Reference) -> Option<Vec<u8>> {
        let data = unsafe { SecCertificateCopyData(certificate) };
        if data.is_null() {
            return None;
        }
        let data = Owned(data);
        let length = usize::try_from(unsafe { CFDataGetLength(data.0) }).ok().filter(|&length| length > 0)?;
        Some(unsafe { slice::from_raw_parts(CFDataGetBytePtr(data.0), length) }.to_vec())
    }

    fn trusts(certificate: Reference, domain: u32) -> Option<bool> {
        let settings = Owned::made(|made| unsafe { SecTrustSettingsCopyTrustSettings(certificate, domain, made) })?;
        let (policy, server) = (Owned::text("kSecTrustSettingsPolicyName"), Owned::text("sslServer"));
        let result = Owned::text("kSecTrustSettingsResult");
        for setting in settings.items() {
            let named = unsafe { CFDictionaryGetValue(setting, policy.0) };
            if !named.is_null() && unsafe { CFEqual(named, server.0) } == 0 {
                continue;
            }
            let number = unsafe { CFDictionaryGetValue(setting, result.0) };
            let mut held = TRUST_ROOT;
            if !number.is_null() {
                unsafe { CFNumberGetValue(number, INT64, (&raw mut held).cast()) };
            }
            if matches!(held, TRUST_ROOT | TRUST_AS_ROOT | DENY) {
                return Some(held != DENY);
            }
        }
        Some(true)
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::CStr;
    use std::{ptr, slice};

    use windows_sys::Win32::Foundation::{CRYPT_E_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Cryptography::{
        CERT_CONTEXT, CERT_STORE_PROV_SYSTEM_W, CERT_SYSTEM_STORE_CURRENT_USER, CTL_USAGE, CertCloseStore,
        CertEnumCertificatesInStore, CertGetEnhancedKeyUsage, CertOpenStore, CertVerifyTimeValidity,
    };

    const SERVER: &CStr = c"1.3.6.1.5.5.7.3.1";

    pub(crate) fn trusted_certificates() -> Vec<Vec<u8>> {
        let name: Vec<u16> = "ROOT\0".encode_utf16().collect();
        let store = unsafe {
            CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_CURRENT_USER, name.as_ptr().cast())
        };
        if store.is_null() {
            return Vec::new();
        }
        let mut trusted = Vec::new();
        let mut certificate = ptr::null_mut();
        loop {
            certificate = unsafe { CertEnumCertificatesInStore(store, certificate) };
            if certificate.is_null() {
                break;
            }
            let held: CERT_CONTEXT = unsafe { *certificate };
            let timely = unsafe { CertVerifyTimeValidity(ptr::null(), held.pCertInfo) } == 0;
            if timely && serves(certificate) {
                trusted
                    .push(unsafe { slice::from_raw_parts(held.pbCertEncoded, held.cbCertEncoded as usize) }.to_vec());
            }
        }
        unsafe { CertCloseStore(store, 0) };
        trusted
    }

    fn serves(certificate: *const CERT_CONTEXT) -> bool {
        let mut size = 0;
        if unsafe { CertGetEnhancedKeyUsage(certificate, 0, ptr::null_mut(), &raw mut size) } == 0 {
            return false;
        }
        let mut room = vec![0_u64; (size as usize).div_ceil(size_of::<u64>())];
        let usage: *mut CTL_USAGE = room.as_mut_ptr().cast();
        if unsafe { CertGetEnhancedKeyUsage(certificate, 0, usage, &raw mut size) } == 0 {
            return false;
        }
        let last = unsafe { GetLastError() };
        let held: CTL_USAGE = unsafe { *usage };
        if held.cUsageIdentifier == 0 {
            return last == CRYPT_E_NOT_FOUND.cast_unsigned();
        }
        let uses = unsafe { slice::from_raw_parts(held.rgpszUsageIdentifier, held.cUsageIdentifier as usize) };
        uses.iter().any(|&named| unsafe { CStr::from_ptr(named.cast()) } == SERVER)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_systems_trusted_certificates_are_read() {
        assert!(!super::trusted_certificates().is_empty());
    }
}
