cfg_select! {
    target_family = "unix" => {
        mod unix;
        use unix as imp;
    }
    target_os = "windows" => {
        mod windows;
        use windows as imp;
    }
    target_os = "uefi" => {
        mod uefi;
        use uefi as imp;
    }
    target_os = "silica" => {
        mod silica;
        use silica as imp;
    }
    target_os = "motor" => {
        mod motor;
        use motor as imp;
    }
    _ => {
        mod unsupported;
        use unsupported as imp;
    }
}

// This module is shared by all platforms, but nearly all platforms except for
// the "normal" UNIX ones leave some of this code unused.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod env;

pub use env::CommandEnvs;
#[unstable(feature = "command_resolved_envs", issue = "149070")]
pub use env::CommandResolvedEnvs;
#[cfg(target_os = "linux")]
pub use imp::PidFd;
pub use imp::{
    ChildPipe, Command, CommandArgs, EnvKey, ExitCode, ExitStatus, ExitStatusError, Process, Stdio,
    getpid,
};
#[cfg(target_family = "unix")]
pub use imp::{getegid, geteuid, getgid, getppid, getuid};

/// Drain both streams before waiting so a full pipe cannot stall the child.
pub fn collect_output(
    out: Option<ChildPipe>,
    err: Option<ChildPipe>,
) -> crate::io::Result<(Vec<u8>, Vec<u8>)> {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let result = match (out, err) {
        (None, None) => Ok(()),
        (Some(out), None) => out.read_to_end(&mut stdout).map(drop),
        (None, Some(err)) => err.read_to_end(&mut stderr).map(drop),
        (Some(out), Some(err)) => imp::read_output(out, &mut stdout, err, &mut stderr),
    };
    // A Silica peer can invalidate a shared ring. Return that I/O error
    // to the parent. Preserve the established behavior of the other ports.
    #[cfg(target_os = "silica")]
    result?;
    #[cfg(not(target_os = "silica"))]
    result.unwrap();
    Ok((stdout, stderr))
}

#[cfg(any(
    all(
        target_family = "unix",
        not(any(
            target_os = "espidf",
            target_os = "horizon",
            target_os = "vita",
            target_os = "nuttx",
            target_os = "l4re"
        ))
    ),
    target_os = "windows"
))]
pub fn output(cmd: &mut Command) -> crate::io::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
    let (mut process, mut pipes) = cmd.spawn(Stdio::MakePipe, false)?;

    drop(pipes.stdin.take());
    let (stdout, stderr) = collect_output(pipes.stdout.take(), pipes.stderr.take())?;

    let status = process.wait()?;
    Ok((status, stdout, stderr))
}

#[cfg(not(any(
    all(
        target_family = "unix",
        not(any(
            target_os = "espidf",
            target_os = "horizon",
            target_os = "vita",
            target_os = "nuttx",
            target_os = "l4re"
        ))
    ),
    target_os = "windows"
)))]
pub use imp::output;

#[cfg(not(target_os = "uefi"))]
pub fn status(cmd: &mut Command) -> crate::io::Result<ExitStatus> {
    let (mut process, mut pipes) = cmd.spawn(Stdio::Inherit, true)?;
    drop(pipes.stdin.take());
    process.wait()
}

#[cfg(target_os = "uefi")]
pub use imp::status;
