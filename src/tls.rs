use std::sync::{Arc, OnceLock};

use rustls::ClientConfig;

static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();

pub(crate) fn config() -> Arc<ClientConfig> {
    Arc::clone(CONFIG.get_or_init(|| {
        let mut roots = rustls::RootCertStore::empty();
        roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        #[cfg(test)]
        roots.add_parsable_certificates(crate::tests::net::authority());
        let builder = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()));
        let builder = builder.with_safe_default_protocol_versions().expect("aws-lc-rs offers the default versions");
        Arc::new(builder.with_root_certificates(roots).with_no_client_auth())
    }))
}

#[cfg(test)]
mod tests {
    use rustls::NamedGroup;

    use super::config;

    #[test]
    fn the_client_offers_post_quantum_key_exchange_first() {
        let groups: Vec<NamedGroup> = config().crypto_provider().kx_groups.iter().map(|group| group.name()).collect();
        assert_eq!(groups.first(), Some(&NamedGroup::X25519MLKEM768), "{groups:?}");
    }
}
