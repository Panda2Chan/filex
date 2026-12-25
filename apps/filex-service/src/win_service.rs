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
    StartServiceW, SC_MANAGER_ALL_ACCESS, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP,
    SERVICE_AUTO_START, SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SHUTDOWN,
    SERVICE_CONTROL_STOP, SERVICE_ERROR_NORMAL, SERVICE_RUNNING, SERVICE_START_PENDING,
    SERVICE_STATUS, SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_STOP_PENDING,
    SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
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

    // 若已存在旧版注册项，先安全停止并删除再重新注册，保证重装/升级后路径最新
    if let Ok(existing) =
        unsafe { OpenServiceW(scm, PCWSTR(svc_name.as_ptr()), SC_MANAGER_ALL_ACCESS) }
    {
        let mut status = SERVICE_STATUS::default();
        let _ = unsafe { ControlService(existing, SERVICE_CONTROL_STOP, &mut status) };
        std::thread::sleep(std::time::Duration::from_millis(450));
        let _ = unsafe { DeleteService(existing) };
        unsafe {
            let _ = CloseServiceHandle(existing);
        }
        std::thread::sleep(std::time::Duration::from_millis(450));
    }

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

    let service = match create_res {
        Ok(h) => h,
        Err(e) => {
            unsafe {
                let _ = CloseServiceHandle(scm);
            }
            return Err(anyhow!("注册 FileX 服务失败: {e}"));
        }
    };

    // 注册后立即启动服务，免去用户手动执行 sc start
    let start_res = unsafe { StartServiceW(service, None) };

    unsafe {
        let _ = CloseServiceHandle(service);
        let _ = CloseServiceHandle(scm);
    }

    if let Err(err) = start_res {
        tracing::warn!("服务已注册但立即启动返回异常（可能已在启动中）: {err}");
    }
    println!("已注册并启动 Windows 服务: {SERVICE_NAME}");
    Ok(())
}

/// 停止并卸载 Windows Service（若服务本来不存在则幂等返回成功）
pub fn uninstall_windows_service() -> Result<()> {
    let scm = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ALL_ACCESS) }
        .map_err(|e| anyhow!("打开 Windows SCM 失败（请使用管理员权限运行）: {e}"))?;

    let svc_name = to_wide_null(SERVICE_NAME);
    let service = unsafe { OpenServiceW(scm, PCWSTR(svc_name.as_ptr()), SC_MANAGER_ALL_ACCESS) };

    let service = match service {
        Ok(h) => h,
        Err(_) => {
            unsafe {
                let _ = CloseServiceHandle(scm);
            }
            println!("服务 {SERVICE_NAME} 未安装，无需卸载");
            return Ok(());
        }
    };

    let mut status = SERVICE_STATUS::default();
    let _ = unsafe { ControlService(service, SERVICE_CONTROL_STOP, &mut status) };
    std::thread::sleep(std::time::Duration::from_millis(500));
    let del_res = unsafe { DeleteService(service) };

    unsafe {
        let _ = CloseServiceHandle(service);
        let _ = CloseServiceHandle(scm);
    }

    del_res.map_err(|e| anyhow!("删除服务失败: {e}"))?;
    println!("已停止并彻底卸载 Windows 服务: {SERVICE_NAME}");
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
