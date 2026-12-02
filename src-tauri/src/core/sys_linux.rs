#[cfg(target_os = "linux")]
mod imp {
    use std::collections::HashSet;
    use std::fs;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    const SIGCONT: i32 = 18;
    const SIGSTOP: i32 = 19;
    const _SC_CLK_TCK: i32 = 2;

    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
        fn sysconf(name: i32) -> i64;
    }

    fn clk_tck() -> f64 {
        let v = unsafe { sysconf(_SC_CLK_TCK) };
        if v > 0 { v as f64 } else { 100.0 }
    }

    fn single_proc_cpu_seconds(pid: i32, tck: f64) -> Option<f64> {
        let data = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let rparen = data.rfind(')')?;
        let rest = &data[rparen + 2..];
        let mut iter = rest.split_ascii_whitespace();
        let utime: u64 = iter.nth(11)?.parse().ok()?;
        let stime: u64 = iter.next()?.parse().ok()?;
        Some((utime + stime) as f64 / tck)
    }

    pub fn proc_tree_cpu(root_pid: i32) -> f64 {
        let tck = clk_tck();
        let mut total = 0.0;
        let mut stack = vec![root_pid];
        let mut seen = HashSet::with_capacity(16);

        while let Some(pid) = stack.pop() {
            if !seen.insert(pid) {
                continue;
            }
            if let Some(sec) = single_proc_cpu_seconds(pid, tck) {
                total += sec;
            }
            if let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) {
                for t in tasks.flatten() {
                    if let Ok(ch) = fs::read_to_string(t.path().join("children")) {
                        for tok in ch.split_ascii_whitespace() {
                            if let Ok(cpid) = tok.parse::<i32>() {
                                stack.push(cpid);
                            }
                        }
                    }
                }
            }
        }
        total
    }

    pub fn proc_rss_gb(pid: i32) -> f64 {
        let Ok(st) = fs::read_to_string(format!("/proc/{pid}/status")) else {
            return 0.0;
        };
        for line in st.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                let kb: f64 = rest
                    .split_ascii_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0.0);
                return kb / (1024.0 * 1024.0);
            }
        }
        0.0
    }

    pub fn throttle_loop(pgid: i32, root_pid: i32, limit_pct: f64, cores: usize, stop: &AtomicBool) {
        let window_s = 0.2f64;
        let quota = window_s * (limit_pct.clamp(1.0, 99.0) / 100.0) * (cores.max(1) as f64);
        let mut prev_cpu = proc_tree_cpu(root_pid);

        while !stop.load(Ordering::Acquire) {
            if unsafe { kill(root_pid, 0) != 0 } {
                break;
            }
            let t0 = Instant::now();
            let mut frozen = false;
            loop {
                if stop.load(Ordering::Acquire) || unsafe { kill(root_pid, 0) != 0 } {
                    break;
                }
                if t0.elapsed().as_secs_f64() >= window_s {
                    break;
                }
                let used = (proc_tree_cpu(root_pid) - prev_cpu).max(0.0);
                if used >= quota {
                    unsafe {
                        if pgid > 0 { let _ = kill(-pgid, SIGSTOP); } else { let _ = kill(root_pid, SIGSTOP); }
                    }
                    frozen = true;
                    let rem = (window_s - t0.elapsed().as_secs_f64()).max(0.0);
                    if rem > 0.001 {
                        std::thread::sleep(Duration::from_secs_f64(rem));
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(12));
            }
            if frozen {
                unsafe {
                    if pgid > 0 { let _ = kill(-pgid, SIGCONT); } else { let _ = kill(root_pid, SIGCONT); }
                }
            }
            prev_cpu = proc_tree_cpu(root_pid);
        }
        unsafe {
            if pgid > 0 { let _ = kill(-pgid, SIGCONT); } else { let _ = kill(root_pid, SIGCONT); }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use std::sync::atomic::AtomicBool;
    pub fn proc_tree_cpu(_root_pid: i32) -> f64 { 0.0 }
    pub fn proc_rss_gb(_pid: i32) -> f64 { 0.0 }
    pub fn throttle_loop(_pgid: i32, _root_pid: i32, _limit_pct: f64, _cores: usize, _stop: &AtomicBool) {}
}

pub use imp::*;
