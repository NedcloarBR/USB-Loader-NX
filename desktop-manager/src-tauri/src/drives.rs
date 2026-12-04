//! External drives only: the ones on USB (or a card reader), where the console reads games from. A USB hard drive is
//! a "fixed" disk for Windows, so the bus is asked instead of the removable flag.

use serde::Serialize;
use sysinfo::Disk;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    /// What the drive is called in the picker: "E:" on Windows (and for a Windows drive under WSL), the mount folder
    /// elsewhere.
    name: String,
    label: String,
    path: String,
    file_system: String,
    /// "MBR" or "GPT", when the system says.
    partition_style: Option<&'static str>,
    total: u64,
    available: u64,
}

/// What the system says about a volume's disk.
#[derive(Default)]
struct DiskInfo {
    external: bool,
    partition_style: Option<&'static str>,
}

pub fn external_drives() -> Vec<Drive> {
    #[cfg(target_os = "linux")]
    wsl::forget();
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut drives: Vec<Drive> = disks
        .list()
        .iter()
        .filter(|d| d.total_space() > 0)
        .filter_map(|d| {
            let info = disk_info(d);
            info.external.then(|| Drive {
                name: name(d),
                label: label(d),
                path: d.mount_point().to_string_lossy().into_owned(),
                file_system: file_system(d),
                partition_style: info.partition_style,
                total: d.total_space(),
                available: d.available_space(),
            })
        })
        .collect();
    drives.sort_by(|a, b| a.path.cmp(&b.path));
    drives.dedup_by(|a, b| a.path == b.path);
    drives
}

/// File system of the drive holding `path`, as the system names it ("exFAT", "FAT32", "vfat"…).
pub fn file_system_of(path: &std::path::Path) -> Option<String> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(file_system)
}

/// Free space where `path` is, on any disk (the PC's own too): the longest mount point it starts with.
pub fn free_space_any(path: &std::path::Path) -> Option<u64> {
    #[cfg(windows)]
    {
        windows_free_space(path)
    }
    #[cfg(not(windows))]
    {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        free_space(&path)
    }
}

/// Windows answers for any folder; a canonical path (`\\?\C:\…`) would not match sysinfo's `C:\`.
#[cfg(windows)]
fn windows_free_space(path: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut available = 0u64;
    // SAFETY: `wide` is a NUL-terminated path; the other outputs may be null.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

/// Free space of the drive holding `path` (the longest mount point it starts with).
pub fn free_space(path: &std::path::Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(Disk::available_space)
}

fn name(disk: &Disk) -> String {
    let mount = disk.mount_point().to_string_lossy();
    #[cfg(target_os = "linux")]
    if let Some(letter) = wsl_letter(&disk.name().to_string_lossy()) {
        return format!("{}:", letter.to_ascii_uppercase());
    }
    mount.trim_end_matches(['\\', '/']).to_owned()
}

/// The volume label on Windows; elsewhere sysinfo gives the device (/dev/sdb1), so the mount folder's name.
fn label(disk: &Disk) -> String {
    if cfg!(windows) {
        return disk.name().to_string_lossy().into_owned();
    }
    #[cfg(target_os = "linux")]
    if let Some(volume) = wsl_letter(&disk.name().to_string_lossy()).and_then(wsl::volume) {
        return volume.label;
    }
    disk.mount_point()
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(windows)]
fn disk_info(disk: &Disk) -> DiskInfo {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    const IOCTL_DISK_GET_PARTITION_INFO_EX: u32 = 0x0007_0048;
    // STORAGE_BUS_TYPE: USB, SD and MMC (card readers).
    const EXTERNAL_BUSES: [u32; 3] = [0x07, 0x0C, 0x0D];

    let fallback = DiskInfo {
        external: disk.is_removable(),
        partition_style: None,
    };
    // Only drive letters ("E:\"); a volume mounted in a folder is left out.
    let mount = disk.mount_point().to_string_lossy();
    let Some(letter) = mount.strip_suffix(":\\").filter(|l| l.len() == 1) else {
        return fallback;
    };
    let device: Vec<u16> = format!(r"\\.\{letter}:")
        .encode_utf16()
        .chain([0])
        .collect();

    // SAFETY: plain Win32 calls with buffers that outlive them; the handle is closed before returning.
    unsafe {
        let handle = CreateFileW(
            device.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return fallback;
        }
        let ioctl = |code: u32, input: &[u32], output: &mut [u8]| -> u32 {
            let mut returned = 0u32;
            let ok = DeviceIoControl(
                handle,
                code,
                input.as_ptr().cast(),
                std::mem::size_of_val(input) as u32,
                output.as_mut_ptr().cast(),
                output.len() as u32,
                &mut returned,
                std::ptr::null_mut(),
            );
            if ok == 0 { 0 } else { returned }
        };
        // STORAGE_PROPERTY_QUERY (StorageDeviceProperty, PropertyStandardQuery) → STORAGE_DEVICE_DESCRIPTOR, whose
        // BusType is the u32 at 28.
        let mut descriptor = [0u8; 1024];
        let external = if ioctl(IOCTL_STORAGE_QUERY_PROPERTY, &[0, 0, 0], &mut descriptor) >= 32 {
            EXTERNAL_BUSES.contains(&u32::from_le_bytes(
                descriptor[28..32].try_into().expect("4 bytes"),
            ))
        } else {
            disk.is_removable()
        };
        // PARTITION_INFORMATION_EX: PartitionStyle (0 MBR, 1 GPT) is the first u32.
        let mut partition = [0u8; 256];
        let partition_style = if ioctl(IOCTL_DISK_GET_PARTITION_INFO_EX, &[], &mut partition) >= 4 {
            match u32::from_le_bytes(partition[..4].try_into().expect("4 bytes")) {
                0 => Some("MBR"),
                1 => Some("GPT"),
                _ => None,
            }
        } else {
            None
        };
        CloseHandle(handle);
        DiskInfo {
            external,
            partition_style,
        }
    }
}

/// Linux: a USB drive's block device sits under the USB controller in sysfs ("/devices/.../usb2/..."); udev keeps the
/// partition table type of the disk (ID_PART_TABLE_TYPE) for each of its partitions. Under WSL the Windows drives are
/// 9p mounts ("F:\\" on /mnt/f) with no device behind them, so Windows is asked instead.
#[cfg(target_os = "linux")]
fn disk_info(disk: &Disk) -> DiskInfo {
    let device = disk.name().to_string_lossy();
    if let Some(letter) = wsl_letter(&device) {
        return wsl::volume(letter).map_or_else(DiskInfo::default, |v| DiskInfo {
            external: v.external,
            partition_style: v.partition_style,
        });
    }
    let Some(name) = device.strip_prefix("/dev/") else {
        return DiskInfo::default();
    };
    let external = std::fs::canonicalize(format!("/sys/class/block/{name}"))
        .is_ok_and(|p| p.to_string_lossy().contains("/usb"))
        || disk.is_removable();
    let partition_style = std::fs::read_to_string(format!("/sys/class/block/{name}/dev"))
        .ok()
        .and_then(|numbers| {
            std::fs::read_to_string(format!("/run/udev/data/b{}", numbers.trim())).ok()
        })
        .and_then(|data| {
            data.lines()
                .find_map(|line| match line.strip_prefix("E:ID_PART_TABLE_TYPE=")? {
                    "dos" => Some("MBR"),
                    "gpt" => Some("GPT"),
                    _ => None,
                })
        });
    DiskInfo {
        external,
        partition_style,
    }
}

/// The drive letter of a WSL mount of a Windows drive: "F:\\" when WSL mounted it, "F:" when mounted by hand.
#[cfg(target_os = "linux")]
fn wsl_letter(device: &str) -> Option<&str> {
    device
        .trim_end_matches('\\')
        .strip_suffix(':')
        .filter(|l| l.len() == 1)
}

/// The file system Windows reports for a WSL mount of one of its drives (sysinfo only sees "9p").
#[cfg(target_os = "linux")]
fn file_system(disk: &Disk) -> String {
    let device = disk.name().to_string_lossy();
    wsl_letter(&device)
        .and_then(wsl::volume)
        .map(|v| v.file_system)
        .unwrap_or_else(|| disk.file_system().to_string_lossy().into_owned())
}

#[cfg(not(target_os = "linux"))]
fn file_system(disk: &Disk) -> String {
    disk.file_system().to_string_lossy().into_owned()
}

/// Development under WSL: the Windows drives as Windows sees them, asked once through powershell.exe.
#[cfg(target_os = "linux")]
mod wsl {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    #[derive(Clone, serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Raw {
        letter: String,
        bus: String,
        style: String,
        file_system: Option<String>,
        label: Option<String>,
    }

    #[derive(Clone)]
    pub struct Volume {
        pub external: bool,
        pub partition_style: Option<&'static str>,
        pub file_system: String,
        pub label: String,
    }

    const QUERY: &str = "Get-Partition | Where-Object DriveLetter | ForEach-Object { $d = Get-Disk -Number $_.DiskNumber; \
        $v = Get-Volume -DriveLetter $_.DriveLetter; [pscustomobject]@{ Letter = [string]$_.DriveLetter; \
        Bus = [string]$d.BusType; Style = [string]$d.PartitionStyle; FileSystem = $v.FileSystem; Label = $v.FileSystemLabel } } | ConvertTo-Json";

    fn volumes() -> HashMap<String, Volume> {
        let is_wsl = std::fs::read_to_string("/proc/version")
            .is_ok_and(|v| v.to_lowercase().contains("microsoft"));
        if !is_wsl {
            return HashMap::new();
        }
        let Ok(output) = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", QUERY])
            .output()
        else {
            return HashMap::new();
        };
        let text = String::from_utf8_lossy(&output.stdout);
        // One volume is an object, several an array.
        let raw: Vec<Raw> = serde_json::from_str(&text)
            .or_else(|_| serde_json::from_str(&text).map(|one: Raw| vec![one]))
            .unwrap_or_default();
        raw.into_iter()
            .map(|r| {
                let volume = Volume {
                    external: matches!(r.bus.as_str(), "USB" | "SD" | "MMC"),
                    partition_style: match r.style.as_str() {
                        "MBR" => Some("MBR"),
                        "GPT" => Some("GPT"),
                        _ => None,
                    },
                    file_system: r.file_system.unwrap_or_default(),
                    label: r.label.unwrap_or_default(),
                };
                (r.letter.to_ascii_uppercase(), volume)
            })
            .collect()
    }

    /// powershell.exe takes a second or more, so Windows is asked once and again only when the drives are listed
    /// ("Refresh"), or after a minute.
    static VOLUMES: Mutex<Option<(Instant, HashMap<String, Volume>)>> = Mutex::new(None);

    pub fn forget() {
        if let Ok(mut cached) = VOLUMES.lock() {
            *cached = None;
        }
    }

    pub fn volume(letter: &str) -> Option<Volume> {
        let mut cached = VOLUMES.lock().ok()?;
        if cached
            .as_ref()
            .is_none_or(|(when, _)| when.elapsed() > Duration::from_secs(60))
        {
            *cached = Some((Instant::now(), volumes()));
        }
        cached
            .as_ref()?
            .1
            .get(&letter.to_ascii_uppercase())
            .cloned()
    }
}

/// External volumes mount in /Volumes; the system's own are elsewhere.
#[cfg(target_os = "macos")]
fn disk_info(disk: &Disk) -> DiskInfo {
    DiskInfo {
        external: disk.is_removable() || disk.mount_point().starts_with("/Volumes"),
        partition_style: None,
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn disk_info(disk: &Disk) -> DiskInfo {
    DiskInfo {
        external: disk.is_removable(),
        partition_style: None,
    }
}
