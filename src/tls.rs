#[cfg(feature = "tls")]
mod primitives;
#[cfg(feature = "tls")]
mod trusted;

#[cfg(feature = "tls")]
pub(crate) use primitives::compute;

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Tls {
    Digest,
    Extract,
    Expand,
    Seal,
    Open,
    Share,
    Agree,
    Encapsulation,
    Decapsulate,
    Verify,
    Trusted,
}

impl Tls {
    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        let count = match self {
            Self::Encapsulation | Self::Trusted => 0,
            Self::Share => 1,
            Self::Digest | Self::Agree | Self::Decapsulate => 2,
            Self::Extract => 3,
            Self::Expand => 4,
            Self::Seal | Self::Open | Self::Verify => 5,
        };
        (count, Some(count))
    }
}

#[cfg(not(feature = "tls"))]
pub(crate) fn compute(
    _: Tls,
    _: &crate::value::Symbol,
    _: &[crate::value::Value],
) -> Result<crate::value::Value, crate::error::Fault> {
    unreachable!("a build without TLS starts none")
}
