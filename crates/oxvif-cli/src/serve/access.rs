//! Who can reach the service, and under which names.

use std::{fs, net::IpAddr, net::SocketAddr, path::Path, sync::Arc};

use axum::http::uri::Authority;
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        crypto::aws_lc_rs,
        pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    },
};

use crate::AppError;

/// Who encrypts the connections of clients. Without encryption, the service token
/// can be read by everyone on the way.
#[derive(Clone, Default)]
pub enum Encryption {
    /// Nobody, so the service listens on loopback only.
    #[default]
    None,
    /// The service.
    Certificate(Certificate),
    /// A reverse proxy in front of the service. This cannot be checked; it is the
    /// operator's statement.
    Proxy,
}

/// A certificate chain with its private key, ready for use.
#[derive(Clone)]
pub struct Certificate(Arc<ServerConfig>);

impl Certificate {
    /// Read two PEM files. Messages never repeat their content.
    pub fn load(chain: &Path, key: &Path) -> Result<Self, AppError> {
        let read = |what: &str, path: &Path| {
            fs::read(path).map_err(|error| {
                AppError::invalid_argument(format!("Cannot read the TLS {what} file: {error}"))
            })
        };
        let invalid = |message: &str| AppError::invalid_argument(message.to_owned());
        let chain: Vec<_> = CertificateDer::pem_slice_iter(&read("certificate", chain)?)
            .collect::<Result<_, _>>()
            .ok()
            .filter(|chain: &Vec<_>| !chain.is_empty())
            .ok_or_else(|| invalid("The TLS certificate file holds no PEM certificate."))?;
        let key = PrivateKeyDer::from_pem_slice(&read("key", key)?)
            .map_err(|_| invalid("The TLS key file holds no unencrypted PEM private key."))?;
        let mut config = ServerConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_safe_default_protocol_versions()
            .map_err(|error| AppError::internal(format!("TLS is not available: {error}")))?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(|_| invalid("The TLS certificate and key cannot be used together."))?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Self(Arc::new(config)))
    }

    pub(super) fn acceptor(&self) -> TlsAcceptor {
        self.0.clone().into()
    }
}

/// Names that clients may use for the service.
#[derive(Debug)]
pub(super) struct Names(Vec<String>);

impl Names {
    /// Check that a service reachable from other machines is encrypted, and that the
    /// operator has named it.
    pub(super) fn admit(
        listen: SocketAddr,
        encryption: &Encryption,
        names: &[String],
    ) -> Result<Self, AppError> {
        if !listen.ip().is_loopback() {
            if matches!(encryption, Encryption::None) {
                return Err(AppError::invalid_argument(format!(
                    "Other machines can reach {listen}, where the service token would be readable on the network. Use --tls-cert and --tls-key, or --behind-tls-proxy if a reverse proxy encrypts the connections.",
                )));
            }
            if names.is_empty() {
                return Err(AppError::invalid_argument(
                    "Name the host that clients use with --allow-host, for example cameras.example.com.",
                ));
            }
        }
        names
            .iter()
            .map(|name| host_name(name))
            .collect::<Option<_>>()
            .map(Self)
            .ok_or_else(|| {
                AppError::invalid_argument(
                    "--allow-host takes a host name or IP address without scheme or port.",
                )
            })
    }

    pub(super) fn first(&self) -> Option<&str> {
        self.0.first().map(String::as_str)
    }

    /// A web page can make a browser reach a loopback port under a domain name
    /// of its own, so only names of this machine and the ones given are accepted.
    pub(super) fn contain(&self, host: &str) -> bool {
        let host = host.trim_matches(['[', ']']);
        host.eq_ignore_ascii_case("localhost")
            || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
            || self
                .0
                .iter()
                .any(|name| host.eq_ignore_ascii_case(name.trim_matches(['[', ']'])))
    }
}

/// The name as it appears in a URL.
fn host_name(name: &str) -> Option<String> {
    if name
        .trim_matches(['[', ']'])
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_ipv6())
    {
        return Some(format!("[{}]", name.trim_matches(['[', ']'])));
    }
    Authority::try_from(name)
        .ok()
        .filter(|authority| !name.is_empty() && authority.host() == name)
        .map(|_| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_address_needs_encryption_and_a_name() {
        let admit = |listen: &str, encryption: &Encryption, names: &[&str]| {
            let names: Vec<_> = names.iter().map(|&name| name.to_owned()).collect();
            Names::admit(listen.parse().unwrap(), encryption, &names)
                .map(|names| names.0)
                .map_err(|error| error.message)
        };
        let (none, proxy) = (Encryption::None, Encryption::Proxy);
        for remote in ["0.0.0.0:0", "192.0.2.7:8787", "[::]:8787"] {
            let error = admit(remote, &none, &["cameras.example"]).unwrap_err();
            assert!(error.contains("--tls-cert"), "{error}");
            let error = admit(remote, &proxy, &[]).unwrap_err();
            assert!(error.contains("--allow-host"), "{error}");
            let names = admit(remote, &proxy, &["cameras.example"]);
            assert_eq!(names.unwrap(), ["cameras.example"]);
        }
        for local in ["127.0.0.1:0", "127.9.9.9:1", "[::1]:0"] {
            assert_eq!(admit(local, &none, &[]).unwrap(), [""; 0]);
        }
        let named = admit("127.0.0.1:0", &none, &["192.0.2.7", "2001:db8::7", "[::7]"]);
        assert_eq!(named.unwrap(), ["192.0.2.7", "[2001:db8::7]", "[::7]"]);
        for wrong in [
            "",
            "https://a.example",
            "a.example:8787",
            "a.example/",
            "u@a.example",
        ] {
            let error = admit("127.0.0.1:0", &none, &[wrong]).unwrap_err();
            assert!(error.contains("without scheme or port"), "{wrong}: {error}");
        }
    }

    #[test]
    fn only_the_given_names_and_loopback_are_accepted() {
        let names = Names(vec!["cameras.example".into(), "[2001:db8::7]".into()]);
        for host in [
            "CAMERAS.example",
            "[2001:db8::7]",
            "localhost",
            "127.0.0.1",
            "[::1]",
        ] {
            assert!(names.contain(host), "{host}");
        }
        for host in [
            "",
            "example",
            "a.cameras.example",
            "192.0.2.7",
            "[2001:db8::8]",
        ] {
            assert!(!names.contain(host), "{host}");
        }
    }
}
