use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::silica::process::{CommandExt, Image};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::thread;

use super::client::Client;
use super::server::{Dispatcher, Server};
use super::{BridgeConfig, Buffer};

const MEMORY_BITS: u8 = 27;

const STACK: usize = 2 << 20;

const EXPAND: u8 = 0;
const EXPAND_AND_SHOW_PANICS: u8 = 1;
const REQUEST: u8 = 2;
const REPLY: u8 = 3;
const EXPANDED: u8 = 4;

struct Head {
    kind: u8,
    index: u32,
}

impl Head {
    const SIZE: usize = 9;

    fn send(kind: u8, index: u32, bytes: &[u8], to: &mut impl Write) -> io::Result<()> {
        let len = u32::try_from(bytes.len()).map_err(|_| io::ErrorKind::FileTooLarge)?;
        let mut message = Vec::with_capacity(Head::SIZE + bytes.len());
        message.push(kind);
        message.extend_from_slice(&index.to_le_bytes());
        message.extend_from_slice(&len.to_le_bytes());
        message.extend_from_slice(bytes);
        to.write_all(&message)
    }

    fn receive(from: &mut impl Read) -> io::Result<(Head, Buffer)> {
        let mut head = [0; Head::SIZE];
        from.read_exact(&mut head)?;
        let [kind, i0, i1, i2, i3, l0, l1, l2, l3] = head;
        let index = u32::from_le_bytes([i0, i1, i2, i3]);
        let len = u32::from_le_bytes([l0, l1, l2, l3]);
        let mut bytes = Vec::new();
        if from.take(len.into()).read_to_end(&mut bytes)? != len as usize {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok((Head { kind, index }, Buffer::from(bytes)))
    }
}

#[derive(Copy, Clone)]
pub(super) struct Elsewhere {
    program: usize,
    index: u32,
}

static PROGRAMS: Mutex<Vec<&'static Program>> = Mutex::new(Vec::new());

impl Elsewhere {
    pub(super) fn expand(
        self,
        dispatcher: &mut Dispatcher<impl Server>,
        input: Buffer,
        force_show_panics: bool,
    ) -> Result<Buffer, String> {
        let program = PROGRAMS.lock().unwrap()[self.program];
        program.expand(self.index, dispatcher, input, force_show_panics)
    }
}

struct Program {
    path: PathBuf,
    idle: Mutex<Vec<Running>>,
}

struct Running {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Program {
    fn start(&self) -> io::Result<Running> {
        let mut child = Command::new(&self.path)
            .image(&Image::open(&self.path)?, MEMORY_BITS)
            .grant_all_dirs_to_read()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (Some(to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
            unreachable!("both are pipes");
        };
        Ok(Running { child, to, from: BufReader::new(from) })
    }

    fn expand(
        &self,
        index: u32,
        dispatcher: &mut Dispatcher<impl Server>,
        input: Buffer,
        force_show_panics: bool,
    ) -> Result<Buffer, String> {
        let idle = self.idle.lock().unwrap().pop();
        let mut running = match idle {
            Some(running) => running,
            None => self
                .start()
                .map_err(|e| format!("cannot start its program {}: {e}", self.path.display()))?,
        };
        match running.expand(index, dispatcher, input, force_show_panics) {
            Ok(output) => {
                self.idle.lock().unwrap().push(running);
                Ok(output)
            }
            Err(error) => {
                let Running { mut child, to, from } = running;
                drop((to, from));
                if error.kind() == io::ErrorKind::InvalidData {
                    return Err(
                        "its program sent something other than the bridge's messages".into()
                    );
                }
                Err(match child.wait() {
                    Ok(status) => format!("its program ended: {status}"),
                    Err(_) => format!("its program ended: {error}"),
                })
            }
        }
    }
}

impl Running {
    fn expand(
        &mut self,
        index: u32,
        dispatcher: &mut Dispatcher<impl Server>,
        input: Buffer,
        force_show_panics: bool,
    ) -> io::Result<Buffer> {
        let kind = if force_show_panics { EXPAND_AND_SHOW_PANICS } else { EXPAND };
        Head::send(kind, index, &input, &mut self.to)?;
        loop {
            let (head, bytes) = Head::receive(&mut self.from)?;
            match head.kind {
                REQUEST => Head::send(REPLY, 0, &dispatcher.dispatch(bytes), &mut self.to)?,
                EXPANDED => return Ok(bytes),
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }
}

impl Client {
    pub fn of_program(path: PathBuf, count: usize) -> &'static [Client] {
        extern "C" fn run(_: BridgeConfig<'_>) -> Buffer {
            unreachable!("a macro in another program")
        }
        let mut programs = PROGRAMS.lock().unwrap();
        let program = programs.len();
        programs.push(Box::leak(Box::new(Program { path, idle: Mutex::new(Vec::new()) })));
        (0..count as u32)
            .map(|index| Client { run, elsewhere: Some(Elsewhere { program, index }) })
            .collect::<Vec<_>>()
            .leak()
    }
}

pub fn end_idle_programs() {
    for program in &*PROGRAMS.lock().unwrap() {
        let idle = std::mem::take(&mut *program.idle.lock().unwrap());
        drop(idle);
    }
}

pub fn main(macros: &'static [Client]) {
    let expand = move || {
        let Ok((mut from, mut to)) = take_streams() else { return };
        while let Ok((head, input)) = Head::receive(&mut from) {
            let force_show_panics = match head.kind {
                EXPAND => false,
                EXPAND_AND_SHOW_PANICS => true,
                _ => return,
            };
            let Some(client) = macros.get(head.index as usize) else { return };
            let mut request = |bytes: Buffer| match Head::send(REQUEST, 0, &bytes, &mut to)
                .and_then(|()| Head::receive(&mut from))
            {
                Ok((Head { kind: REPLY, .. }, reply)) => reply,
                _ => std::process::exit(1),
            };
            let output = (client.run)(BridgeConfig {
                input,
                dispatch: (&mut request).into(),
                force_show_panics,
            });
            if Head::send(EXPANDED, head.index, &output, &mut to).is_err() {
                return;
            }
        }
    };
    let expanded = thread::Builder::new().stack_size(STACK).spawn(expand).map(|t| t.join());
    if !matches!(expanded, Ok(Ok(()))) {
        std::process::exit(1);
    }
}

fn take_streams() -> io::Result<(BufReader<File>, File)> {
    unsafe extern "C" {
        safe fn dup2(from: i32, to: i32) -> i32;
        safe fn close(fd: i32) -> i32;
    }
    let from: OwnedFd = io::stdin().as_fd().try_clone_to_owned()?;
    let to: OwnedFd = io::stdout().as_fd().try_clone_to_owned()?;
    close(0);
    if dup2(2, 1) < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((BufReader::new(from.into()), to.into()))
}
