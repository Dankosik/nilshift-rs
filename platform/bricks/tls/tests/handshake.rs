use std::{io, sync::Arc, time::Duration};

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use rustls::{
    AlertDescription, CertificateError, ClientConfig, Error, ProtocolVersion, RootCertStore,
    ServerConfig, SupportedProtocolVersion,
    crypto::aws_lc_rs,
    version::{TLS12, TLS13},
};
use tls::server_config;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

const HOST: &str = "service.test";
const RESPONSE: &[u8] = b"HTTP/1.1 204 No Content\r\n\r\n";

fn ca(name: &str) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, name);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params
}

fn root(name: &str) -> CertifiedIssuer<'static, KeyPair> {
    CertifiedIssuer::self_signed(ca(name), KeyPair::generate().unwrap()).unwrap()
}

fn server(root: &CertifiedIssuer<'_, KeyPair>) -> ServerConfig {
    let issuer =
        CertifiedIssuer::signed_by(ca("issuer"), KeyPair::generate().unwrap(), root).unwrap();
    let mut params = CertificateParams::new(vec![HOST.into()]).unwrap();
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let key = KeyPair::generate().unwrap();
    let cert = params.signed_by(&key, &issuer).unwrap();
    let chain = cert.pem() + &issuer.pem();
    server_config(chain.as_bytes(), key.serialize_pem().as_bytes()).unwrap()
}

async fn exchange<T>(
    config: ServerConfig,
    client: impl AsyncFnOnce(TcpStream) -> T,
) -> (io::Result<()>, T) {
    timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let serve = async {
            let (socket, _) = listener.accept().await.unwrap();
            let mut stream = TlsAcceptor::from(Arc::new(config)).accept(socket).await?;
            stream.write_all(RESPONSE).await?;
            stream.shutdown().await
        };
        let connect = async { client(TcpStream::connect(address).await.unwrap()).await };
        tokio::join!(serve, connect)
    })
    .await
    .expect("loopback exchange timed out")
}

fn client(
    trusted: &CertifiedIssuer<'_, KeyPair>,
    version: &'static SupportedProtocolVersion,
) -> ClientConfig {
    let mut roots = RootCertStore::empty();
    roots.add(trusted.der().clone()).unwrap();
    let mut client = ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into())
        .with_protocol_versions(&[version])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    client.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    client
}

async fn verify(server: ServerConfig, client: ClientConfig, name: &'static str) -> io::Result<()> {
    let connector = TlsConnector::from(Arc::new(client));
    let (sent, received) = exchange(server, async |socket| {
        let mut stream = connector.connect(name.try_into().unwrap(), socket).await?;
        let (_, connection) = stream.get_ref();
        assert_eq!(
            connection.protocol_version(),
            Some(ProtocolVersion::TLSv1_3)
        );
        assert_eq!(connection.alpn_protocol(), Some(b"http/1.1".as_slice()));
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).await?;
        assert_eq!(reply, RESPONSE);
        io::Result::Ok(())
    })
    .await;
    assert_eq!(sent.is_ok(), received.is_ok());
    received
}

#[tokio::test]
async fn http11_over_tls13_requires_a_trusted_chain_and_matching_name() {
    let trusted = root("trusted");
    let identity = server(&trusted);
    let trusted_client = client(&trusted, &TLS13);
    verify(identity.clone(), trusted_client.clone(), HOST)
        .await
        .unwrap();
    let wrong_name = verify(identity.clone(), trusted_client, "wrong.test")
        .await
        .unwrap_err();
    std::assert_matches!(
        wrong_name.downcast::<Error>().unwrap(),
        Error::InvalidCertificate(
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. }
        )
    );
    let untrusted = verify(identity, client(&root("other"), &TLS13), HOST)
        .await
        .unwrap_err();
    assert_eq!(
        untrusted.downcast::<Error>().unwrap(),
        Error::InvalidCertificate(CertificateError::UnknownIssuer)
    );
}

#[tokio::test]
async fn tls12_cannot_negotiate_a_connection() {
    let trusted = root("trusted");
    let error = verify(server(&trusted), client(&trusted, &TLS12), HOST)
        .await
        .unwrap_err();
    assert_eq!(
        error.downcast::<Error>().unwrap(),
        Error::AlertReceived(AlertDescription::ProtocolVersion)
    );
}

#[tokio::test]
async fn http2_only_client_cannot_negotiate_a_connection() {
    let trusted = root("trusted");
    let mut h2 = client(&trusted, &TLS13);
    h2.alpn_protocols = vec![b"h2".to_vec()];
    let error = verify(server(&trusted), h2, HOST).await.unwrap_err();
    assert_eq!(
        error.downcast::<Error>().unwrap(),
        Error::AlertReceived(AlertDescription::NoApplicationProtocol)
    );
}

#[tokio::test]
async fn plaintext_does_not_receive_an_http_response() {
    let (sent, reply) = exchange(server(&root("trusted")), async |mut socket| {
        socket
            .write_all(b"GET / HTTP/1.1\r\nHost: service.test\r\n\r\n")
            .await
            .unwrap();
        let mut reply = Vec::new();
        socket.read_to_end(&mut reply).await.unwrap();
        reply
    })
    .await;
    assert!(sent.is_err());
    assert!(!reply.starts_with(b"HTTP/"));
}
