#[derive(Debug, Clone)]
pub struct RunningProcessMatch {
    pub name_lower: String,
    pub exe_path: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone)]
pub struct WinAdapterIp {
    pub friendly_name: String,
    pub description: String,
    pub ipv4: Option<String>,
}

/// Extracts the executable path from a Windows Service `ImagePath`, `UninstallString`,
/// or `DisplayIcon` command string (handles quotes, trailing args, and `,0` icon indices).
pub fn extract_exe_from_cmd_line(raw: &str) -> Option<std::path::PathBuf> {
    let trimmed = raw.trim().trim_start_matches("\\??\\");
    if trimmed.is_empty() {
        return None;
    }

    let candidate = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("").trim()
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(pos) = lower.find(".exe") {
            let end = pos + 4;
            let after = trimmed.get(end..).unwrap_or("");
            if after.is_empty()
                || after.starts_with(char::is_whitespace)
                || after.starts_with(',')
            {
                &trimmed[..end]
            } else {
                trimmed.split_whitespace().next().unwrap_or(trimmed)
            }
        } else {
            trimmed.split(',').next().unwrap_or(trimmed).trim()
        }
    };

    let clean = candidate.trim().trim_matches('"');
    if clean.is_empty() {
        return None;
    }
    Some(std::path::PathBuf::from(clean))
}

#[cfg(windows)]
mod imp {
    use super::{extract_exe_from_cmd_line, RunningProcessMatch, WinAdapterIp};
    use std::collections::HashSet;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::path::PathBuf;

    type Handle = *mut c_void;
    type Bool = i32;
    type Dword = u32;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: Dword,
        high: Dword,
    }

    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: Dword,
        page_fault_count: Dword,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    /// Win32 `JOBOBJECT_CPU_RATE_CONTROL_INFORMATION` is exactly 8 bytes (`ControlFlags` + union `CpuRate`).
    #[repr(C)]
    #[derive(Default)]
    struct JobObjectCpuRateControlInfo {
        control_flags: Dword,
        cpu_rate: Dword,
    }

    const TH32CS_SNAPPROCESS: Dword = 0x0000_0002;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: Dword,
        cnt_usage: Dword,
        th32_process_id: Dword,
        th32_default_heap_id: usize,
        th32_module_id: Dword,
        cnt_threads: Dword,
        th32_parent_process_id: Dword,
        pc_pri_class_base: i32,
        dw_flags: Dword,
        sz_exe_file: [u16; 260],
    }

    #[cfg(target_pointer_width = "64")]
    type WinTimeT = i64;
    #[cfg(target_pointer_width = "32")]
    type WinTimeT = i32;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct IpAddrString {
        next: *mut IpAddrString,
        ip_address: [u8; 16],
        ip_mask: [u8; 16],
        context: Dword,
    }

    #[repr(C)]
    struct IpAdapterInfo {
        next: *mut IpAdapterInfo,
        combo_index: Dword,
        adapter_name: [u8; 260],
        description: [u8; 132],
        address_length: u32,
        address: [u8; 8],
        index: Dword,
        adapter_type: u32,
        dhcp_enabled: u32,
        current_ip_address: *mut IpAddrString,
        ip_address_list: IpAddrString,
        gateway_list: IpAddrString,
        dhcp_server: IpAddrString,
        have_wins: Bool,
        primary_wins_server: IpAddrString,
        secondary_wins_server: IpAddrString,
        lease_obtained: WinTimeT,
        lease_expires: WinTimeT,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(desired_access: Dword, inherit_handles: Bool, process_id: Dword) -> Handle;
        fn CloseHandle(object: Handle) -> Bool;
        fn CreateToolhelp32Snapshot(flags: Dword, pid: Dword) -> Handle;
        fn Process32FirstW(snapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
        fn Process32NextW(snapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
        fn QueryFullProcessImageNameW(
            process: Handle,
            flags: Dword,
            exe_name: *mut u16,
            size: *mut Dword,
        ) -> Bool;
        fn ExpandEnvironmentStringsW(src: *const u16, dst: *mut u16, size: Dword) -> Dword;
        fn GetModuleHandleW(module_name: *const u16) -> Handle;
        fn GetModuleFileNameW(module: Handle, filename: *mut u16, size: Dword) -> Dword;
        fn GetProcessTimes(
            process: Handle,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> Bool;
        fn CreateJobObjectW(security_attributes: *mut c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(
            job: Handle,
            info_class: i32,
            info: *const c_void,
            info_len: Dword,
        ) -> Bool;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> Bool;
        fn SetProcessAffinityMask(process: Handle, mask: usize) -> Bool;
    }

    #[link(name = "psapi")]
    extern "system" {
        fn GetProcessMemoryInfo(
            process: Handle,
            pmc: *mut ProcessMemoryCounters,
            cb: Dword,
        ) -> Bool;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            sub_key: *const u16,
            options: Dword,
            sam_desired: Dword,
            result: *mut isize,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: isize,
            value_name: *const u16,
            reserved: *mut Dword,
            lp_type: *mut Dword,
            data: *mut u8,
            cb_data: *mut Dword,
        ) -> i32;
        fn RegEnumKeyExW(
            hkey: isize,
            index: Dword,
            name: *mut u16,
            cch_name: *mut Dword,
            reserved: *mut Dword,
            class: *mut u16,
            cch_class: *mut Dword,
            last_write_time: *mut c_void,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetAdaptersInfo(adapter_info: *mut IpAdapterInfo, size_pointer: *mut Dword) -> Dword;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(event_id: i32, flags: Dword, item1: *const c_void, item2: *const c_void);
    }

    const HKEY_CURRENT_USER: isize = (-2147483647i32) as isize;
    const HKEY_LOCAL_MACHINE: isize = (-2147483646i32) as isize;
    const KEY_READ: Dword = 0x20019;
    const KEY_WOW64_64KEY: Dword = 0x0100;
    const KEY_WOW64_32KEY: Dword = 0x0200;
    const REG_SZ: Dword = 1;
    const REG_EXPAND_SZ: Dword = 2;
    const REG_DWORD: Dword = 4;
    const ERROR_BUFFER_OVERFLOW: Dword = 111;

    const PROCESS_QUERY_INFORMATION: Dword = 0x0400;
    const PROCESS_QUERY_LIMITED_INFORMATION: Dword = 0x1000;
    const PROCESS_SET_INFORMATION: Dword = 0x0200;
    const PROCESS_SET_QUOTA: Dword = 0x0100;
    const PROCESS_TERMINATE: Dword = 0x0001;
    const JOB_OBJECT_CPU_RATE_CONTROL_INFORMATION: i32 = 15;
    const JOB_OBJECT_CPU_RATE_CONTROL_ENABLE: Dword = 0x1;
    const JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP: Dword = 0x4;

    pub fn proc_usage_raw(pid: u32) -> Option<(u64, f64)> {
        unsafe {
            let h = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_QUERY_INFORMATION,
                0,
                pid,
            );
            if h.is_null() {
                return None;
            }
            let mut pmc = ProcessMemoryCounters::default();
            pmc.cb = size_of::<ProcessMemoryCounters>() as Dword;
            let mut ram_gb = 0.0f64;
            if GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
                ram_gb = pmc.working_set_size as f64 / (1024.0 * 1024.0 * 1024.0);
            }
            let (mut c, mut e, mut k, mut u) = (
                FileTime::default(),
                FileTime::default(),
                FileTime::default(),
                FileTime::default(),
            );
            let mut total_ticks = 0u64;
            if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0 {
                let kt = ((k.high as u64) << 32) | (k.low as u64);
                let ut = ((u.high as u64) << 32) | (u.low as u64);
                total_ticks = kt.saturating_add(ut);
            }
            CloseHandle(h);
            Some((total_ticks, ram_gb))
        }
    }

    pub fn win_cpu_limit(pid: u32, limit_pct: u32) -> Option<usize> {
        unsafe {
            let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let info = JobObjectCpuRateControlInfo {
                control_flags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
                cpu_rate: (limit_pct.clamp(1, 100) * 100).max(100),
            };
            if SetInformationJobObject(
                job,
                JOB_OBJECT_CPU_RATE_CONTROL_INFORMATION,
                &info as *const _ as *const c_void,
                size_of::<JobObjectCpuRateControlInfo>() as Dword,
            ) == 0
            {
                CloseHandle(job);
                return None;
            }
            let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if h.is_null() {
                CloseHandle(job);
                return None;
            }
            let ok = AssignProcessToJobObject(job, h);
            CloseHandle(h);
            if ok == 0 {
                CloseHandle(job);
                return None;
            }
            Some(job as usize)
        }
    }

    pub fn win_cpu_limit_update(handle: usize, limit_pct: u32) -> bool {
        if handle == 0 {
            return false;
        }
        let info = if limit_pct == 0 || limit_pct >= 100 {
            JobObjectCpuRateControlInfo {
                control_flags: 0,
                cpu_rate: 0,
            }
        } else {
            JobObjectCpuRateControlInfo {
                control_flags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
                cpu_rate: (limit_pct.clamp(1, 100) * 100).max(100),
            }
        };
        unsafe {
            SetInformationJobObject(
                handle as Handle,
                JOB_OBJECT_CPU_RATE_CONTROL_INFORMATION,
                &info as *const _ as *const c_void,
                size_of::<JobObjectCpuRateControlInfo>() as Dword,
            ) != 0
        }
    }

    pub fn win_close_handle(handle: usize) {
        if handle != 0 {
            unsafe {
                CloseHandle(handle as Handle);
            }
        }
    }

    pub fn win_affinity_limit(pid: u32, cores_want: u32) -> bool {
        if cores_want == 0 || cores_want > 64 {
            return false;
        }
        let mask: usize = if cores_want == 64 {
            usize::MAX
        } else {
            (1usize << cores_want) - 1
        };
        unsafe {
            let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let ok = SetProcessAffinityMask(h, mask);
            CloseHandle(h);
            ok != 0
        }
    }

    pub fn loaded_webview2_loader_path() -> Option<String> {
        let mut wide_name: Vec<u16> = "WebView2Loader.dll\0".encode_utf16().collect();
        unsafe {
            let hmod = GetModuleHandleW(wide_name.as_mut_ptr());
            if hmod.is_null() {
                return None;
            }
            let mut buf = vec![0u16; 1024];
            let len = GetModuleFileNameW(hmod, buf.as_mut_ptr(), buf.len() as Dword);
            if len == 0 {
                return None;
            }
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    pub fn is_any_process_running(exe_names_lower: &[&str]) -> bool {
        !find_running_processes(exe_names_lower, &[]).is_empty()
    }

    fn query_process_exe_path(pid: Dword) -> Option<PathBuf> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = vec![0u16; 1024];
            let mut len = buf.len() as Dword;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            if ok == 0 || len == 0 {
                return None;
            }
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
        }
    }

    /// Enumerates running processes matching either exact executable names or filename prefixes,
    /// capturing full `.exe` paths when accessible.
    pub fn find_running_processes(
        exact_lower: &[&str],
        prefixes_lower: &[&str],
    ) -> Vec<RunningProcessMatch> {
        let mut out = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return out;
            }
            let mut pe: ProcessEntry32W = std::mem::zeroed();
            pe.dw_size = size_of::<ProcessEntry32W>() as Dword;
            let mut ok = Process32FirstW(snap, &mut pe);
            while ok != 0 {
                let end = pe
                    .sz_exe_file
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.sz_exe_file.len());
                let name_lower = String::from_utf16_lossy(&pe.sz_exe_file[..end]).to_ascii_lowercase();
                let matched = exact_lower.iter().any(|&w| name_lower == w)
                    || (name_lower.ends_with(".exe")
                        && prefixes_lower.iter().any(|&p| name_lower.starts_with(p)));
                if matched {
                    let exe_path = query_process_exe_path(pe.th32_process_id);
                    out.push(RunningProcessMatch { name_lower, exe_path });
                }
                ok = Process32NextW(snap, &mut pe);
            }
            CloseHandle(snap);
        }
        out
    }

    fn to_wide_z(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn expand_win_env(raw: &str) -> String {
        if !raw.contains('%') {
            return raw.to_owned();
        }
        let wide = to_wide_z(raw);
        let mut buf = vec![0u16; 2048];
        let written = unsafe { ExpandEnvironmentStringsW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as Dword) };
        if written == 0 || (written as usize) > buf.len() {
            return raw.to_owned();
        }
        let end = buf[..written as usize]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or((written as usize).saturating_sub(1));
        String::from_utf16_lossy(&buf[..end])
    }

    fn reg_read_string_from_key(hkey: isize, value_name: &str) -> Option<String> {
        let val_w = to_wide_z(value_name);
        let mut reg_type: Dword = 0;
        let mut cb_data: Dword = 0;
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                val_w.as_ptr(),
                std::ptr::null_mut(),
                &mut reg_type,
                std::ptr::null_mut(),
                &mut cb_data,
            )
        };
        if status != 0 || cb_data == 0 || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) {
            return None;
        }
        let mut buf = vec![0u16; (cb_data as usize + 1) / 2];
        let status2 = unsafe {
            RegQueryValueExW(
                hkey,
                val_w.as_ptr(),
                std::ptr::null_mut(),
                &mut reg_type,
                buf.as_mut_ptr() as *mut u8,
                &mut cb_data,
            )
        };
        if status2 != 0 {
            return None;
        }
        let u16_len = (cb_data as usize / 2).min(buf.len());
        let end = buf[..u16_len].iter().position(|&c| c == 0).unwrap_or(u16_len);
        let s = String::from_utf16_lossy(&buf[..end]).trim().to_owned();
        if s.is_empty() {
            return None;
        }
        Some(if reg_type == REG_EXPAND_SZ || s.contains('%') {
            expand_win_env(&s)
        } else {
            s
        })
    }

    fn reg_read_string(root: isize, subkey: &str, value_name: &str, sam: Dword) -> Option<String> {
        let sub_w = to_wide_z(subkey);
        let mut hkey: isize = 0;
        let st = unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, sam, &mut hkey) };
        if st != 0 {
            return None;
        }
        let res = reg_read_string_from_key(hkey, value_name);
        unsafe { RegCloseKey(hkey) };
        res
    }

    fn reg_read_dword(root: isize, subkey: &str, value_name: &str, sam: Dword) -> Option<u32> {
        let sub_w = to_wide_z(subkey);
        let mut hkey: isize = 0;
        if unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, sam, &mut hkey) } != 0 {
            return None;
        }
        let val_w = to_wide_z(value_name);
        let mut reg_type: Dword = 0;
        let mut data: Dword = 0;
        let mut cb: Dword = std::mem::size_of::<Dword>() as Dword;
        let st = unsafe {
            RegQueryValueExW(
                hkey,
                val_w.as_ptr(),
                std::ptr::null_mut(),
                &mut reg_type,
                (&mut data as *mut Dword).cast::<u8>(),
                &mut cb,
            )
        };
        unsafe { RegCloseKey(hkey) };
        if st == 0 && reg_type == REG_DWORD {
            Some(data)
        } else {
            None
        }
    }

    /// Reads Radmin VPN's `PowerOn` flag (`1` when connected/enabled, `0` when turned off).
    /// `RvControlSvc.exe` keeps running as a Windows service even when the user closes Radmin VPN.
    pub fn win_radmin_power_on() -> Option<bool> {
        for sam in [KEY_READ | KEY_WOW64_32KEY, KEY_READ | KEY_WOW64_64KEY] {
            if let Some(v) = reg_read_dword(
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Famatech\\RadminVPN\\1.0",
                "PowerOn",
                sam,
            ) {
                return Some(v != 0);
            }
        }
        None
    }

    /// Looks up a Windows Service's executable path from `SYSTEM\CurrentControlSet\Services\<name>`.
    pub fn win_service_image_path(service_name: &str) -> Option<PathBuf> {
        let sub = format!("SYSTEM\\CurrentControlSet\\Services\\{service_name}");
        let raw = reg_read_string(HKEY_LOCAL_MACHINE, &sub, "ImagePath", KEY_READ)?;
        extract_exe_from_cmd_line(&raw)
    }

    fn push_unique_dir(dirs: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, p: PathBuf) {
        if !p.as_os_str().is_empty() && seen.insert(p.clone()) {
            dirs.push(p);
        }
    }

    /// Resolves installation directories from direct registry keys and Windows Uninstall entries.
    pub fn win_find_install_dirs(
        direct_reg_paths: &[&str],
        uninstall_keywords_lower: &[&str],
    ) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        let mut seen = HashSet::new();

        for sub in direct_reg_paths {
            for sam in [KEY_READ | KEY_WOW64_64KEY, KEY_READ | KEY_WOW64_32KEY] {
                for val in ["InstallLocation", "InstallPath", "InstallDir", "Path", "AppPath"] {
                    if let Some(s) = reg_read_string(HKEY_LOCAL_MACHINE, sub, val, sam) {
                        if let Some(p) = extract_exe_from_cmd_line(&s) {
                            let is_file_like = p.is_file()
                                || p.extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| {
                                        matches!(
                                            e.to_ascii_lowercase().as_str(),
                                            "exe" | "bat" | "cmd" | "ico" | "dll"
                                        )
                                    })
                                    .unwrap_or(false);
                            let dir = if is_file_like {
                                p.parent().map(PathBuf::from).unwrap_or(p)
                            } else {
                                p
                            };
                            push_unique_dir(&mut dirs, &mut seen, dir);
                        }
                    }
                }
            }
        }

        let uninstall_roots = [
            (
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
                KEY_READ | KEY_WOW64_64KEY,
            ),
            (
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
                KEY_READ | KEY_WOW64_32KEY,
            ),
            (
                HKEY_CURRENT_USER,
                "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
                KEY_READ,
            ),
        ];

        for (root, base, sam) in uninstall_roots {
            let base_w = to_wide_z(base);
            let mut hbase: isize = 0;
            if unsafe { RegOpenKeyExW(root, base_w.as_ptr(), 0, sam, &mut hbase) } != 0 {
                continue;
            }
            let mut idx: Dword = 0;
            loop {
                let mut name_buf = [0u16; 260];
                let mut name_len = name_buf.len() as Dword;
                let st = unsafe {
                    RegEnumKeyExW(
                        hbase,
                        idx,
                        name_buf.as_mut_ptr(),
                        &mut name_len,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    )
                };
                if st != 0 {
                    break;
                }
                idx += 1;
                let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let sub_w = to_wide_z(&sub_name);
                let mut hsub: isize = 0;
                if unsafe { RegOpenKeyExW(hbase, sub_w.as_ptr(), 0, sam, &mut hsub) } != 0 {
                    continue;
                }
                let display_name = reg_read_string_from_key(hsub, "DisplayName")
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if !display_name.is_empty()
                    && uninstall_keywords_lower
                        .iter()
                        .any(|kw| display_name.contains(kw))
                {
                    if let Some(loc) = reg_read_string_from_key(hsub, "InstallLocation") {
                        push_unique_dir(&mut dirs, &mut seen, PathBuf::from(loc.trim_matches('"')));
                    }
                    for val in ["DisplayIcon", "UninstallString"] {
                        if let Some(raw) = reg_read_string_from_key(hsub, val) {
                            if val == "UninstallString" && raw.to_ascii_lowercase().contains("msiexec") {
                                continue;
                            }
                            if let Some(p) = extract_exe_from_cmd_line(&raw) {
                                if let Some(parent) = p.parent() {
                                    push_unique_dir(&mut dirs, &mut seen, parent.to_path_buf());
                                }
                            }
                        }
                    }
                }
                unsafe { RegCloseKey(hsub) };
            }
            unsafe { RegCloseKey(hbase) };
        }

        dirs
    }

    fn cstr_bytes_lossy(buf: &[u8]) -> String {
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..end]).trim().to_owned()
    }

    /// Enumerates IPv4 adapters via Win32 `GetAdaptersInfo`, resolving each adapter's friendly name.
    pub fn win_list_adapter_ips() -> Vec<WinAdapterIp> {
        let mut out = Vec::new();
        let mut buf_len: Dword = 0;
        let rc = unsafe { GetAdaptersInfo(std::ptr::null_mut(), &mut buf_len) };
        if (rc != 0 && rc != ERROR_BUFFER_OVERFLOW) || buf_len == 0 {
            return out;
        }
        let alloc_bytes = (buf_len as usize).saturating_add(4096);
        let mut aligned_buf = vec![0u64; (alloc_bytes + 7) / 8];
        let mut actual_len = alloc_bytes as Dword;
        let ptr = aligned_buf.as_mut_ptr() as *mut IpAdapterInfo;
        let rc2 = unsafe { GetAdaptersInfo(ptr, &mut actual_len) };
        if rc2 != 0 {
            return out;
        }

        let mut cur = ptr;
        let mut guard = 0usize;
        while !cur.is_null() && guard < 256 {
            guard += 1;
            let info = unsafe { &*cur };
            let guid = cstr_bytes_lossy(&info.adapter_name);
            let description = cstr_bytes_lossy(&info.description);
            let friendly_name = if guid.is_empty() {
                String::new()
            } else {
                let conn_sub = format!(
                    "SYSTEM\\CurrentControlSet\\Control\\Network\\{{4D36E972-E325-11CE-BFC1-08002BE10318}}\\{guid}\\Connection"
                );
                reg_read_string(HKEY_LOCAL_MACHINE, &conn_sub, "Name", KEY_READ)
                    .unwrap_or_default()
            };

            let mut first_valid_ip: Option<String> = None;
            let mut ip_ptr: *const IpAddrString = &info.ip_address_list;
            let mut ip_guard = 0usize;
            while !ip_ptr.is_null() && ip_guard < 32 {
                ip_guard += 1;
                let ip_node = unsafe { &*ip_ptr };
                let ip = cstr_bytes_lossy(&ip_node.ip_address);
                if !ip.is_empty() && ip != "0.0.0.0" && !ip.starts_with("169.254.") {
                    first_valid_ip = Some(ip);
                    break;
                }
                ip_ptr = ip_node.next;
            }

            out.push(WinAdapterIp {
                friendly_name,
                description,
                ipv4: first_valid_ip,
            });
            cur = info.next;
        }
        out
    }

    pub fn create_desktop_shortcut(
        name: &str,
        target_exe: &std::path::Path,
        args: &str,
        work_dir: &std::path::Path,
        icon_path: Option<&std::path::Path>,
        convert_src_path: Option<&std::path::Path>,
    ) -> Result<PathBuf, String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let safe_name: String = name
            .chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                _ => c,
            })
            .collect();
        let clean_name = safe_name.trim().trim_matches('.');
        let final_name = if clean_name.is_empty() { "HostDeck Profile" } else { clean_name };

        let home = std::env::var_os("USERPROFILE").ok_or("USERPROFILE не задан")?;
        let desktop = PathBuf::from(home).join("Desktop");
        let _ = std::fs::create_dir_all(&desktop);
        let lnk_path = desktop.join(format!("{final_name}.lnk"));

        let ps_script = r#"
$ErrorActionPreference = 'Stop'
$chosenIcon = $env:HD_LNK_TARGET
if ($env:HD_ICO_SRC -and (Test-Path -LiteralPath $env:HD_ICO_SRC) -and $env:HD_ICO_DST -and -not (Test-Path -LiteralPath $env:HD_ICO_DST)) {
  try {
    Add-Type -AssemblyName PresentationCore
    $srcBytes = [System.IO.File]::ReadAllBytes($env:HD_ICO_SRC)
    $ms = New-Object System.IO.MemoryStream(, $srcBytes)
    $dec = [System.Windows.Media.Imaging.BitmapDecoder]::Create($ms, [System.Windows.Media.Imaging.BitmapCreateOptions]::PreservePixelFormat, [System.Windows.Media.Imaging.BitmapCacheOption]::OnLoad)
    $frame = $dec.Frames[0]
    $maxDim = [Math]::Max($frame.PixelWidth, $frame.PixelHeight)
    $targetFrame = $frame
    if ($maxDim -gt 256) {
      $scale = 256.0 / [double]$maxDim
      $tb = New-Object System.Windows.Media.Imaging.TransformedBitmap($frame, (New-Object System.Windows.Media.ScaleTransform($scale, $scale)))
      $targetFrame = [System.Windows.Media.Imaging.BitmapFrame]::Create($tb)
    }
    $enc = New-Object System.Windows.Media.Imaging.PngBitmapEncoder
    $enc.Frames.Add($targetFrame)
    $pngStream = New-Object System.IO.MemoryStream
    $enc.Save($pngStream)
    $pngBytes = $pngStream.ToArray()
    $pw = [Math]::Min(256, [Math]::Max(1, [int]$targetFrame.PixelWidth))
    $ph = [Math]::Min(256, [Math]::Max(1, [int]$targetFrame.PixelHeight))
    $fs = [System.IO.File]::Create($env:HD_ICO_DST)
    $bw = New-Object System.IO.BinaryWriter($fs)
    $bw.Write([UInt16]0); $bw.Write([UInt16]1); $bw.Write([UInt16]1)
    $bw.Write([byte]($(if ($pw -ge 256) { 0 } else { $pw })))
    $bw.Write([byte]($(if ($ph -ge 256) { 0 } else { $ph })))
    $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([UInt16]1); $bw.Write([UInt16]32)
    $bw.Write([UInt32]$pngBytes.Length); $bw.Write([UInt32]22)
    $bw.Write($pngBytes)
    $bw.Close(); $fs.Close()
  } catch { }
}
if ($env:HD_ICO_DST -and (Test-Path -LiteralPath $env:HD_ICO_DST)) {
  $chosenIcon = $env:HD_ICO_DST
}
$ws = New-Object -ComObject WScript.Shell
$sc = $ws.CreateShortcut($env:HD_LNK_PATH)
$sc.TargetPath = $env:HD_LNK_TARGET
$sc.Arguments = $env:HD_LNK_ARGS
$sc.WorkingDirectory = $env:HD_LNK_WORKDIR
$sc.IconLocation = $chosenIcon
$sc.Save()
"#;

        let ico_dst_str = icon_path
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ico_src_str = convert_src_path
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", ps_script])
            .env("HD_LNK_PATH", &lnk_path)
            .env("HD_LNK_TARGET", target_exe)
            .env("HD_LNK_ARGS", args)
            .env("HD_LNK_WORKDIR", work_dir)
            .env("HD_ICO_DST", &ico_dst_str)
            .env("HD_ICO_SRC", &ico_src_str)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Не удалось запустить PowerShell: {e}"))?;

        if !status.status.success() {
            let err = String::from_utf8_lossy(&status.stderr);
            return Err(format!("Ошибка создания ярлыка: {}", err.trim()));
        }
        // Prompt Explorer to refresh shortcut icon thumbnail without requiring manual F5.
        unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()) };
        Ok(lnk_path)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{RunningProcessMatch, WinAdapterIp};
    use std::path::{Path, PathBuf};

    pub fn proc_usage_raw(_pid: u32) -> Option<(u64, f64)> { None }
    pub fn win_cpu_limit(_pid: u32, _limit_pct: u32) -> Option<usize> { None }
    pub fn win_cpu_limit_update(_handle: usize, _limit_pct: u32) -> bool { false }
    pub fn win_close_handle(_handle: usize) {}
    pub fn win_affinity_limit(_pid: u32, _cores_want: u32) -> bool { false }
    pub fn loaded_webview2_loader_path() -> Option<String> { None }
    pub fn is_any_process_running(_exe_names_lower: &[&str]) -> bool { false }
    pub fn find_running_processes(_exact_lower: &[&str], _prefixes_lower: &[&str]) -> Vec<RunningProcessMatch> {
        Vec::new()
    }
    pub fn win_service_image_path(_service_name: &str) -> Option<PathBuf> { None }
    pub fn win_find_install_dirs(_direct_reg_paths: &[&str], _uninstall_keywords_lower: &[&str]) -> Vec<PathBuf> {
        Vec::new()
    }
    pub fn win_radmin_power_on() -> Option<bool> { None }
    pub fn win_list_adapter_ips() -> Vec<WinAdapterIp> { Vec::new() }
    pub fn create_desktop_shortcut(
        _name: &str,
        _target_exe: &Path,
        _args: &str,
        _work_dir: &Path,
        _icon_path: Option<&Path>,
        _convert_src_path: Option<&Path>,
    ) -> Result<PathBuf, String> {
        Err("Ярлыки рабочего стола поддерживаются только на Windows".to_owned())
    }
}

pub use imp::*;
