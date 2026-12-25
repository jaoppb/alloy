# TEST-ONLY TLS material

`test-only-self-signed-cert.der` and `test-only-self-signed-key.der` are a throwaway self-signed certificate and its
private key. **The key is public: never use either file outside `core/network/tests/`.** Nothing trusts them, which is
the point: `hostile_responses.rs` asserts that `RealHttpTransport` refuses them as `UnknownIssuer`.

The validity window is 1975 to 9999, so the test cannot start failing for expiry instead of distrust. Subject
alternative names are `127.0.0.1` and `localhost`. To regenerate:

```bash
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj "/CN=alloy TEST ONLY self-signed" \
  -addext "subjectAltName=IP:127.0.0.1,DNS:localhost" -addext "basicConstraints=critical,CA:FALSE" \
  -addext "extendedKeyUsage=serverAuth" -not_before 19750101000000Z -not_after 99991231235959Z \
  -keyout key.pem -out cert.pem
openssl x509 -in cert.pem -outform DER -out test-only-self-signed-cert.der
openssl pkcs8 -topk8 -nocrypt -in key.pem -outform DER -out test-only-self-signed-key.der
rm key.pem cert.pem
```
