//! `--demo`: a made-up vault in a temp folder, for screenshots. Nothing touches the real store.

use crate::model::{Field, ItemData, Kind};
use crate::store::Store;
use crate::vault::Session;

fn item(
    kind: Kind,
    name: &str,
    url: &str,
    user: &str,
    fields: Vec<Field>,
    notes: &str,
) -> ItemData {
    let mut d = ItemData::new(kind);
    d.name = name.into();
    if !url.is_empty() {
        d.urls = vec![url.into()];
    }
    d.username = user.into();
    d.fields = fields;
    d.notes = notes.into();
    d
}

pub fn session() -> Result<Session, String> {
    let dir = std::env::temp_dir().join(format!("soroi-secrets-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // SAFETY: set once at start, before other threads read the environment.
    unsafe { std::env::set_var("SOROI_SECRETS_NO_KEYRING", "1") };
    let (mut s, _) = Session::create(Store::at(&dir), "demo master password", None)?;
    let secret = |id: &str, label: &str, v: &str| Field::new(id, label, "secret", v);
    let items = [
        item(
            Kind::Login,
            "GitHub",
            "https://github.com",
            "mari.tamm",
            vec![
                secret("password", "Password", "vX7#pL2q!mR9tK4w"),
                Field::new("totp", "One-time code", "totp", "JBSWY3DPEHPK3PXP"),
            ],
            "Recovery codes are in the Notes vault.",
        ),
        item(
            Kind::Login,
            "Linear",
            "https://linear.app",
            "mari@example.dev",
            vec![secret("password", "Password", "correct-horse-staple-9")],
            "",
        ),
        item(
            Kind::Login,
            "Hetzner Console",
            "https://console.hetzner.cloud",
            "mari@example.dev",
            vec![secret("password", "Password", "Hz!29dkq-PLm3")],
            "",
        ),
        item(
            Kind::ApiKey,
            "Stripe test key",
            "https://dashboard.stripe.com",
            "",
            vec![secret("password", "Key", "sk_test_51Hx9ExampleOnlyNotReal")],
            "Test mode only.",
        ),
        item(
            Kind::ApiKey,
            "OpenFreeMap token",
            "",
            "",
            vec![secret("key", "Key", "ofm_demo_4f9a8c7e2b")],
            "",
        ),
        item(
            Kind::Env,
            "acme-api .env",
            "",
            "",
            vec![secret(
                "env",
                "Env file",
                "DATABASE_URL=postgres://acme:s3cret@localhost/acme\nSTRIPE_KEY=sk_test_51Hx9ExampleOnlyNotReal\n",
            )],
            "Used by soroi-secrets run in ~/Code/acme-api.",
        ),
        item(
            Kind::Note,
            "Office Wi-Fi",
            "",
            "",
            vec![secret(
                "text",
                "Text",
                "Network: Kontor 5G\nPassword: on the fridge",
            )],
            "",
        ),
        item(
            Kind::Login,
            "Staging Postgres",
            "http://localhost:5432",
            "acme",
            vec![secret("password", "Password", "local-only-pass")],
            "",
        ),
    ];
    for d in items {
        s.add(None, d)?;
    }
    let old = item(
        Kind::Login,
        "Old forum account",
        "https://forum.example.org",
        "mari",
        vec![secret("password", "Password", "hunter22")],
        "",
    );
    let id = s.add(None, old)?;
    s.set_trashed(&id, true)?;
    if let Some(gh) = s
        .entries
        .iter()
        .find(|e| e.data.name == "GitHub")
        .map(|e| (e.row.id.clone(), e.data.clone()))
    {
        let (id, mut d) = gh;
        d.fields[0].value = "nQ4$wE8z!Lp2rT6y".into();
        s.update(&id, d)?;
    }
    Ok(s)
}
