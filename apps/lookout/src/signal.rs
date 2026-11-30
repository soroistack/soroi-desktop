use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sig {
    Term,
    Kill,
}

impl Sig {
    pub fn name(self) -> &'static str {
        match self {
            Sig::Term => "SIGTERM",
            Sig::Kill => "SIGKILL",
        }
    }

    fn number(self) -> libc::c_int {
        match self {
            Sig::Term => libc::SIGTERM,
            Sig::Kill => libc::SIGKILL,
        }
    }
}

pub fn send(pid: u32, sig: Sig) -> io::Result<()> {
    let pid = libc::pid_t::try_from(pid).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // pid 0 and negative pids signal whole process groups. The table never shows them.
    if pid <= 0 {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    // SAFETY: kill(2) takes plain integers and has no memory effects.
    let r = unsafe { libc::kill(pid, sig.number()) };
    if r == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

pub fn my_uid() -> u32 {
    // SAFETY: getuid(2) always succeeds and has no memory effects.
    unsafe { libc::getuid() }
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::Command;

    use super::*;

    #[test]
    fn term_stops_a_child_process() {
        let mut child = Command::new("sleep").arg("30").spawn().expect("spawn sleep");
        send(child.id(), Sig::Term).expect("send SIGTERM");
        let status = child.wait().expect("wait for sleep");
        assert_eq!(status.signal(), Some(libc::SIGTERM));
    }

    #[test]
    fn group_pids_are_refused() {
        assert!(send(0, Sig::Term).is_err());
        assert!(send(u32::MAX, Sig::Kill).is_err());
    }
}
