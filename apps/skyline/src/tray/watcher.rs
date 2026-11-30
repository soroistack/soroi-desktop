//! org.kde.StatusNotifierWatcher. Apps register their tray items here. When another bar already
//! owns the name, Skyline waits in the D-Bus queue and takes over when that bar exits.

use std::sync::{Arc, Mutex};

use zbus::interface;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;

pub const NAME: &str = "org.kde.StatusNotifierWatcher";
pub const PATH: &str = "/StatusNotifierWatcher";

#[derive(Clone, Default)]
pub struct Watcher {
    pub items: Arc<Mutex<Vec<String>>>,
    pub hosts: Arc<Mutex<Vec<String>>>,
}

/// Item keys are `<bus name>/<object path>`. Apps pass either a bus name or a bare path.
pub fn item_key(service: &str, sender: Option<&str>) -> String {
    if service.starts_with('/') {
        format!("{}{}", sender.unwrap_or_default(), service)
    } else if service.contains('/') {
        service.to_string()
    } else {
        format!("{service}/StatusNotifierItem")
    }
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = hdr.sender().map(|s| s.to_string());
        let key = item_key(service, sender.as_deref());
        let added = {
            let mut items = self.items.lock().unwrap();
            if items.contains(&key) {
                false
            } else {
                items.push(key.clone());
                true
            }
        };
        if added {
            let _ = Watcher::status_notifier_item_registered(&emitter, &key).await;
        }
    }

    async fn register_status_notifier_host(&self, service: &str, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        self.hosts.lock().unwrap().push(service.to_string());
        let _ = Watcher::status_notifier_host_registered(&emitter).await;
    }

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().unwrap().clone()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    pub async fn status_notifier_item_registered(emitter: &SignalEmitter<'_>, service: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn status_notifier_item_unregistered(emitter: &SignalEmitter<'_>, service: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_from_names_and_paths() {
        assert_eq!(
            item_key("org.kde.StatusNotifierItem-1-1", None),
            "org.kde.StatusNotifierItem-1-1/StatusNotifierItem"
        );
        assert_eq!(item_key("/org/ayatana/NotificationItem/x", Some(":1.9")), ":1.9/org/ayatana/NotificationItem/x");
        assert_eq!(item_key(":1.4/StatusNotifierItem", None), ":1.4/StatusNotifierItem");
    }
}
