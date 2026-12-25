#![cfg(windows)]

//! Windows Service Control Manager (SCM) 托管与安装/卸载支持
//!
//! 让 `filex-service` 以 LocalSystem 权限随开机静默启动：
//! - 拥有直读 `\\.\C:` `$MFT` 与 `FSCTL_READ_USN_JOURNAL` 权限
//! - 普通权限的 `filex-desktop` 悬浮窗不再弹出任何 UAC 提示框

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::{anyhow, Result};
use tokio::sync::watch;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::NO_ERROR;
use windows::Win32::System::Services::{
    CloseServiceHandle, ControlService, CreateServiceW, DeleteService, OpenSCManagerW,
    OpenServiceW, RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW,
    SC_MANAGER_ALL_ACCESS, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_AUTO_START,
    SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP,
    SERVICE_ERROR_NORMAL, SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS,
    SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_TABLE_ENTRYW,
    SERVICE_WIN32_OWN_PROCESS,
};

pub const SERVICE_NAME: &str = "FileXIndexService";
pub const SERVICE_DISPLAY_NAME: &str = "FileX Local Index Service";

#[derive(Clone, Copy)]
struct SyncStatusHandle(SERVICE_STATUS_HANDLE);
unsafe impl Send for SyncStatusHandle {}
unsafe impl Sync for SyncStatusHandle {}

static SHUTDOWN_TX: OnceLock<watch::Sender<bool>> = OnceLock::new();
static STATUS_HANDLE: OnceLock<SyncStatusHandle> = OnceLock::new();
static SERVICE_ROOTS: OnceLock<Vec<PathBuf>> = OnceLock::new();
static SERVICE_ENDPOINT: OnceLock<String> = OnceLock::new();

/// 注册为开机自启 Windows Service（需要管理员终端执行一次）
pub fn install_windows_service(roots: &[PathBuf]) -> Result<()> {
    let exe_path = std::env::current_exe()?;
    let mut cmd_line = format!("\"{}\" service", exe_path.display());
    for root in roots {
        cmd_line.push_str(&format!(" --root \"{}\"", root.display()));
    }

    let scm = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ALL_ACCESS) }
        .map_err(|e| anyhow!("打开 Windows SCM 失败（请使用管理员权限运行）: {e}"))?;

    let svc_name = to_wide_null(SERVICE_NAME);
    let display_name = to_wide_null(SERVICE_DISPLAY_NAME);
    let bin_path = to_wide_null(&cmd_line);

    let create_res = unsafe {
        CreateServiceW(
            scm,
            PCWSTR(svc_name.as_ptr()),
            PCWSTR(display_name.as_ptr()),
            SC_MANAGER_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            PCWSTR(bin_path.as_ptr()),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(), // LocalSystem 账户
            PCWSTR::null(),
        )
    };

    unsafe {
        let _ = CloseServiceHandle(scm);
    }

    let service = create_res.map_err(|e| anyhow!("注册 FileX 服务失败: {e}"))?;
    unsafe {
        let _ = CloseServiceHandle(service);
    }

    println!("已注册 Windows 服务: {SERVICE_NAME}");
    println!("执行 `sc start {SERVICE_NAME}` 即可立即启动后台索引服务。");
    Ok(())
}

/// 停止并卸载 Windows Service
pub fn uninstall_windows_service() -> Result<()> {
    let scm = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ALL_ACCESS) }
        .map_err(|e| anyhow!("打开 Windows SCM 失败（请使用管理员权限运行）: {e}"))?;

    let svc_name = to_wide_null(SERVICE_NAME);
    let service = unsafe { OpenServiceW(scm, PCWSTR(svc_name.as_ptr()), SC_MANAGER_ALL_ACCESS) };

    let service = match service {
        Ok(h) => h,
        Err(e) => {
            unsafe {
                let _ = CloseServiceHandle(scm);
            }
            return Err(anyhow!("未找到服务 {SERVICE_NAME}: {e}"));
        }
    };

    let mut status = SERVICE_STATUS::default();
    let _ = unsafe { ControlService(service, SERVICE_CONTROL_STOP, &mut status) };
    let del_res = unsafe { DeleteService(service) };

    unsafe {
        let _ = CloseServiceHandle(service);
        let _ = CloseServiceHandle(scm);
    }

    del_res.map_err(|e| anyhow!("删除服务失败: {e}"))?;
    println!("已卸载 Windows 服务: {SERVICE_NAME}");
    Ok(())
}

/// 由 Windows SCM 调起的服务主入口
pub fn run_as_windows_service(roots: Vec<PathBuf>, endpoint: String) -> Result<()> {
    let _ = SERVICE_ROOTS.set(roots);
    let _ = SERVICE_ENDPOINT.set(endpoint);

    let mut name_wide = to_wide_null(SERVICE_NAME);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(name_wide.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];

    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }
        .map_err(|e| anyhow!("StartServiceCtrlDispatcherW 失败（请通过 SCM 启动服务）: {e}"))?;
    Ok(())
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut PWSTR) {
    let svc_name = to_wide_null(SERVICE_NAME);
    let Ok(handle) = RegisterServiceCtrlHandlerExW(
        PCWSTR(svc_name.as_ptr()),
        Some(service_ctrl_handler),
        None,
    ) else {
        return;
    };
    let _ = STATUS_HANDLE.set(SyncStatusHandle(handle));
    report_status(handle, SERVICE_START_PENDING, 0);

    let (tx, rx) = watch::channel(false);
    let _ = SHUTDOWN_TX.set(tx);

    let roots = SERVICE_ROOTS.get().cloned().unwrap_or_default();
    let endpoint = SERVICE_ENDPOINT
        .get()
        .cloned()
        .unwrap_or_else(|| filex_ipc::resolve_endpoint(None));

    if let Ok(rt) = tokio::runtime::Runtime::new() {
        report_status(handle, SERVICE_RUNNING, SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN);
        let _ = rt.block_on(crate::run_daemon(roots, endpoint, rx));
    }

    report_status(handle, SERVICE_STOPPED, 0);
}

unsafe extern "system" fn service_ctrl_handler(
    control: u32,
    _event_type: u32,
    _event_data: *mut std::ffi::c_void,
    _context: *mut std::ffi::c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            if let Some(h) = STATUS_HANDLE.get() {
                report_status(h.0, SERVICE_STOP_PENDING, 0);
            }
            if let Some(tx) = SHUTDOWN_TX.get() {
                let _ = tx.send(true);
            }
            NO_ERROR.0
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => NO_ERROR.0,
    }
}

fn report_status(
    handle: SERVICE_STATUS_HANDLE,
    current_state: windows::Win32::System::Services::SERVICE_STATUS_CURRENT_STATE,
    controls_accepted: u32,
) {
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: current_state,
        dwControlsAccepted: controls_accepted,
        dwWin32ExitCode: 0,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: 3000,
    };
    unsafe {
        let _ = SetServiceStatus(handle, &status);
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}
