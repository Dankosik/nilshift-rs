# TLS server identity

Before binding a listener, read the certificate chain and private key separately with bounded reads. Use a limit of 64 KiB per PEM file. Treat any read or identity error as a startup failure. Never retry as plaintext.

`tls::server_config(chain_pem, key_pem)` borrows both byte slices and returns an owned `rustls::ServerConfig`. Drop the source buffers after the call. Keep the configuration with the transport and keep all three values out of logs. The configuration uses AWS-LC, accepts TLS 1.3, advertises only HTTP/1.1 and does not request client certificates. The transport owns the listener and handshake deadlines.

## What startup checks

Supply the leaf first, followed by any intermediate certificates. Rustls PEM decoding and X.509 parsing must yield certificates and a single supported, unencrypted private key matching the leaf. The leaf must be valid at startup according to the host clock, must not be a CA and must include a DNS or IP subject alternative name. If key usage is present, it must permit digital signatures. If extended key usage is present, it must permit TLS server authentication.

Typed PEM decoding skips sections of other types and reads only the first matching private key. To catch extra sections, startup counts `-----BEGIN ` markers in the original UTF-8 text. The chain must have one marker per decoded certificate, and the key file must have exactly one marker.

## What a client checks

The client verifies the chain against its trust roots and checks the requested name and validity at handshake time. Local checks cannot establish client trust or a name match. Replace the files and restart to rotate the identity.

Run `cargo test --locked -p tls`. The tests generate temporary identities in memory. [Identity tests](tests/identity.rs) exercise malformed inputs, key mismatches, time and purpose. [Handshake tests](tests/handshake.rs) use a temporary root and intermediate CA with a verifying client on loopback.
