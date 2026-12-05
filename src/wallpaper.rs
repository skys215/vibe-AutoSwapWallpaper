use anyhow::{anyhow, Context, Result};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default)]
pub struct DisplayRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Debug)]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub rect: DisplayRect,
}

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows::core::HSTRING;
    use windows::Win32::{
        Foundation::{BOOL, LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
    };

    pub fn displays() -> Result<Vec<DisplayInfo>> {
        unsafe extern "system" fn callback(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            data: LPARAM,
        ) -> BOOL {
            let out = &mut *(data.0 as *mut Vec<DisplayInfo>);
            let mut info = MONITORINFOEXW {
                monitorInfo: windows::Win32::Graphics::Gdi::MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
                    ..Default::default()
                },
                szDevice: [0; 32],
            };
            if GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
                let end = info
                    .szDevice
                    .iter()
                    .position(|x| *x == 0)
                    .unwrap_or(info.szDevice.len());
                let name = OsString::from_wide(&info.szDevice[..end])
                    .to_string_lossy()
                    .into_owned();
                out.push(DisplayInfo {
                    id: name.clone(),
                    name,
                    rect: DisplayRect {
                        left: info.monitorInfo.rcMonitor.left,
                        top: info.monitorInfo.rcMonitor.top,
                        right: info.monitorInfo.rcMonitor.right,
                        bottom: info.monitorInfo.rcMonitor.bottom,
                    },
                });
            }
            BOOL(1)
        }
        let mut result = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(callback),
                LPARAM(&mut result as *mut _ as isize),
            );
        }
        Ok(result)
    }

    pub fn current(display_id: &str) -> Result<String> {
        let _com = ComApartment::new()?;
        let desktop = desktop()?;
        let monitor = monitor_path(&desktop, display_id)?;
        unsafe { owned_string(desktop.GetWallpaper(&HSTRING::from(monitor))?) }
    }

    struct ComApartment(bool);

    impl ComApartment {
        fn new() -> Result<Self> {
            use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
            let status = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if status == windows::Win32::Foundation::RPC_E_CHANGED_MODE {
                return Ok(Self(false));
            }
            status.ok().context("初始化壁纸 COM 服务失败")?;
            Ok(Self(true))
        }
    }

    impl Drop for ComApartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { windows::Win32::System::Com::CoUninitialize() };
            }
        }
    }

    fn desktop() -> Result<windows::Win32::UI::Shell::IDesktopWallpaper> {
        use windows::Win32::{
            System::Com::{CoCreateInstance, CLSCTX_ALL},
            UI::Shell::DesktopWallpaper,
        };
        unsafe {
            CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).context("创建壁纸服务失败")
        }
    }

    unsafe fn owned_string(value: windows::core::PWSTR) -> Result<String> {
        let result = value.to_string().context("读取壁纸服务字符串失败");
        windows::Win32::System::Com::CoTaskMemFree(Some(value.0.cast()));
        result
    }

    fn monitor_path(
        desktop: &windows::Win32::UI::Shell::IDesktopWallpaper,
        id: &str,
    ) -> Result<String> {
        use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
        let mut device_paths = Vec::new();
        unsafe {
            let mut index = 0;
            loop {
                let mut device = DISPLAY_DEVICEW {
                    cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                    ..Default::default()
                };
                if !EnumDisplayDevicesW(&HSTRING::from(id), index, &mut device, 1).as_bool() {
                    break;
                }
                let end = device
                    .DeviceID
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(device.DeviceID.len());
                device_paths.push(String::from_utf16_lossy(&device.DeviceID[..end]));
                index += 1;
            }
            for index in 0..desktop.GetMonitorDevicePathCount()? {
                let path = owned_string(desktop.GetMonitorDevicePathAt(index)?)?;
                if device_paths
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(&path))
                {
                    return Ok(path);
                }
            }
        }
        let target = displays()?
            .into_iter()
            .find(|d| d.id == id)
            .context("目标显示器已断开，请重新选择")?;
        unsafe {
            for index in 0..desktop.GetMonitorDevicePathCount()? {
                let path = owned_string(desktop.GetMonitorDevicePathAt(index)?)?;
                let rect = desktop.GetMonitorRECT(&HSTRING::from(&path))?;
                if rect.left == target.rect.left
                    && rect.top == target.rect.top
                    && rect.right == target.rect.right
                    && rect.bottom == target.rect.bottom
                {
                    return Ok(path);
                }
            }
        }
        Err(anyhow!("无法找到 {} 对应的壁纸设备路径", id))
    }

    pub fn set(display_id: &str, path: &Path) -> Result<()> {
        if !path.is_file() {
            return Err(anyhow!("图片文件不存在：{}", path.display()));
        }
        if displays()?.iter().any(|d| d.id == display_id) == false {
            return Err(anyhow!("目标显示器已断开"));
        }
        // IDesktopWallpaper::SetWallpaper is the Windows API for per-monitor wallpapers.
        set_monitor_wallpaper(display_id, path)?;
        Ok(())
    }

    pub fn diagnose(display_id: &str, path: &Path) -> String {
        let mut issues = Vec::new();
        if !path.is_file() {
            issues.push(format!("图片文件不存在：{}", path.display()));
        }
        if !displays()
            .unwrap_or_default()
            .iter()
            .any(|d| d.id == display_id)
        {
            issues.push(format!("目标显示器不可用：{}", display_id));
        }
        if path.is_file() && image::open(path).is_err() {
            issues.push("图片无法读取或格式不受支持".into());
        }
        if issues.is_empty() {
            "未发现明显问题。若壁纸仍未变化，请确认当前查看的是选中的显示器，并关闭 Windows 幻灯片或主题自动换壁纸。".into()
        } else {
            issues.join("；")
        }
    }

    fn set_monitor_wallpaper(display_id: &str, path: &Path) -> Result<()> {
        let path = std::path::absolute(path).context("解析图片绝对路径失败")?;
        let _com = ComApartment::new()?;
        let desktop = desktop()?;
        let monitor = HSTRING::from(monitor_path(&desktop, display_id)?);
        unsafe {
            desktop
                .SetWallpaper(&monitor, &HSTRING::from(path.as_os_str()))
                .context("设置指定显示器壁纸失败")?;
            let applied = owned_string(
                desktop
                    .GetWallpaper(&monitor)
                    .context("读取设置后的壁纸失败")?,
            )?;
            if std::fs::canonicalize(&applied).ok() != Some(std::fs::canonicalize(&path)?) {
                return Err(anyhow!(
                    "Windows 返回的壁纸路径未更新：{}（目标：{}）",
                    applied,
                    path.display()
                ));
            }
        }
        Ok(())
    }

    pub fn autostart(enabled: bool) -> Result<()> {
        use windows::{
            core::w,
            Win32::System::Registry::{
                RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY_CURRENT_USER, KEY_SET_VALUE,
                REG_OPTION_NON_VOLATILE, REG_SZ,
            },
        };
        let mut key = windows::Win32::System::Registry::HKEY::default();
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
            .ok()
            .context("打开开机启动注册表失败")?;
            let result = if enabled {
                let exe = std::env::current_exe()?;
                let value: Vec<u16> = format!("\"{}\"", exe.display())
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                RegSetValueExW(
                    key,
                    w!("AutoSwapWallpaper"),
                    0,
                    REG_SZ,
                    Some(std::slice::from_raw_parts(
                        value.as_ptr().cast(),
                        value.len() * 2,
                    )),
                )
                .ok()
            } else {
                let status = RegDeleteValueW(key, w!("AutoSwapWallpaper"));
                if status == windows::Win32::Foundation::WIN32_ERROR(2) {
                    Ok(())
                } else {
                    status.ok()
                }
            };
            let _ = windows::Win32::System::Registry::RegCloseKey(key);
            result.context("更新开机启动设置失败")?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn gdi_displays_resolve_to_wallpaper_device_paths() -> Result<()> {
            let _com = ComApartment::new()?;
            let desktop = desktop()?;
            let monitors = displays()?;
            assert!(!monitors.is_empty(), "测试需要交互式 Windows 桌面");
            for monitor in monitors {
                let path = monitor_path(&desktop, &monitor.id)?;
                assert_ne!(path, monitor.id);
                unsafe {
                    owned_string(desktop.GetWallpaper(&HSTRING::from(path))?)?;
                }
            }
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod macos_impl {
    use super::*;
    use std::process::Command;

    fn run(script: &str) -> Result<String> {
        let output = Command::new("osascript")
            .arg("-e")
            .arg(script)
            .output()
            .context("运行 macOS AppleScript 失败")?;
        if !output.status.success() {
            return Err(anyhow!(
                "macOS 操作失败：{}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    fn applescript_string(value: &str) -> String {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    }

    pub fn displays() -> Result<Vec<DisplayInfo>> {
        let count = run("tell application \"System Events\" to count of desktops")?
            .parse::<usize>()
            .context("无法读取 macOS 桌面数量")?;
        Ok((1..=count)
            .map(|index| DisplayInfo {
                id: format!("desktop-{index}"),
                name: format!("显示器 {index}"),
                rect: DisplayRect::default(),
            })
            .collect())
    }

    fn index(display_id: &str) -> Result<usize> {
        display_id
            .strip_prefix("desktop-")
            .and_then(|value| value.parse().ok())
            .filter(|value| *value > 0)
            .context("无效的 macOS 显示器编号")
    }

    pub fn current(display_id: &str) -> Result<String> {
        let index = index(display_id)?;
        run(&format!(
            "tell application \"System Events\" to get picture of desktop {index}"
        ))
    }

    pub fn set(display_id: &str, path: &Path) -> Result<()> {
        if !path.is_file() {
            return Err(anyhow!("图片文件不存在：{}", path.display()));
        }
        let index = index(display_id)?;
        let path = std::fs::canonicalize(path).context("解析图片绝对路径失败")?;
        let path = path.to_string_lossy();
        run(&format!(
            "tell application \"System Events\" to set picture of desktop {index} to POSIX file {}",
            applescript_string(&path)
        ))?;
        Ok(())
    }

    pub fn diagnose(display_id: &str, path: &Path) -> String {
        let mut issues = Vec::new();
        if !path.is_file() {
            issues.push(format!("图片文件不存在：{}", path.display()));
        }
        if index(display_id).is_err() {
            issues.push(format!("目标显示器不可用：{display_id}"));
        }
        if path.is_file() && image::open(path).is_err() {
            issues.push("图片无法读取或格式不受支持".into());
        }
        if issues.is_empty() {
            "未发现明显问题。请确认已在系统设置中允许 AutoSwapWallpaper 控制系统事件。".into()
        } else {
            issues.join("；")
        }
    }

    pub fn autostart(enabled: bool) -> Result<()> {
        let path = directories::BaseDirs::new()
            .context("无法找到用户目录")?
            .home_dir()
            .join("Library/LaunchAgents/com.autoswapwallpaper.plist");
        if enabled {
            let exe = std::env::current_exe()?.display().to_string();
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\"><plist version=\"1.0\"><dict><key>Label</key><string>com.autoswapwallpaper</string><key>ProgramArguments</key><array><string>{}</string></array><key>RunAtLoad</key><true/></dict></plist>",
                xml_escape(&exe)
            );
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, plist)?;
            let _ = Command::new("launchctl")
                .args(["load", path.to_str().unwrap_or_default()])
                .status();
        } else if path.exists() {
            let _ = Command::new("launchctl")
                .args(["unload", path.to_str().unwrap_or_default()])
                .status();
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    fn xml_escape(value: &str) -> String {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    pub fn confirm(title: &str, message: &str) -> bool {
        run(&format!(
            "display dialog {} with title {} buttons {{\"取消\", \"确定\"}} default button \"确定\"",
            applescript_string(message),
            applescript_string(title)
        ))
        .is_ok_and(|result| result.contains("确定"))
    }
}

#[cfg(not(windows))]
pub use macos_impl::{autostart, confirm, current, diagnose, displays, set};

#[cfg(windows)]
pub use windows_impl::{autostart, current, diagnose, displays, set};

#[cfg(windows)]
pub fn confirm(title: &str, message: &str) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONQUESTION, MB_YESNO};
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            &HSTRING::from(title),
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES
    }
}
