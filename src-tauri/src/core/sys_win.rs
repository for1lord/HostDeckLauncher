#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::mem::size_of;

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

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(desired_access: Dword, inherit_handles: Bool, process_id: Dword) -> Handle;
        fn CloseHandle(object: Handle) -> Bool;
        fn CreateToolhelp32Snapshot(flags: Dword, pid: Dword) -> Handle;
        fn Process32FirstW(snapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
        fn Process32NextW(snapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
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
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return false;
            }
            let mut pe: ProcessEntry32W = std::mem::zeroed();
            pe.dw_size = size_of::<ProcessEntry32W>() as Dword;
            let mut ok = Process32FirstW(snap, &mut pe);
            let mut found = false;
            while ok != 0 {
                let end = pe
                    .sz_exe_file
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.sz_exe_file.len());
                let name = String::from_utf16_lossy(&pe.sz_exe_file[..end]).to_ascii_lowercase();
                if exe_names_lower.iter().any(|&w| name == w) {
                    found = true;
                    break;
                }
                ok = Process32NextW(snap, &mut pe);
            }
            CloseHandle(snap);
            found
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn proc_usage_raw(_pid: u32) -> Option<(u64, f64)> { None }
    pub fn win_cpu_limit(_pid: u32, _limit_pct: u32) -> Option<usize> { None }
    pub fn win_cpu_limit_update(_handle: usize, _limit_pct: u32) -> bool { false }
    pub fn win_close_handle(_handle: usize) {}
    pub fn win_affinity_limit(_pid: u32, _cores_want: u32) -> bool { false }
    pub fn loaded_webview2_loader_path() -> Option<String> { None }
    pub fn is_any_process_running(_exe_names_lower: &[&str]) -> bool { false }
}

pub use imp::*;
