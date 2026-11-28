//! Uso da CPU (Windows) e temperatura (registradores lidos pelo PawnIO).
//!
//! O calculo das temperaturas segue o LibreHardwareMonitor.

use std::arch::x86_64::__cpuid;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetSystemTimes, ReleaseMutex, WaitForSingleObject,
};

use super::pawnio::PawnIo;
use super::wide;
use crate::stats::{cpu_usage, to_byte, CpuTimes};

fn system_times() -> Option<CpuTimes> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    // SAFETY: os tres ponteiros apontam para variaveis locais validas.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    // O tempo de kernel do Windows ja inclui o ocioso.
    Some(CpuTimes {
        idle: ticks(idle),
        total: ticks(kernel) + ticks(user),
    })
}

pub struct Load {
    previous: Option<CpuTimes>,
}

impl Load {
    pub fn new() -> Self {
        Self {
            previous: system_times(),
        }
    }

    /// Uso medio desde a leitura anterior.
    pub fn read(&mut self) -> Option<u8> {
        let now = system_times();
        let before = std::mem::replace(&mut self.previous, now);
        cpu_usage(before?, now?)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Family {
    Amd,   // Ryzen/EPYC: familias 17h a 1Ah
    Intel, // familia 6
    Other,
}

struct CpuId {
    family: Family,
    name: String,
}

fn classify(vendor: &str, signature: u32) -> Family {
    let base = (signature >> 8) & 0xF;
    let family = if base == 0xF {
        base + ((signature >> 20) & 0xFF)
    } else {
        base
    };
    match (vendor, family) {
        ("AuthenticAMD", 0x17..=0x1A) => Family::Amd,
        ("GenuineIntel", 6) => Family::Intel,
        _ => Family::Other,
    }
}

#[allow(unused_unsafe)] // __cpuid e segura nas versoes recentes do Rust
fn identify() -> CpuId {
    let cpuid = |leaf| unsafe { __cpuid(leaf) };
    let text = |words: &[u32]| {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        String::from_utf8_lossy(&bytes)
            .trim_matches(['\0', ' '])
            .to_string()
    };

    let root = cpuid(0);
    let vendor = text(&[root.ebx, root.edx, root.ecx]);
    let family = classify(&vendor, cpuid(1).eax);
    let name = if cpuid(0x8000_0000).eax >= 0x8000_0004 {
        let words: Vec<u32> = (0x8000_0002..=0x8000_0004u32)
            .flat_map(|leaf| {
                let r = cpuid(leaf);
                [r.eax, r.ebx, r.ecx, r.edx]
            })
            .collect();
        text(&words)
    } else {
        vendor
    };
    CpuId { family, name }
}

/// Alguns modelos informam um valor deslocado em relacao a temperatura real.
fn amd_offset(name: &str) -> f64 {
    let has = |models: &[&str]| models.iter().any(|m| name.contains(m));
    if has(&["1600X", "1700X", "1800X"]) {
        -20.0
    } else if has(&["Threadripper 19", "Threadripper 29"]) {
        -27.0
    } else if has(&["2700X"]) {
        -10.0
    } else {
        0.0
    }
}

fn amd_temperature(register: u32, name: &str) -> Option<u8> {
    let mut degrees = f64::from(register >> 21) * 0.125;
    if register & 0x8_0000 != 0 {
        degrees -= 49.0;
    }
    plausible(degrees + amd_offset(name))
}

fn intel_temperature(target: u64, status: u64) -> Option<u8> {
    if status & 0x8000_0000 == 0 {
        return None; // leitura marcada como invalida
    }
    let limit = match (target >> 16) & 0xFF {
        0 => 100,
        limit => limit,
    };
    plausible(limit as f64 - ((status >> 16) & 0x7F) as f64)
}

fn plausible(degrees: f64) -> Option<u8> {
    (degrees > 0.0 && degrees < 150.0)
        .then(|| to_byte(degrees))
        .flatten()
}

/// Trava usada por programas de monitoramento para nao misturar acessos ao PCI.
struct PciLock(HANDLE);

impl PciLock {
    fn new() -> Self {
        let name = wide("Global\\Access_PCI");
        // SAFETY: nome terminado em zero; um identificador nulo e tratado no uso.
        Self(unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) })
    }

    fn with<T>(&self, action: impl FnOnce() -> T) -> Option<T> {
        if self.0.is_null() {
            return Some(action());
        }
        // SAFETY: identificador valido enquanto self existir.
        let wait = unsafe { WaitForSingleObject(self.0, 20) };
        if wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED {
            return None;
        }
        let result = action();
        // SAFETY: a trava foi obtida logo acima por esta thread.
        unsafe { ReleaseMutex(self.0) };
        Some(result)
    }
}

impl Drop for PciLock {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: fechado uma unica vez.
            unsafe { CloseHandle(self.0) };
        }
    }
}

enum Source {
    Amd(PawnIo, PciLock),
    Intel(PawnIo),
    Unavailable(String),
}

pub struct Temperature {
    cpu: CpuId,
    source: Source,
}

impl Temperature {
    pub fn new() -> Self {
        let cpu = identify();
        let source = match cpu.family {
            Family::Amd => PawnIo::load("AMDFamily17.bin")
                .map(|driver| Source::Amd(driver, PciLock::new())),
            Family::Intel => PawnIo::load("IntelMSR.bin").map(Source::Intel),
            Family::Other => Err("CPU sem suporte a leitura de temperatura".into()),
        }
        .unwrap_or_else(Source::Unavailable);
        Self { cpu, source }
    }

    pub fn cpu_name(&self) -> &str {
        &self.cpu.name
    }

    pub fn problem(&self) -> Option<String> {
        match &self.source {
            Source::Unavailable(reason) => Some(format!("temperatura da CPU: {reason}")),
            _ => None,
        }
    }

    pub fn read(&mut self) -> Option<u8> {
        match &self.source {
            Source::Amd(driver, lock) => {
                let register = lock.with(|| driver.execute("ioctl_read_smn", 0x0005_9800))??;
                amd_temperature(register as u32, &self.cpu.name)
            }
            Source::Intel(driver) => {
                let target = driver.execute("ioctl_read_msr", 0x1A2)?;
                let status = driver.execute("ioctl_read_msr", 0x1B1)?;
                intel_temperature(target, status)
            }
            Source::Unavailable(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_processors() {
        // 5500X3D: familia 19h (base Fh + estendida Ah)
        assert_eq!(classify("AuthenticAMD", 0x00A2_0F12), Family::Amd);
        assert_eq!(classify("GenuineIntel", 0x000B_0671), Family::Intel);
        assert_eq!(classify("AuthenticAMD", 0x0060_0F20), Family::Other); // FX (15h)
    }

    #[test]
    fn decodes_amd_temperature() {
        let register = 416 << 21; // 416 * 0,125 = 52 graus
        assert_eq!(amd_temperature(register, "AMD Ryzen 5 5500X3D"), Some(52));
        assert_eq!(amd_temperature(register, "AMD Ryzen 7 2700X"), Some(42));
        let shifted = (808 << 21) | 0x8_0000; // 101 - 49
        assert_eq!(amd_temperature(shifted, "AMD Ryzen 5 5600"), Some(52));
        assert_eq!(amd_temperature(0, "AMD Ryzen 5 5600"), None);
    }

    #[test]
    fn decodes_intel_temperature() {
        let target = 100 << 16;
        let status = 0x8000_0000 | (45 << 16);
        assert_eq!(intel_temperature(target, status), Some(55));
        assert_eq!(intel_temperature(target, 45 << 16), None);
        assert_eq!(intel_temperature(0, status), Some(55));
    }
}
