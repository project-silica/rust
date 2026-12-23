use crate::spec::{
    Cc, FramePointer, LinkOutputKind, LinkSelfContainedDefault, LinkerFlavor, Lld, Os,
    PanicStrategy, RelocModel, StackProbeType, TargetOptions, crt_objects, cvs,
};

pub(crate) fn opts() -> TargetOptions {
    let pre_link_args = TargetOptions::link_args(
        LinkerFlavor::Gnu(Cc::No, Lld::No),
        &[
            "-z",
            "max-page-size=4096",
            "-z",
            "separate-loadable-segments",
            "-z",
            "now",
            "--eh-frame-hdr",
        ],
    );

    let pre_link_objects = crt_objects::new(&[
        (LinkOutputKind::StaticNoPicExe, &["crt1.o", "crti.o"]),
        (LinkOutputKind::StaticPicExe, &["rcrt1.o", "crti.o"]),
        (LinkOutputKind::DynamicNoPicExe, &["Scrt1.o", "crti.o"]),
        (LinkOutputKind::DynamicPicExe, &["Scrt1.o", "crti.o"]),
        (LinkOutputKind::DynamicDylib, &["crti.o"]),
        (LinkOutputKind::StaticDylib, &["crti.o"]),
    ]);

    let post_link_objects = crt_objects::new(&[
        (LinkOutputKind::StaticNoPicExe, &["crtn.o"]),
        (LinkOutputKind::StaticPicExe, &["crtn.o"]),
        (LinkOutputKind::DynamicNoPicExe, &["crtn.o"]),
        (LinkOutputKind::DynamicPicExe, &["crtn.o"]),
        (LinkOutputKind::DynamicDylib, &["crtn.o"]),
        (LinkOutputKind::StaticDylib, &["crtn.o"]),
    ]);

    TargetOptions {
        os: Os::Silica,
        vendor: "projectsilica".into(),
        families: cvs![],
        linker: Some("rust-lld".into()),
        linker_flavor: LinkerFlavor::Gnu(Cc::No, Lld::Yes),
        link_self_contained: LinkSelfContainedDefault::True,
        executables: true,
        dynamic_linking: true,
        position_independent_executables: true,
        static_position_independent_executables: true,
        relocation_model: RelocModel::Pic,
        has_thread_local: true,
        panic_strategy: PanicStrategy::Unwind,
        frame_pointer: FramePointer::NonLeaf,
        stack_probes: StackProbeType::Inline,
        main_needs_argc_argv: true,
        crt_static_default: true,
        crt_static_respected: true,
        pre_link_args,
        pre_link_objects_self_contained: pre_link_objects.clone(),
        post_link_objects_self_contained: post_link_objects.clone(),
        pre_link_objects,
        post_link_objects,
        ..Default::default()
    }
}
