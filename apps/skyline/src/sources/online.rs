//! Tells the user when the internet returns by itself after an outage. NetworkManager answers over D-Bus.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use zbus::blocking::{Connection, Proxy, proxy::Builder};
use zbus::proxy::CacheProperties;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";

const TICK: Duration = Duration::from_secs(10);
/// NetworkManager tests the internet only every 5 minutes. While online, this asks it for a test every this many
/// ticks. While offline, every tick asks.
const CHECK_EVERY: u32 = 6;
/// Shorter outages stay silent, for example a reconnect after the laptop wakes up.
const LONG_ENOUGH: Duration = Duration::from_secs(60);

/// The connection that carries the internet.
#[derive(Clone)]
struct Link {
    uuid: String,
    name: String,
    device: OwnedObjectPath,
    wifi: bool,
}

/// Time comes from `Instant`, which stands still while the laptop sleeps, so sleep is not an outage.
#[derive(Default)]
struct Watch {
    link: Option<Link>,
    since: Option<Instant>,
    by_user: bool,
}

impl Watch {
    fn offline(&mut self, by_user: bool, now: Instant) {
        self.since.get_or_insert(now);
        self.by_user |= by_user;
    }

    /// Returns how long the internet was gone, when it came back by itself: over the same connection,
    /// and the user did not disconnect in between.
    fn online(&mut self, link: Link, now: Instant) -> Option<Duration> {
        let same = self.link.as_ref().is_some_and(|l| l.uuid == link.uuid);
        let by_user = std::mem::take(&mut self.by_user);
        let gone = self.since.take().map(|s| now.duration_since(s));
        self.link = Some(link);
        gone.filter(|g| same && !by_user && *g >= LONG_ENOUGH)
    }
}

fn get<T>(conn: &Connection, path: &str, iface: &str, prop: &str) -> zbus::Result<T>
where
    T: TryFrom<OwnedValue>,
    T::Error: Into<zbus::Error>,
{
    let p: Proxy = Builder::new(conn).destination(NM)?.path(path)?.interface(iface)?.cache_properties(CacheProperties::No).build()?;
    p.get_property(prop)
}

fn link(conn: &Connection) -> zbus::Result<Link> {
    let path: OwnedObjectPath = get(conn, NM_PATH, NM, "PrimaryConnection")?;
    let devices: Vec<OwnedObjectPath> = get(conn, &path, ACTIVE, "Devices")?;
    Ok(Link {
        uuid: get(conn, &path, ACTIVE, "Uuid")?,
        name: get(conn, &path, ACTIVE, "Id")?,
        device: devices.into_iter().next().unwrap_or_default(),
        wifi: get::<String>(conn, &path, ACTIVE, "Type")? == "802-11-wireless",
    })
}

/// True when the user turned the network off or disconnected it.
fn turned_off(conn: &Connection, link: &Link) -> bool {
    const USER_REQUESTED: u32 = 39;
    let is_off = |prop: &str| get::<bool>(conn, NM_PATH, NM, prop).is_ok_and(|on| !on);
    is_off("NetworkingEnabled")
        || (link.wifi && is_off("WirelessEnabled"))
        || get::<(u32, u32)>(conn, &link.device, DEVICE, "StateReason").is_ok_and(|(_, reason)| reason == USER_REQUESTED)
}

fn notify(name: &str, gone: Duration) -> zbus::Result<()> {
    const DEST: &str = "org.freedesktop.Notifications";
    let title = format!("Internet is back on {name}");
    let body = format!("It was gone for {}", length(gone));
    let hints: HashMap<&str, Value> = HashMap::new();
    let args = ("Skyline", 0u32, "uplink", title, body, Vec::<&str>::new(), hints, -1i32);
    Connection::session()?.call_method(Some(DEST), "/org/freedesktop/Notifications", Some(DEST), "Notify", &args)?;
    Ok(())
}

fn length(d: Duration) -> String {
    let min = d.as_secs() / 60;
    if min < 60 { format!("{min} min") } else { format!("{} h {} min", min / 60, min % 60) }
}

pub fn run() {
    const NONE: u32 = 1;
    const LIMITED: u32 = 3;
    const FULL: u32 = 4;
    let mut watch = Watch::default();
    let mut bus = None;
    let mut n = 0u32;
    loop {
        if bus.is_none() {
            bus = Connection::system().ok();
        }
        if let Some(conn) = &bus {
            let test = watch.since.is_some() || n.is_multiple_of(CHECK_EVERY);
            let state = if test {
                conn.call_method(Some(NM), NM_PATH, Some(NM), "CheckConnectivity", &()).and_then(|r| r.body().deserialize())
            } else {
                get(conn, NM_PATH, NM, "Connectivity")
            };
            match state {
                Ok(FULL) => {
                    if let Ok(link) = link(conn) {
                        let name = link.name.clone();
                        if let Some(gone) = watch.online(link, Instant::now())
                            && let Err(e) = notify(&name, gone)
                        {
                            eprintln!("skyline: notification: {e}");
                        }
                    }
                }
                Ok(NONE | LIMITED) => {
                    let by_user = watch.link.as_ref().is_some_and(|l| turned_off(conn, l));
                    watch.offline(by_user, Instant::now());
                }
                // A sign-in page, no answer, or connectivity checks are off in NetworkManager.
                _ => {}
            }
        }
        n = n.wrapping_add(1);
        std::thread::sleep(TICK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(uuid: &str) -> Link {
        Link { uuid: uuid.into(), name: uuid.into(), device: OwnedObjectPath::default(), wifi: true }
    }

    /// Online on "home", then `secs` offline, then online on `back`.
    fn outage(secs: u64, by_user: bool, back: &str) -> Option<Duration> {
        let t = Instant::now();
        let mut w = Watch::default();
        assert_eq!(w.online(link("home"), t), None);
        w.offline(by_user, t);
        w.offline(false, t + Duration::from_secs(secs / 2));
        w.online(link(back), t + Duration::from_secs(secs))
    }

    #[test]
    fn tells_only_when_the_internet_returns_by_itself() {
        assert_eq!(outage(300, false, "home"), Some(Duration::from_secs(300)));
        assert_eq!(outage(20, false, "home"), None);
        assert_eq!(outage(300, true, "home"), None);
        assert_eq!(outage(300, false, "hotspot"), None);
    }
}
