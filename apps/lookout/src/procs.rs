use std::cmp::Ordering;
use std::collections::HashMap;

use crate::sampler::Proc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Pid,
    User,
    Cpu,
    Mem,
    Threads,
    State,
    Time,
    Command,
}

impl SortKey {
    pub fn key(self) -> &'static str {
        match self {
            SortKey::Pid => "pid",
            SortKey::User => "user",
            SortKey::Cpu => "cpu",
            SortKey::Mem => "mem",
            SortKey::Threads => "threads",
            SortKey::State => "state",
            SortKey::Time => "time",
            SortKey::Command => "command",
        }
    }

    pub fn from_key(s: &str) -> Option<SortKey> {
        [
            SortKey::Pid,
            SortKey::User,
            SortKey::Cpu,
            SortKey::Mem,
            SortKey::Threads,
            SortKey::State,
            SortKey::Time,
            SortKey::Command,
        ]
        .into_iter()
        .find(|k| k.key() == s.trim())
    }

    /// Numbers start with the largest value first. Text starts from A.
    pub fn default_desc(self) -> bool {
        matches!(self, SortKey::Cpu | SortKey::Mem | SortKey::Threads | SortKey::Time)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub sort: SortKey,
    pub desc: bool,
    pub tree: bool,
    pub filter: String,
    /// Our uid. The tree puts our groups first.
    pub me: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub cpu: f32,
    pub mem: u64,
    pub threads: u32,
    pub cpu_time_ms: u64,
}

impl Usage {
    fn of(p: &Proc) -> Usage {
        Usage { cpu: p.cpu, mem: p.mem, threads: p.threads, cpu_time_ms: p.cpu_time_ms }
    }

    fn add(&mut self, o: Usage) {
        self.cpu += o.cpu;
        self.mem += o.mem;
        self.threads += o.threads;
        self.cpu_time_ms += o.cpu_time_ms;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub idx: usize,
    /// Tree guide lines before the command, like `│  └─ `. Empty in the flat view.
    pub prefix: String,
    /// In the tree view, the process with every descendant shown under it. In the flat view, the process alone.
    pub usage: Usage,
    pub descendants: u32,
    /// The first system group after our own groups. The view draws a line above it.
    pub divider: bool,
}

fn compare(a: &Proc, au: &Usage, b: &Proc, bu: &Usage, key: SortKey) -> Ordering {
    let o = match key {
        SortKey::Pid => a.pid.cmp(&b.pid),
        SortKey::User => a.user.cmp(&b.user),
        SortKey::Cpu => au.cpu.total_cmp(&bu.cpu),
        SortKey::Mem => au.mem.cmp(&bu.mem),
        SortKey::Threads => au.threads.cmp(&bu.threads),
        SortKey::State => a.state.cmp(&b.state),
        SortKey::Time => au.cpu_time_ms.cmp(&bu.cpu_time_ms),
        SortKey::Command => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    };
    o.then(a.pid.cmp(&b.pid))
}

fn matches(p: &Proc, needle: &str) -> bool {
    needle.is_empty()
        || p.pid.to_string() == needle
        || p.name.to_lowercase().contains(needle)
        || p.cmd.to_lowercase().contains(needle)
        || p.user.to_lowercase().contains(needle)
        || p.cwd.as_ref().is_some_and(|c| c.to_lowercase().contains(needle))
}

/// Whether the tree shows `child` under `parent`.
fn nests(child: &Proc, parent: &Proc, me: u32) -> bool {
    // Init, launchd and the systemd user manager adopt orphans and start services.
    // Under them, the whole tree would be one group.
    let manager = parent.pid == 1 || parent.name == "systemd" || parent.name == "launchd";
    // Our desktop session starts under a system process, like the display manager. It is our own group.
    let new_owner = child.uid == me && parent.uid != me;
    // systemd gives each service and each app that a launcher or terminal starts its own cgroup.
    let new_cgroup = matches!((&child.cgroup, &parent.cgroup), (Some(a), Some(b)) if a != b);
    !manager && !new_owner && !new_cgroup
}

pub fn rows(procs: &[Proc], view: &View) -> Vec<Row> {
    let needle = view.filter.trim().to_lowercase();
    let mut visible: Vec<usize> = (0..procs.len())
        .filter(|&i| {
            let p = &procs[i];
            // Kernel threads stay hidden, like htop's default. They have no command and cannot be stopped from here.
            !p.kernel && matches(p, &needle)
        })
        .collect();
    let own = |i: usize| Usage::of(&procs[i]);
    if !view.tree {
        visible.sort_by(|&a, &b| {
            let o = compare(&procs[a], &own(a), &procs[b], &own(b), view.sort);
            if view.desc { o.reverse() } else { o }
        });
        return visible
            .into_iter()
            .map(|idx| Row { idx, prefix: String::new(), usage: own(idx), descendants: 0, divider: false })
            .collect();
    }

    // A process whose parent is hidden becomes a root, so a filter still shows every match.
    let shown: HashMap<u32, usize> = visible.iter().map(|&i| (procs[i].pid, i)).collect();
    let mut parent = vec![None; procs.len()];
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for &i in &visible {
        let pi = procs[i].ppid.and_then(|pp| shown.get(&pp).copied());
        match pi.filter(|&pi| pi != i && nests(&procs[i], &procs[pi], view.me)) {
            Some(pi) => {
                parent[i] = Some(pi);
                children.entry(pi).or_default().push(i);
            }
            None => roots.push(i),
        }
    }

    // Each process comes before its descendants in `order`, so the reverse adds every subtree up from the leaves.
    let mut order = Vec::with_capacity(visible.len());
    let mut stack = roots.clone();
    while let Some(i) = stack.pop() {
        order.push(i);
        stack.extend(children.get(&i).into_iter().flatten().copied());
    }
    let mut usage = vec![Usage::default(); procs.len()];
    let mut descendants = vec![0u32; procs.len()];
    for &i in &order {
        usage[i] = own(i);
    }
    for &i in order.iter().rev() {
        if let Some(pi) = parent[i] {
            let (u, d) = (usage[i], descendants[i]);
            usage[pi].add(u);
            descendants[pi] += d + 1;
        }
    }

    // Groups sort by their totals, so a browser with busy tab processes sits above an idle daemon.
    let cmp = |a: &usize, b: &usize| {
        let o = compare(&procs[*a], &usage[*a], &procs[*b], &usage[*b], view.sort);
        if view.desc { o.reverse() } else { o }
    };
    for kids in children.values_mut() {
        kids.sort_by(cmp);
    }
    // Our groups come first: we can stop them without root.
    roots.sort_by(|a, b| (procs[*a].uid != view.me).cmp(&(procs[*b].uid != view.me)).then_with(|| cmp(a, b)));
    let divider_at = roots.iter().position(|&r| procs[r].uid != view.me).filter(|&n| n > 0).map(|n| roots[n]);

    let mut out = Vec::with_capacity(visible.len());
    // Each stack entry: process index, guide lines of its ancestors, whether it is the last sibling, whether it is a root.
    let mut stack: Vec<(usize, String, bool, bool)> =
        roots.iter().rev().map(|&i| (i, String::new(), false, true)).collect();
    while let Some((idx, guides, last, is_root)) = stack.pop() {
        let prefix = if is_root { String::new() } else { format!("{guides}{}", if last { "└─ " } else { "├─ " }) };
        out.push(Row { idx, prefix, usage: usage[idx], descendants: descendants[idx], divider: Some(idx) == divider_at });
        if let Some(kids) = children.get(&idx) {
            let next = if is_root { String::new() } else { format!("{guides}{}", if last { "   " } else { "│  " }) };
            for (n, &k) in kids.iter().enumerate().rev() {
                stack.push((k, next.clone(), n == kids.len() - 1, false));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const ME: u32 = 1000;

    fn p(pid: u32, ppid: Option<u32>, name: &str, cpu: f32) -> Proc {
        Proc {
            pid,
            ppid,
            uid: ME,
            user: Arc::from("me"),
            cpu,
            mem: pid as u64,
            threads: 1,
            state: 'S',
            cpu_time_ms: 0,
            name: name.into(),
            cmd: format!("/usr/bin/{name} --flag"),
            kernel: false,
            cwd: None,
            cgroup: None,
        }
    }

    fn system(mut p: Proc) -> Proc {
        p.uid = 0;
        p.user = Arc::from("root");
        p
    }

    fn in_cgroup(mut p: Proc, cgroup: &str) -> Proc {
        p.cgroup = Some(cgroup.into());
        p
    }

    fn view() -> View {
        View { sort: SortKey::Cpu, desc: true, tree: false, filter: String::new(), me: ME }
    }

    fn tree(procs: &[Proc]) -> Vec<(u32, String)> {
        let mut v = view();
        v.tree = true;
        rows(procs, &v).iter().map(|r| (procs[r.idx].pid, r.prefix.clone())).collect()
    }

    #[test]
    fn flat_view_sorts_by_cpu() {
        let procs = vec![p(1, None, "init", 0.1), p(2, Some(1), "firefox", 40.0), p(3, Some(1), "kitty", 2.0)];
        let order: Vec<u32> = rows(&procs, &view()).iter().map(|r| procs[r.idx].pid).collect();
        assert_eq!(order, vec![2, 3, 1]);
    }

    #[test]
    fn filter_matches_name_command_pid_and_folder() {
        let mut vite = p(42, Some(1), "node", 0.0);
        vite.cwd = Some("/home/me/Code/shop".into());
        let procs = vec![p(1, None, "init", 0.0), vite];
        let mut v = view();
        v.filter = "NODE".into();
        assert_eq!(rows(&procs, &v).len(), 1);
        v.filter = "42".into();
        assert_eq!(procs[rows(&procs, &v)[0].idx].pid, 42);
        v.filter = "--flag".into();
        assert_eq!(rows(&procs, &v).len(), 2);
        v.filter = "code/shop".into();
        assert_eq!(procs[rows(&procs, &v)[0].idx].pid, 42);
    }

    #[test]
    fn tree_view_nests_children_with_guides() {
        let procs = vec![
            p(10, None, "kitty", 0.0),
            p(20, Some(10), "a", 5.0),
            p(30, Some(20), "a-child", 0.0),
            p(40, Some(10), "b", 1.0),
        ];
        assert_eq!(
            tree(&procs),
            vec![(10, "".into()), (20, "├─ ".into()), (30, "│  └─ ".into()), (40, "└─ ".into())]
        );
    }

    #[test]
    fn tree_view_keeps_matches_whose_parent_is_filtered_out() {
        let procs = vec![p(10, None, "kitty", 0.0), p(20, Some(10), "firefox", 0.0)];
        let mut v = view();
        v.tree = true;
        v.filter = "firefox".into();
        let out = rows(&procs, &v);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].prefix, "");
    }

    #[test]
    fn init_and_service_managers_do_not_hold_children() {
        let procs = vec![
            system(p(1, None, "systemd", 0.0)),
            p(1102, Some(1), "systemd", 0.0),
            p(1131, Some(1102), "pipewire", 0.0),
            p(2400, Some(1), "node", 0.0),
        ];
        assert!(tree(&procs).iter().all(|(_, prefix)| prefix.is_empty()));
    }

    #[test]
    fn our_process_under_a_system_parent_starts_a_group() {
        let procs = vec![system(p(790, None, "sddm", 0.0)), p(1180, Some(790), "Hyprland", 0.0), p(1270, Some(1180), "kitty", 0.0)];
        assert_eq!(tree(&procs), vec![(1180, "".into()), (1270, "└─ ".into()), (790, "".into())]);
    }

    #[test]
    fn a_new_cgroup_starts_a_group() {
        let session = "/user.slice/session-2.scope";
        let procs = vec![
            in_cgroup(p(1180, None, "Hyprland", 0.0), session),
            in_cgroup(p(1200, Some(1180), "waybar", 0.0), session),
            in_cgroup(p(1420, Some(1180), "firefox", 0.0), "/user.slice/app-firefox-1420.scope"),
        ];
        let roots: Vec<u32> = tree(&procs).into_iter().filter(|(_, prefix)| prefix.is_empty()).map(|(pid, _)| pid).collect();
        assert_eq!(roots, vec![1420, 1180]);
    }

    #[test]
    fn groups_sort_by_totals_and_ours_come_first() {
        let procs = vec![
            system(p(500, None, "dockerd", 30.0)),
            p(1420, None, "firefox", 1.0),
            p(1461, Some(1420), "tab", 40.0),
            p(1475, Some(1420), "tab", 2.0),
            p(1600, None, "spotify", 10.0),
        ];
        let mut v = view();
        v.tree = true;
        let out = rows(&procs, &v);
        let order: Vec<u32> = out.iter().map(|r| procs[r.idx].pid).collect();
        assert_eq!(order, vec![1420, 1461, 1475, 1600, 500]);
        assert_eq!(out[0].usage.cpu, 43.0);
        assert_eq!(out[0].usage.mem, 1420 + 1461 + 1475);
        assert_eq!(out[0].descendants, 2);
        assert_eq!(out[1].usage.cpu, 40.0);
        assert_eq!(out.iter().map(|r| r.divider).collect::<Vec<_>>(), vec![false, false, false, false, true]);
    }

    #[test]
    fn no_divider_without_groups_of_ours() {
        let procs = vec![system(p(500, None, "dockerd", 0.0)), system(p(600, None, "sshd", 0.0))];
        let mut v = view();
        v.tree = true;
        assert!(rows(&procs, &v).iter().all(|r| !r.divider));
    }

    #[test]
    fn kernel_threads_are_hidden() {
        let mut k = p(2, None, "kworker", 0.0);
        k.kernel = true;
        let procs = vec![p(1, None, "init", 0.0), k];
        assert_eq!(rows(&procs, &view()).len(), 1);
    }
}
