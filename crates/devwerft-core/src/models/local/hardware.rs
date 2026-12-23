//! Was der Rechner kann: Grafikspeicher, Arbeitsspeicher und freier Platz.
//! Alles wird nur gelesen, nichts verlässt den Rechner.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ecc::CommandRunner;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gpu {
    pub name: String,
    /// Grafikspeicher in Byte.
    pub memory: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hardware {
    /// Arbeitsspeicher in Byte, 0: unbekannt.
    pub ram: u64,
    #[serde(default)]
    pub gpus: Vec<Gpu>,
    /// Apple-Chip: Grafik und Programme teilen sich den Arbeitsspeicher.
    #[serde(default)]
    pub shared_memory: bool,
}

impl Hardware {
    pub fn read<R: CommandRunner>(runner: &R) -> Self {
        let shared_memory = cfg!(all(target_os = "macos", target_arch = "aarch64"));
        Self {
            ram: ram(runner).unwrap_or(0),
            gpus: if shared_memory {
                Vec::new()
            } else {
                gpus(runner)
            },
            shared_memory,
        }
    }

    /// Speicher, in dem ein Modell schnell läuft. Mehrere Karten zählen
    /// zusammen, Ollama verteilt ein Modell auf sie.
    pub fn fast_memory(&self) -> u64 {
        if self.shared_memory {
            // macOS überlässt der Grafik nur einen Teil des Speichers, und
            // System, Editor und Browser brauchen auch noch Platz.
            let share = if self.ram <= 36 << 30 {
                self.ram / 3 * 2
            } else {
                self.ram / 4 * 3
            };
            return share.min(self.ram.saturating_sub(8 << 30));
        }
        self.gpus.iter().map(|g| g.memory).sum()
    }

    /// Speicher, in den ein Modell überhaupt passt, wenn auch langsam.
    pub fn any_memory(&self) -> u64 {
        if self.shared_memory {
            return self.fast_memory();
        }
        self.fast_memory() + self.ram / 5 * 4
    }
}

fn gpus<R: CommandRunner>(runner: &R) -> Vec<Gpu> {
    let nvidia = runner
        .run(
            "nvidia-smi",
            &[
                "--query-gpu=name,memory.total",
                "--format=csv,noheader,nounits",
            ],
        )
        .ok()
        .filter(|out| out.success)
        .map(|out| parse_nvidia(&out.stdout))
        .unwrap_or_default();
    if !nvidia.is_empty() {
        // Daneben sitzt oft ein kleiner Grafikteil im Prozessor, den Ollama
        // nicht mitbenutzt.
        return nvidia;
    }
    #[cfg(target_os = "linux")]
    {
        amd_linux(Path::new("/sys/class/drm"))
    }
    #[cfg(windows)]
    {
        runner
            .run(
                "reg",
                &[
                    "query",
                    r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
                    "/s",
                ],
            )
            .map(|out| parse_registry(&out.stdout))
            .unwrap_or_default()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    Vec::new()
}

/// Eine Zeile je Karte: `NVIDIA GeForce RTX 4090, 24564` (MiB).
fn parse_nvidia(text: &str) -> Vec<Gpu> {
    text.lines()
        .filter_map(|line| {
            let (name, memory) = line.rsplit_once(',')?;
            Some(Gpu {
                name: name.trim().to_string(),
                memory: memory.trim().parse::<u64>().ok()? << 20,
            })
        })
        .collect()
}

/// Der Treiber `amdgpu` nennt seinen Speicher im Dateisystem. Kleine Werte
/// gehören zu Grafikteilen im Prozessor.
#[cfg(target_os = "linux")]
fn amd_linux(root: &Path) -> Vec<Gpu> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let read = |path: std::path::PathBuf| {
        std::fs::read_to_string(path)
            .ok()
            .map(|text| text.trim().to_string())
    };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_prefix("card")
                .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
        })
        .filter_map(|entry| {
            let device = entry.path().join("device");
            Some(Gpu {
                memory: read(device.join("mem_info_vram_total"))?.parse().ok()?,
                name: read(device.join("product_name"))
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| "AMD Radeon".into()),
            })
        })
        .filter(|gpu| gpu.memory >= SMALLEST)
        .collect()
}

#[cfg(any(target_os = "linux", windows, test))]
const SMALLEST: u64 = 2 << 30;

/// Ausgabe von `reg query`: je Karte ein Abschnitt mit eingerückten Werten.
#[cfg(any(windows, test))]
fn parse_registry(text: &str) -> Vec<Gpu> {
    let mut found: Vec<Gpu> = Vec::new();
    let mut name = String::new();
    let mut memory = 0;
    for line in text.lines().chain(["HKEY_"]) {
        if line.starts_with("HKEY_") {
            if memory >= SMALLEST {
                let gpu = Gpu {
                    name: std::mem::take(&mut name),
                    memory,
                };
                // Alte Treiber hinterlassen Einträge derselben Karte.
                if !found.contains(&gpu) {
                    found.push(gpu);
                }
            }
            name.clear();
            memory = 0;
            continue;
        }
        let value = |kind: &str| {
            line.split_once(kind)
                .map(|(_, value)| value.trim().to_string())
        };
        let key = line.trim_start();
        if key.starts_with("DriverDesc ") {
            name = value("REG_SZ").unwrap_or_default();
        } else if key.starts_with("HardwareInformation.qwMemorySize ") {
            memory = value("REG_QWORD")
                .and_then(|v| u64::from_str_radix(v.trim_start_matches("0x"), 16).ok())
                .unwrap_or(0);
        }
    }
    found
}

#[cfg(target_os = "linux")]
fn ram<R: CommandRunner>(_runner: &R) -> Option<u64> {
    parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(target_os = "linux")]
fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    let kib: u64 = line.split_whitespace().next()?.parse().ok()?;
    Some(kib << 10)
}

#[cfg(target_os = "macos")]
fn ram<R: CommandRunner>(runner: &R) -> Option<u64> {
    let out = runner.run("sysctl", &["-n", "hw.memsize"]).ok()?;
    out.stdout.trim().parse().ok()
}

#[cfg(windows)]
fn ram<R: CommandRunner>(_runner: &R) -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `dwLength` nennt die richtige Größe, Windows füllt den Rest.
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullTotalPhys)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn ram<R: CommandRunner>(_runner: &R) -> Option<u64> {
    None
}

/// Freier Platz in Byte dort, wo `path` liegt oder entstehen wird.
pub fn free_space(path: &Path) -> Option<u64> {
    let place = path.ancestors().find(|p| p.exists())?;
    free(place)
}

#[cfg(unix)]
fn free(place: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let place = std::ffi::CString::new(place.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: Der Pfad endet mit Null, und bei Erfolg ist `stats` gefüllt.
    let stats = unsafe {
        if libc::statvfs(place.as_ptr(), stats.as_mut_ptr()) != 0 {
            return None;
        }
        stats.assume_init()
    };
    // Die Typen sind je nach System 32 oder 64 Bit breit.
    #[allow(clippy::unnecessary_cast)]
    let bytes = stats.f_bavail as u64 * stats.f_frsize as u64;
    Some(bytes)
}

#[cfg(windows)]
fn free(place: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = place.as_os_str().encode_wide().chain([0]).collect();
    let mut bytes = 0;
    // SAFETY: Der Pfad endet mit Null, die übrigen Zeiger dürfen leer sein.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut bytes,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(bytes)
}

/// Belegter Platz eines Ordners. Angefangene Downloads sind als große, noch
/// leere Dateien angelegt, unter Unix zählen deshalb die belegten Blöcke.
pub fn used_space(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| {
            // Verknüpfungen nicht folgen.
            let meta = entry.path().symlink_metadata().ok()?;
            Some(if meta.is_dir() {
                used_space(&entry.path())
            } else {
                size_on_disk(&meta)
            })
        })
        .sum()
}

#[cfg(unix)]
fn size_on_disk(meta: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::blocks(meta) * 512
}

#[cfg(not(unix))]
fn size_on_disk(meta: &std::fs::Metadata) -> u64 {
    meta.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liest_nvidia_karten() {
        let found = parse_nvidia("NVIDIA GeForce RTX 4090, 24564\nTesla, P4, 7680\nkaputt\n");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "NVIDIA GeForce RTX 4090");
        assert_eq!(found[0].memory, 24_564 << 20);
        assert_eq!(found[1].name, "Tesla, P4");
        // Ohne lesbare Zahl gibt es keine Karte.
        assert!(parse_nvidia("GB10, [N/A]").is_empty());
    }

    #[test]
    fn liest_windows_registrierung() {
        let text = r"
HKEY_LOCAL_MACHINE\SYSTEM\ControlSet001\Control\Class\{4d36e968}\0000
    DriverDesc    REG_SZ    AMD Radeon RX 7900 XTX
    HardwareInformation.AdapterString    REG_SZ    x
    HardwareInformation.qwMemorySize    REG_QWORD    0x5ff000000

HKEY_LOCAL_MACHINE\SYSTEM\ControlSet001\Control\Class\{4d36e968}\0001
    DriverDesc    REG_SZ    AMD Radeon(TM) Graphics
    HardwareInformation.qwMemorySize    REG_QWORD    0x20000000

HKEY_LOCAL_MACHINE\SYSTEM\ControlSet001\Control\Class\{4d36e968}\0002
    DriverDesc    REG_SZ    AMD Radeon RX 7900 XTX
    HardwareInformation.qwMemorySize    REG_QWORD    0x5ff000000
";
        let found = parse_registry(text);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].name, "AMD Radeon RX 7900 XTX");
        assert_eq!(found[0].memory, 0x5_ff00_0000);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn liest_amd_karten_und_arbeitsspeicher() {
        let dir = tempfile::tempdir().unwrap();
        for (card, memory) in [
            ("card0", "25753026560\n"),
            ("card1", "536870912\n"),
            ("card0-DP-1", "25753026560\n"),
        ] {
            let device = dir.path().join(card).join("device");
            std::fs::create_dir_all(&device).unwrap();
            std::fs::write(device.join("mem_info_vram_total"), memory).unwrap();
        }
        let found = amd_linux(dir.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].memory, 25_753_026_560);
        assert_eq!(
            parse_meminfo("MemFree: 1 kB\nMemTotal:       16384 kB\n"),
            Some(16_384 << 10)
        );
    }

    #[test]
    fn apple_chips_teilen_den_speicher() {
        let mac = |gib: u64| Hardware {
            ram: gib << 30,
            gpus: vec![],
            shared_memory: true,
        };
        assert!(mac(32).fast_memory() < 22 << 30);
        assert_eq!(mac(64).fast_memory(), 48 << 30);
        assert_eq!(mac(64).any_memory(), mac(64).fast_memory());
    }

    #[test]
    fn platz_auf_der_festplatte() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(&dir.path().join("gibt/es/nicht")).unwrap() > 0);
        std::fs::create_dir(dir.path().join("a")).unwrap();
        std::fs::write(dir.path().join("a/b"), vec![1; 100_000]).unwrap();
        assert!(used_space(dir.path()) >= 100_000);
    }
}
