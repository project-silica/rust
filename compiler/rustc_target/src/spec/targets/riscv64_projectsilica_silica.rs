use std::borrow::Cow;

use crate::spec::{
    Arch, CodeModel, LlvmAbi, SplitDebuginfo, StdCrate, StdSupport, Target, TargetMetadata,
    TargetOptions, base,
};

pub(crate) fn target() -> Target {
    Target {
        llvm_target: "riscv64-projectsilica-silica".into(),
        metadata: TargetMetadata {
            description: Some("RISC-V 64 Silica (RV64GC, LP64D)".into()),
            tier: Some(3),
            host_tools: Some(false),
            std: Some(false),
            standard_library_support: StdSupport::from_crate(StdCrate::Core),
        },
        pointer_width: 64,
        data_layout: "e-m:e-p:64:64-i64:64-i128:128-n32:64-S128".into(),
        arch: Arch::RiscV64,
        options: TargetOptions {
            code_model: Some(CodeModel::Medium),
            cpu: "generic-rv64".into(),
            features: "+m,+a,+f,+d,+c,+zicsr,+zifencei,+relax".into(),
            llvm_abiname: LlvmAbi::Lp64d,
            max_atomic_width: Some(64),
            supported_split_debuginfo: Cow::Borrowed(&[SplitDebuginfo::Off]),
            ..base::silica::opts()
        },
    }
}
