# soroi-secrets-crypto

The Rust side of the Soroi Secrets end-to-end format (v1). The contract is `packages/secrets-crypto/SPEC.md` in the soroi repo. The TypeScript package `@soroi/secrets-crypto` implements the same format.

`tests/test-vectors.json` is a copy of the soroi repo's `packages/secrets-crypto/test-vectors.json`. To check against a newer copy without replacing it:

```sh
SOROI_SECRETS_VECTORS=/path/to/test-vectors.json cargo test -p soroi-secrets-crypto
```
