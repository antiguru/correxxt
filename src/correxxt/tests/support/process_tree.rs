//! The process tree below a test process, for tests that stop a run the way a tool's stop button
//! or a timeout does: by killing a process and its descendants.

#![allow(dead_code)]

/// The pids of `pid`'s descendants, read from `ps`, which Linux and macOS both have.
pub fn descendants(pid: u32) -> Vec<u32> {
    let listing = std::process::Command::new("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output()
        .expect("ps runs");
    assert!(listing.status.success(), "ps failed");
    let parents: Vec<(u32, u32)> = String::from_utf8_lossy(&listing.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
        })
        .collect();
    let mut found = vec![];
    let mut frontier = vec![pid];
    while let Some(parent) = frontier.pop() {
        for &(child, of) in &parents {
            if of == parent {
                found.push(child);
                frontier.push(child);
            }
        }
    }
    found
}
