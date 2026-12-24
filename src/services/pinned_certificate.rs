//! Trust exactly one TLS certificate, by its SHA-256 fingerprint.
//!
//! A NAS usually ships with a self-signed certificate, which no certificate authority vouches for.
//! Pinning it keeps the connection safe: the server still has to prove it holds the certificate's
//! private key, only the chain, the name and the expiry date are replaced by the fingerprint.
use std::sync::{Arc, Mutex, PoisonError};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme, version};
use sha2::{Digest, Sha256};

/// 64 lowercase hex digits from any usual way to write a fingerprint (`AA:BB:…`, spaces, plain hex).
pub fn normalize(fingerprint: &str) -> Option<String> {
    let digits: String = fingerprint
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    (digits.len() == 64 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then_some(digits)
}

/// `AA:BB:…`, the way browsers and NAS control panels show it.
pub fn display(digest: &[u8]) -> String {
    let pairs: Vec<String> = digest.iter().map(|byte| format!("{byte:02X}")).collect();
    pairs.join(":")
}

/// TLS settings that accept only the certificate with this fingerprint (as `normalize` returns it).
pub fn client_config(fingerprint: &str, tls_version: Option<&str>) -> ClientConfig {
    config(Verifier::new(Some(fingerprint.to_string())), tls_version)
}

/// Remembers the certificate the server shows and always refuses it, so nothing is ever sent.
pub fn capturing_config(tls_version: Option<&str>) -> (ClientConfig, Seen) {
    let verifier = Verifier::new(None);
    let seen = verifier.seen.clone();
    (config(verifier, tls_version), seen)
}

#[derive(Debug, Clone, Default)]
pub struct Seen(Arc<Mutex<Option<String>>>);

impl Seen {
    /// Fingerprint of the certificate the server showed, for display.
    pub fn fingerprint(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

fn config(verifier: Verifier, tls_version: Option<&str>) -> ClientConfig {
    let versions = match tls_version {
        Some("1.2") => vec![&version::TLS12],
        Some("1.3") => vec![&version::TLS13],
        _ => vec![&version::TLS13, &version::TLS12],
    };
    ClientConfig::builder_with_provider(verifier.provider.clone())
        .with_protocol_versions(&versions)
        .expect("aws-lc-rs supports TLS 1.2 and 1.3")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth()
}

#[derive(Debug)]
struct Verifier {
    /// `None` refuses every certificate.
    trusted: Option<String>,
    seen: Seen,
    provider: Arc<CryptoProvider>,
}

impl Verifier {
    fn new(trusted: Option<String>) -> Self {
        Self {
            trusted,
            seen: Seen::default(),
            provider: Arc::new(aws_lc_rs::default_provider()),
        }
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let digest = Sha256::digest(end_entity.as_ref());
        *self.seen.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(display(&digest));
        if self.trusted.as_deref() == Some(hex::encode(digest).as_str()) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(CertificateError::ApplicationVerificationFailure.into())
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}
