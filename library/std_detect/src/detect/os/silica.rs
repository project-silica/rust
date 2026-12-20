//! Use the kernel's intersection across online processors. Reading a local
//! core's ID registers would be incorrect after migration.
use crate::detect::{aarch64, cache};

pub(crate) fn detect_features() -> cache::Initializer {
    unsafe extern "C" {
        fn __silica_cpu_features(out: *mut u64);
    }
    let mut regs = [0u64; 4];
    // SAFETY: <silica/cpu.h> writes four words and retains no pointer.
    unsafe { __silica_cpu_features(regs.as_mut_ptr()) };
    let [isar0, isar1, pfr0, _pfr1] = regs;
    // MMFR2 is not published. Silica saves fixed-width SIMD state only,
    // so CPU support alone cannot authorize SVE.
    let fp_simd = pfr0 & 0x00ff_0000;
    let pfr = if (fp_simd >> 16) & 15 <= 1 && fp_simd >> 20 <= 1 {
        Some(fp_simd)
    } else {
        None
    };
    aarch64::parse_system_registers(isar0, isar1, 0, pfr)
}
