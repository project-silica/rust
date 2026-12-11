use crate::spec::{
    Cc, FramePointer, LinkOutputKind, LinkSelfContainedDefault, LinkerFlavor, Lld, Os,
    PanicStrategy, RelocModel, StackProbeType, TargetOptions, TlsModel, crt_objects, cvs,
};

pub(crate) fn opts() -> TargetOptions {
    let pre_link_args = TargetOptions::link_args(
        LinkerFlavor::Gnu(Cc::No, Lld::No),
        &[
            "-static",
            "--image-base=0x400000",
            "-z",
            "max-page-size=4096",
            "-z",
            "separate-loadable-segments",
            "--eh-frame-hdr",
            "-e",
            "_start",
        ],
    );

    let late_link_args =
        TargetOptions::link_args(LinkerFlavor::Gnu(Cc::No, Lld::No), &["-Bstatic", "-lc"]);

    let pre_link_objects = crt_objects::new(&[
        (LinkOutputKind::StaticNoPicExe, &["crt1.o", "crti.o"]),
        (LinkOutputKind::StaticPicExe, &["crt1.o", "crti.o"]),
        (LinkOutputKind::DynamicNoPicExe, &["crt1.o", "crti.o"]),
        (LinkOutputKind::DynamicPicExe, &["crt1.o", "crti.o"]),
    ]);

    let post_link_objects = crt_objects::new(&[
        (LinkOutputKind::StaticNoPicExe, &["crtn.o"]),
        (LinkOutputKind::StaticPicExe, &["crtn.o"]),
        (LinkOutputKind::DynamicNoPicExe, &["crtn.o"]),
        (LinkOutputKind::DynamicPicExe, &["crtn.o"]),
    ]);

    TargetOptions {
        os: Os::Silica,
        families: cvs![],
        linker: Some("rust-lld".into()),
        linker_flavor: LinkerFlavor::Gnu(Cc::No, Lld::Yes),
        link_self_contained: LinkSelfContainedDefault::True,
        executables: true,
        dynamic_linking: false,
        position_independent_executables: false,
        relocation_model: RelocModel::Static,
        has_thread_local: true,
        tls_model: TlsModel::LocalExec,
        panic_strategy: PanicStrategy::Abort,
        frame_pointer: FramePointer::Always,
        stack_probes: StackProbeType::Inline,
        main_needs_argc_argv: true,
        crt_static_default: true,
        crt_static_respected: true,
        pre_link_args,
        late_link_args,
        pre_link_objects_self_contained: pre_link_objects.clone(),
        post_link_objects_self_contained: post_link_objects.clone(),
        pre_link_objects,
        post_link_objects,
        ..
    }
}
