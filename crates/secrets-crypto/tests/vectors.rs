//! Runs `test-vectors.json` from the soroi repo (`packages/secrets-crypto`). A copy lives next to
//! this file. `SOROI_SECRETS_VECTORS=<path>` runs another copy, for example a newer one.

use data_encoding::HEXLOWER;
use serde_json::Value;
use soroi_secrets_crypto::*;

fn vectors() -> Value {
    let path = std::env::var("SOROI_SECRETS_VECTORS")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/test-vectors.json").into());
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).expect("vectors json")
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_else(|| panic!("missing {key}"))
}

fn hex(v: &Value, key: &str) -> Vec<u8> {
    HEXLOWER.decode(s(v, key).as_bytes()).unwrap()
}

fn arr<const N: usize>(v: &Value, key: &str) -> [u8; N] {
    hex(v, key)
        .try_into()
        .unwrap_or_else(|_| panic!("{key} is not {N} bytes"))
}

#[test]
fn kdf_auk_and_recovery() {
    let all = vectors();
    let v = &all["kdf"];
    assert_eq!(v["params"]["m"], 65536);
    assert_eq!(v["params"]["t"], 3);
    assert_eq!(v["params"]["p"], 1);
    assert_eq!(v["params"]["dkLen"], 32);
    let k1 = kdf(s(v, "masterPassword"), &hex(v, "salt")).unwrap();
    assert_eq!(HEXLOWER.encode(&k1[..]), s(v, "k1"));

    let v = &all["auk"];
    let k2 = secret_key_part(&arr(v, "secretKey"), s(v, "accountId"));
    assert_eq!(
        HEXLOWER.encode(&auk(&arr(v, "k1"), &k2, s(v, "accountId"))[..]),
        s(v, "auk")
    );

    let full = unlock_key(
        s(&all["kdf"], "masterPassword"),
        &arr(v, "secretKey"),
        &hex(&all["kdf"], "salt"),
        s(v, "accountId"),
    )
    .unwrap();
    assert_eq!(HEXLOWER.encode(&full[..]), s(v, "auk"));

    let v = &all["recovery"];
    assert_eq!(
        HEXLOWER.encode(&recovery_key(&arr(v, "recoveryCode"), s(v, "accountId"))[..]),
        s(v, "rk")
    );
}

#[test]
fn key_text() {
    let all = vectors();
    let v = &all["keyText"];
    let secret = Code::from_bytes(CodeKind::SecretKey, arr(v, "secretKey"));
    assert_eq!(*secret.text(), s(v, "secretKeyText"));
    let recovery = Code::from_bytes(CodeKind::Recovery, arr(v, "recoveryCode"));
    assert_eq!(*recovery.text(), s(v, "recoveryCodeText"));
    assert_eq!(
        &Code::parse(CodeKind::SecretKey, s(v, "secretKeyText"))
            .unwrap()
            .bytes[..],
        &hex(v, "secretKey")[..]
    );
    assert_eq!(
        &Code::parse(CodeKind::Recovery, s(v, "recoveryCodeText"))
            .unwrap()
            .bytes[..],
        &hex(v, "recoveryCode")[..]
    );
}

#[test]
fn sym_and_public_boxes() {
    let all = vectors();
    let v = &all["sealSym"];
    let key: [u8; 32] = arr(v, "key");
    let boxed = seal_sym_with(
        &key,
        s(v, "plaintextUtf8").as_bytes(),
        s(v, "context"),
        arr(v, "nonce"),
    );
    assert_eq!(boxed, s(v, "boxed"));
    assert_eq!(
        &open_sym(&key, s(v, "boxed"), s(v, "context")).unwrap()[..],
        s(v, "plaintextUtf8").as_bytes()
    );

    let v = &all["sealTo"];
    let recipient = Recipient {
        public: arr(v, "recipientPublic"),
        kem: None,
    };
    check_sealed(v, &recipient, [0; 32], &[0; 64]);

    let v = &all["sealHybrid"];
    let kem_seed: [u8; 64] = arr(v, "kemSeed");
    assert_eq!(HEXLOWER.encode(&kem_public(&kem_seed)), s(v, "kemPublic"));
    let recipient = Recipient {
        public: x25519_public(&arr(v, "recipientPrivate")),
        kem: Some(hex(v, "kemPublic")),
    };
    check_sealed(v, &recipient, arr(v, "kemRandom"), &kem_seed);

    let v = &all["inboxKem"];
    let key_version = v["keyVersion"].as_u64().unwrap() as u32;
    let seed = inbox_kem_seed(&arr(v, "vaultKey"), s(v, "vaultId"), key_version);
    assert_eq!(HEXLOWER.encode(&seed[..]), s(v, "seed"));
}

fn check_sealed(v: &Value, recipient: &Recipient, kem: [u8; 32], kem_seed: &[u8; 64]) {
    let plaintext = s(v, "plaintextUtf8").as_bytes();
    let random = SealRandom {
        eph_private: Zeroizing::new(arr(v, "ephemeralPrivate")),
        nonce: arr(v, "nonce"),
        kem: Zeroizing::new(kem),
    };
    let boxed = seal_to_with(recipient, plaintext, s(v, "context"), &random).unwrap();
    assert_eq!(boxed, s(v, "boxed"));
    let private = arr(v, "recipientPrivate");
    let opened = open_sealed(&private, kem_seed, &boxed, s(v, "context")).unwrap();
    assert_eq!(&opened[..], plaintext);
}

#[test]
fn keyset_and_key_bundle() {
    let all = vectors();
    let v = &all["keyset"];
    let ks = Keyset {
        enc_private: Zeroizing::new(arr(v, "encPrivate")),
        sig_private: Zeroizing::new(arr(v, "sigPrivate")),
    };
    let key: [u8; 32] = arr(v, "auk");
    let context = format!("keyset:{}", s(v, "accountId"));
    assert_eq!(*ks.to_json(), s(v, "json"));
    assert_eq!(
        seal_sym_with(&key, ks.to_json().as_bytes(), &context, arr(v, "nonce")),
        s(v, "keyset")
    );
    let back = Keyset::from_json(&open_sym(&key, s(v, "keyset"), &context).unwrap()).unwrap();
    assert_eq!(back.enc_public(), ks.enc_public());

    let v = &all["keyBundle"];
    let ks = Keyset {
        enc_private: Zeroizing::new([0; 32]),
        sig_private: Zeroizing::new(arr(v, "sigPrivate")),
    };
    assert_eq!(HEXLOWER.encode(&ks.sig_public()), s(v, "sigPublic"));
    let msg = key_bundle_message(s(v, "accountId"), &arr(v, "encPublic"));
    assert_eq!(
        b64(&sign(&ks.sig_private, msg.as_bytes())),
        s(v, "signature")
    );
    assert!(verify(
        &arr(v, "sigPublic"),
        msg.as_bytes(),
        &unb64(s(v, "signature")).unwrap()
    ));
    assert_eq!(fingerprint(&arr(v, "sigPublic")), s(v, "fingerprint"));
    let msg = kem_bundle_message(
        s(v, "accountId"),
        &arr(v, "encPublic"),
        &kem_public(&ks.kem_seed()),
    );
    assert_eq!(
        b64(&sign(&ks.sig_private, msg.as_bytes())),
        s(v, "kemSignature")
    );
    let enc = Keyset {
        enc_private: Zeroizing::new(arr(&all["keyset"], "encPrivate")),
        sig_private: Zeroizing::new([0; 32]),
    };
    assert_eq!(HEXLOWER.encode(&enc.enc_public()), s(v, "encPublic"));
}

#[test]
fn item_blob() {
    let all = vectors();
    let v = &all["item"];
    let context = format!(
        "item:{}:{}:{}",
        s(v, "vaultId"),
        s(v, "itemId"),
        v["version"]
    );
    let opened = open_with(&arr(v, "vaultKey"), None, s(v, "blob"), &context).unwrap();
    let data: Value = serde_json::from_slice(&opened).unwrap();
    assert_eq!(data, v["data"]);
    assert_eq!(&opened[..], s(v, "json").as_bytes());
    assert_eq!(
        seal_sym_with(
            &arr(v, "vaultKey"),
            s(v, "json").as_bytes(),
            &context,
            arr(v, "nonce")
        ),
        s(v, "blob")
    );
}

#[test]
fn passkey() {
    let all = vectors();
    let v = &all["passkey"];
    let pk = &v["passkey"];
    let key = PasskeyKey::from_scalar(&arr(v, "scalar")).unwrap();
    assert_eq!(b64(&key.to_pkcs8()), s(pk, "privateKey"));
    let key = PasskeyKey::from_pkcs8(&unb64(s(pk, "privateKey")).unwrap()).unwrap();
    assert_eq!(HEXLOWER.encode(&key.public_key()), s(v, "publicKey"));
    assert_eq!(HEXLOWER.encode(&key.spki()), s(v, "spki"));
    assert_eq!(HEXLOWER.encode(&key.cose_key()), s(v, "coseKey"));
    assert_eq!(
        s(v, "aaguid").replace('-', ""),
        HEXLOWER.encode(&passkey::AAGUID)
    );

    let rp = s(pk, "rpId");
    let id = unb64(s(pk, "credentialId")).unwrap();
    let created = passkey::authenticator_data(rp, passkey::CREATE_FLAGS, 0, Some((&id, &key)));
    assert_eq!(HEXLOWER.encode(&created), s(v, "createAuthData"));
    assert_eq!(
        HEXLOWER.encode(&passkey::attestation_object(&created)),
        s(v, "attestationObject")
    );
    let auth = passkey::authenticator_data(rp, passkey::ASSERT_FLAGS, 0, None);
    assert_eq!(HEXLOWER.encode(&auth), s(v, "getAuthData"));
    assert_eq!(
        HEXLOWER.encode(&key.sign(&auth, &hex(v, "clientDataHash"))),
        s(v, "signature")
    );

    let context = format!(
        "item:{}:{}:{}",
        s(v, "vaultId"),
        s(v, "itemId"),
        v["version"]
    );
    let opened = open_with(&arr(v, "vaultKey"), None, s(v, "blob"), &context).unwrap();
    assert_eq!(&opened[..], s(v, "json").as_bytes());
}
