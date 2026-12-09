//! Made-up folders and progress for `--demo`, so screenshots show a backup half way.

use std::path::PathBuf;

use crate::account::Account;
use crate::status::{Phase, Status};

pub fn folders() -> Vec<PathBuf> {
    vec!["/home/mari/Pictures".into(), "/mnt/nas/Family/2026".into()]
}

pub fn account() -> Account {
    Account {
        server: "https://photos.soroi.dev".into(),
        token: String::new(),
        workspace: String::new(),
        email: "mari@soroi.dev".into(),
    }
}

pub fn status(now_ms: i64) -> Status {
    Status {
        phase: Phase::Uploading,
        found: 4_812,
        on_server: 4_671,
        waiting: 138,
        uploaded: 3,
        current: Some("IMG_2041.HEIC".into()),
        current_size: 3_400_000,
        current_sent: 2_150_000,
        last_synced: Some(now_ms - 42 * 60_000),
        problem: None,
        refused: vec![("/mnt/nas/Family/2026/drone-raw-4k.mkv".into(), "bigger than 8 GB".into())],
        recent: vec![
            "/home/mari/Pictures/Camera imports/IMG_2040.HEIC".into(),
            "/home/mari/Pictures/Camera imports/IMG_2039.HEIC".into(),
            "/home/mari/Pictures/Camera imports/VID_2038.MOV".into(),
        ],
        pid: std::process::id(),
    }
}
