# Process settings

Use `config::load_settings::<Settings>(path)` for a one-shot command or worker. The executable defines its own Serde struct. A command that only needs a credential and trust bundle can start from this entire TOML document.

```toml
ca_file = "/run/service/roots.pem"
password_file = "/run/service/password"
```

See the [one-shot process test](../tls/tests/command.rs) for the call sequence. Validate the settings and load all local material before connecting or starting work. Keep cross-field rules in the component that knows them. Return `config::Error::invalid("database.address")` with a fixed field name for a semantic error.

The non-HTTP loader accepts a nonempty UTF-8 TOML document up to 1 MiB. TOML rejects duplicate keys. The loader rejects fields ignored by Serde. Use `#[serde(deny_unknown_fields)]` on each closed type and require exact field names.

Use named TOML tables for nested structs in command and HTTP product settings. Serde normally accepts positional arrays for structs, which can silently bind credentials by field order. The loader checks the requested shape at each table and array element. Lists and fixed arrays still work. Represent simple enum choices as strings and externally tagged variants with named fields as tables. Maps, aliases, flattened fields, buffered enum representations and custom decoders define their own accepted inputs. The executable owns those choices.

The HTTP runner still uses `config::load` or `config::load_with_product`. Its 64 KiB document requires the server, transport and shutdown tables. Only the second form accepts and requires a product table. Selecting `config` alone adds no TLS implementation.

## Files and diagnostics

Supply operator-controlled paths in trusted directories. Relative paths resolve from the process working directory. Symlinks to regular files support mounted secrets. A nonblocking open and a file type check on the descriptor reject FIFOs without waiting for a writer. Reads check the byte limit and the observed file size. Publish complete files by atomic replacement and restart to rotate them. In-place rewrites can mix data even if the size stays constant.

`config::read_secret(path, "database.password_file")` accepts a single nonblank UTF-8 line up to 1 MiB including an optional final LF or CRLF. Embedded line breaks and NUL fail. All other spaces are significant. File permissions belong to deployment. `Secret` redacts debug output. Pass `secret.expose()` directly to the consuming client and keep the client options private.

Use [explicit roots](../tls/README.md#client-trust) for a client that requires them. Supply only developer-defined labels to the file helpers. Report `error.class()` and `error.field()` once. Schema failures identify the document or a known HTTP section. File failures identify the configured field. Errors omit input keys, values, paths and parser or OS messages. Fix the input and restart the failed command.

Run `cargo test --locked -p config -p tls` for the settings, file, trust and command checks.
