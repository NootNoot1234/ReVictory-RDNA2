//! Architecture-specific wave policy, independent of the Windows host probe.
/// Cache ABI shared by the translator, packed store and pipeline libraries.
pub const CACHE_ABI: &[u8] = b"ReVictory-RDNA2/cache-v3";

use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum GpuArchitecture {
    Unknown = 0,
    Rdna2 = 2,
    Rdna3 = 3,
}

impl GpuArchitecture {
    /// DXGI supplies PCI IDs, not an AMD ISA name. Unknown IDs fail closed.
    pub const fn from_pci(vendor: u32, device: u32) -> Self {
        if vendor != 0x1002 {
            return Self::Unknown;
        }
        match device {
            0x73a0..=0x743f => Self::Rdna2,
            // Navi 31, 32 and 33 desktop PCI IDs (gfx1100/1101/1102).
            0x7448 | 0x744c | 0x745e | 0x747e | 0x7480 | 0x7483 | 0x7489 => Self::Rdna3,
            _ => Self::Unknown,
        }
    }

    pub fn from_gfx(gfx: &str) -> Self {
        match gfx.trim() {
            "gfx1030" | "gfx1031" | "gfx1032" | "gfx1033" | "gfx1034" | "gfx1035" | "gfx1036" => Self::Rdna2,
            "gfx1100" | "gfx1101" | "gfx1102" | "gfx1103" => Self::Rdna3,
            _ => Self::Unknown,
        }
    }

    /// Guest VGPR allocation is a pressure proxy, NOT a driver ISA register
    /// count or spill measurement. On RDNA2, prefer Wave32 for light
    /// compute (<64 guest VGPRs) and native Wave64 for higher pressure.
    /// No native-Wave64 relaxation may introduce LDS exchange, barriers,
    /// or cross-half communication.
    pub const fn relax_wave32(self, vgprs: u16, lds_dwords: u32, crosses: bool) -> bool {
        if crosses || lds_dwords != 0 {
            return false;
        }
        match self {
            Self::Rdna2 => vgprs < 64,
            Self::Rdna3 => true,
            Self::Unknown => false,
        }
    }
    /// Structural complexity is a conservative proxy, not occupancy data.
    /// Do not relax complex RDNA2 control flow just because VGPRs are low.
    pub const fn relax_program(self, vgprs: u16, lds: u32, crosses: bool, blocks: usize) -> bool {
        self.relax_wave32(vgprs, lds, crosses)
            && (!matches!(self, Self::Rdna2) || blocks <= 32)
    }
}

static ARCH: AtomicU32 = AtomicU32::new(0);

/// Set before translation workers or cache lookups start, from the actual device.
pub fn set_host_architecture(arch: GpuArchitecture) {
    ARCH.store(arch as u32, Ordering::Relaxed);
}

/// An offline ISA hint must never override an identified physical adapter.
/// Otherwise a stale gfx1100 environment on Navi 21 silently enables the
/// RDNA3 low-VGPR relaxation policy and selects the wrong cache namespace.
fn architecture_for(detected: GpuArchitecture, offline: Option<&str>) -> GpuArchitecture {
    if detected != GpuArchitecture::Unknown { return detected; }
    offline.map(GpuArchitecture::from_gfx).unwrap_or(GpuArchitecture::Unknown)
}

/// The detected architecture wins. VICTORY_GPU_ARCH is only a hint when
/// there is no identified host; unknown hints keep relaxation disabled.
pub fn host_architecture() -> GpuArchitecture {
    let detected = match ARCH.load(Ordering::Relaxed) {
        2 => GpuArchitecture::Rdna2,
        3 => GpuArchitecture::Rdna3,
        _ => GpuArchitecture::Unknown,
    };
    if detected != GpuArchitecture::Unknown { return detected; }
    architecture_for(detected, std::env::var("VICTORY_GPU_ARCH").ok().as_deref())
}

/// Shared by online/offline shader caches. Bump when thresholds change.
pub fn wave_policy_key() -> [u8; 8] {
    policy_key(host_architecture(), super::wave32_relax())
}

fn policy_key(arch: GpuArchitecture, enabled: bool) -> [u8; 8] {
    // Revision 4 changes RDNA2's pressure direction and adds a CFG gate.
    // Other architectures retain their existing namespace/output policy.
    let revision = if arch == GpuArchitecture::Rdna2 { 4 } else { 3 };
    [b'R', b'D', b'N', b'A', revision, arch as u8, 64, u8::from(enabled)]
}

#[cfg(test)]
mod tests {
    use super::GpuArchitecture::*;
    use super::GpuArchitecture;

    #[test]
    fn offline_hint_cannot_spoof_a_detected_rdna2_device() {
        assert_eq!(super::architecture_for(Rdna2, Some("gfx1100")), Rdna2);
        assert_eq!(super::architecture_for(Rdna2, Some("invalid")), Rdna2);
        assert_eq!(super::architecture_for(Rdna3, Some("gfx1030")), Rdna3);
        assert_eq!(super::architecture_for(Unknown, Some("gfx1030")), Rdna2);
        assert_eq!(super::architecture_for(Unknown, Some("invalid")), Unknown);
        assert_eq!(super::architecture_for(Unknown, None), Unknown);
    }

    #[test]
    fn detects_pci_and_isa_without_confusing_vendors() {
        for id in [0x73a0, 0x73bf, 0x73df, 0x73ff, 0x743f] {
            assert_eq!(GpuArchitecture::from_pci(0x1002, id), Rdna2);
        }
        for id in [0x744c, 0x747e, 0x7480] {
            assert_eq!(GpuArchitecture::from_pci(0x1002, id), Rdna3);
        }
        assert_eq!(GpuArchitecture::from_pci(0x10de, 0x73bf), Unknown);
        assert_eq!(GpuArchitecture::from_pci(0x1002, 0x73), Unknown);
        for n in 0..=6 {
            assert_eq!(GpuArchitecture::from_gfx(&format!("gfx103{n}")), Rdna2);
        }
        assert_eq!(GpuArchitecture::from_gfx("gfx1100"), Rdna3);
        assert_eq!(GpuArchitecture::from_gfx("gfx1200"), Unknown);
    }

    #[test]
    fn cache_policy_isolates_architectures_and_relaxation() {
        assert_eq!(super::policy_key(Rdna2, true), [0x52, 0x44, 0x4e, 0x41, 4, 2, 64, 1]);
        assert_ne!(super::policy_key(Rdna2, true), super::policy_key(Rdna3, true));
        assert_ne!(super::policy_key(Rdna2, true), super::policy_key(Rdna2, false));
        assert_ne!(super::policy_key(Rdna2, false), super::policy_key(Unknown, false));
    }

    #[test]
    fn rdna2_pressure_threshold_and_native_wave64_safety() {
        assert!(Rdna2.relax_wave32(63, 0, false));
        assert!(!Rdna2.relax_wave32(64, 0, false));
        assert!(!Rdna2.relax_wave32(256, 0, false));
        assert!(Rdna2.relax_program(32, 0, false, 32));
        assert!(!Rdna2.relax_program(32, 0, false, 33));
        assert!(!Rdna2.relax_program(32, 1, false, 1));
        assert!(!Rdna2.relax_program(32, 0, true, 1));
        assert!(Rdna3.relax_program(32, 0, false, 128));
        assert!(Rdna3.relax_wave32(32, 0, false));
        for arch in [Unknown, Rdna2, Rdna3] {
            assert!(!arch.relax_wave32(256, 1, false));
            assert!(!arch.relax_wave32(256, 0, true));
        }
        assert!(!Unknown.relax_wave32(256, 0, false));
    }
}
