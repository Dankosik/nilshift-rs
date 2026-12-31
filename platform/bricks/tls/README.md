# TLS identity and trust

## Server identity

Before binding a listener, read the certificate chain and private key separately with bounded reads. Use a limit of 64 KiB per PEM file. Treat any read or identity error as a startup failure. Never retry as plaintext.

`tls::server_config(chain_pem, key_pem)` borrows both byte slices and returns an owned `rustls::ServerConfig`. Drop the source buffers after the call. Keep the configuration with the transport and keep all three values out of logs. The configuration uses AWS-LC, accepts TLS 1.3, advertises only HTTP/1.1 and does not request client certificates. The transport owns the listener and handshake deadlines.

## What startup checks

Supply the leaf first, followed by any intermediate certificates. Rustls PEM decoding and X.509 parsing must yield certificates and a single supported, unencrypted private key matching the leaf. The leaf must be valid at startup according to the host clock, must not be a CA and must include a DNS or IP subject alternative name. If key usage is present, it must permit digital signatures. If extended key usage is present, it must permit TLS server authentication.

Startup checks matching boundary lines in the original UTF-8 text, then decodes each complete section separately. The chain must contain only certificates, and the key file must have exactly one section.

The same boundary scan protects client trust bundles. Rustls typed PEM readers can skip sections of another type. In `pem` 4.0.1, `parse_many` can stop at an incomplete trailing section and return the earlier ones. Checking the entire input before decoding prevents a damaged rotation from passing with only part of the supplied bundle.

## Client trust

Select the TLS brick only for processes that need it. `tls::load_roots(path, "database.ca_file")` reads an explicit PEM bundle from a [regular file](../config/README.md#files-and-diagnostics) up to 4 MiB. Every path names a file, including `system`. No machine roots are added.

Use canonical Base64 in PEM trust bundles, including OTLP CA files. Keep any required trailing `=` padding. Before upgrading, re-export certificates with missing padding to avoid an `invalid_trust` startup failure.

The loader accepts explicitly trusted certificates, including a self-signed leaf. It discards unrelated, well-formed PEM blocks. An empty set, malformed boundary, certificate header or damaged certificate fails the whole load. Like the [Go file loader](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/tlsroots/roots.go), it fixes the trusted set at startup. Rust also checks certificate validity at load time and signing usage on authorities because Rustls converts certificates to trust anchors. Keep host clocks accurate and restart before a root expires.

Pass `roots.into_store()` to Rustls for a store containing only these anchors. An anchor delegates trust to its public key. If a driver needs PEM bytes, `roots.into_pem()` emits just the validated certificates from the same load. Check the driver's own defaults before relying on exclusive trust. A driver can add built-in roots when it consumes those bytes.

`tls::ca_roots(bytes)` requires every section to be a current CA certificate. It rejects leaf certificates and unrelated sections. [OTLP](../telemetry/README.md#optional-otlp-export) uses this stricter policy and retains its separate 64 KiB input limit.

To rotate an authority, publish the old and new roots together and restart clients. Switch the server identity, then verify fresh connections for each role before removing the old root and restarting clients again. If a replacement fails validation, keep the healthy process serving and correct the bundle.

## What a client checks

The client verifies the chain against its trust roots and checks the requested name and validity at handshake time. Local checks cannot establish client trust or a name match. Replace the files and restart to rotate the identity.

Run `cargo test --locked -p tls`. The tests generate temporary identities in memory. [Identity tests](tests/identity.rs) exercise malformed inputs, key mismatches, time and purpose. [Handshake tests](tests/handshake.rs) use a temporary root and intermediate CA with a verifying client on loopback.
