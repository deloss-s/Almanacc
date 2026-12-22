//! Connections to mail servers and the check of their certificates.

use std::{
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use almanacc_core::{Error, Result, model::Server};
use rustls::{
    ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, aws_lc_rs::default_provider},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    time::timeout,
};
use tokio_io_timeout::TimeoutStream;
use tokio_rustls::TlsConnector;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a server may stay silent in the middle of an answer.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);

pub trait Transport: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug> Transport for T {}

pub type Stream = Pin<Box<TimeoutStream<Box<dyn Transport>>>>;

pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(default_provider())
}

/// How a certificate is named when the user is asked to trust it.
pub fn fingerprint(certificate: &[u8]) -> String {
    aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, certificate)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

pub async fn connect(server: &Server) -> Result<TcpStream> {
    let offline = || Error::Offline(server.host.clone());
    let stream = timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((server.host.as_str(), server.port)),
    )
    .await
    .map_err(|_| offline())?
    .map_err(|_| offline())?;
    stream.set_nodelay(true).map_err(|_| offline())?;
    Ok(stream)
}

pub fn with_timeout(stream: Box<dyn Transport>) -> Stream {
    let mut stream = TimeoutStream::new(stream);
    stream.set_read_timeout(Some(ANSWER_TIMEOUT));
    stream.set_write_timeout(Some(ANSWER_TIMEOUT));
    Box::pin(stream)
}

pub async fn encrypt(
    server: &Server,
    stream: impl Transport + 'static,
) -> Result<Box<dyn Transport>> {
    let failed = |reason: &str| Error::Provider(format!("no secure connection: {reason}"));
    let name = ServerName::try_from(server.host.clone())
        .map_err(|_| failed("the server name is not valid"))?;
    let (config, verifier) =
        client_config(server.certificate.clone()).map_err(|error| failed(&error.to_string()))?;
    let connector = TlsConnector::from(Arc::new(config));
    match timeout(CONNECT_TIMEOUT, connector.connect(name, stream)).await {
        Ok(Ok(stream)) => Ok(Box::new(stream)),
        Err(_) => Err(Error::Offline(server.host.clone())),
        Ok(Err(error)) => Err(match verifier.refused() {
            Some(fingerprint) => Error::Certificate {
                host: format!("{}:{}", server.host, server.port),
                fingerprint,
            },
            None if error.kind() == std::io::ErrorKind::InvalidData => failed(&error.to_string()),
            None => Error::Offline(server.host.clone()),
        }),
    }
}

/// Settings that accept certificates as usual, and the one that the user trusts.
pub fn client_config(
    trusted: Option<String>,
) -> std::result::Result<(ClientConfig, Arc<Verifier>), rustls::Error> {
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let usual = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider())
        .build()
        .map_err(|error| rustls::Error::General(error.to_string()))?;
    let verifier = Arc::new(Verifier {
        usual,
        trusted,
        refused: Mutex::default(),
    });
    let config = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::clone(&verifier) as _)
        .with_no_client_auth();
    Ok((config, verifier))
}

/// Checks certificates as usual, except that the user can trust exactly one other certificate.
#[derive(Debug)]
pub struct Verifier {
    usual: Arc<WebPkiServerVerifier>,
    trusted: Option<String>,
    /// Fingerprint of a certificate that did not pass.
    refused: Mutex<Option<String>>,
}

impl Verifier {
    /// The fingerprint of the last certificate that did not pass.
    pub fn refused(&self) -> Option<String> {
        self.refused.lock().ok()?.take()
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        self.usual
            .verify_server_cert(certificate, intermediates, name, ocsp, now)
            .or_else(|error| {
                let fingerprint = fingerprint(certificate);
                if self.trusted.as_ref() == Some(&fingerprint) {
                    return Ok(ServerCertVerified::assertion());
                }
                if let Ok(mut refused) = self.refused.lock() {
                    *refused = Some(fingerprint);
                }
                Err(error)
            })
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.usual
            .verify_tls12_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.usual
            .verify_tls13_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.usual.supported_verify_schemes()
    }
}
