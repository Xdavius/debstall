// SPDX-License-Identifier: GPL-3.0-or-later

//! Forward cancellation to the complete bootstrap process group, then reap it.

use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI32, Ordering},
};

pub struct Cancellation {
    interrupted: Arc<AtomicBool>,
    registrations: Vec<signal_hook::SigId>,
}

impl Cancellation {
    pub fn new() -> Result<Self, String> {
        let mut guard = Self {
            interrupted: Arc::new(AtomicBool::new(false)),
            registrations: Vec::new(),
        };
        for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
            guard.registrations.push(
                signal_hook::flag::register(signal, guard.interrupted.clone())
                    .map_err(|e| e.to_string())?,
            );
        }
        Ok(guard)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.interrupted.load(Ordering::SeqCst) {
            Err(rust_i18n::t!("engine.interrupted").into_owned())
        } else {
            Ok(())
        }
    }
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        for registration in self.registrations.drain(..) {
            signal_hook::low_level::unregister(registration);
        }
    }
}

pub fn session(command: &mut Command) -> Result<ExitStatus, String> {
    managed(
        command.stdout(Stdio::from(std::io::stderr())),
        |mut child, _| child.wait(),
    )
}

pub fn output(command: &mut Command) -> Result<Output, String> {
    managed(
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
        |child, _| child.wait_with_output(),
    )
}

pub(crate) fn output_with_input(command: &mut Command, input: &[u8]) -> Result<Output, String> {
    use std::io::Write;
    managed(
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
        |mut child, _| {
            let mut stdin = child.stdin.take().expect("piped stdin");
            std::thread::scope(|scope| {
                let writer = scope.spawn(move || stdin.write_all(input));
                let output = child.wait_with_output()?;
                let written = writer
                    .join()
                    .map_err(|_| std::io::Error::other("plugin input writer failed"))?;
                if output.status.success() {
                    written?;
                }
                Ok(output)
            })
        },
    )
}

pub fn paths(command: &mut Command) -> Result<Output, String> {
    managed(
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit()),
        |child, _| child.wait_with_output(),
    )
}

pub fn session_logged(command: &mut Command, log: std::fs::File) -> Result<ExitStatus, String> {
    use std::{
        io::{Read, Write},
        os::{fd::OwnedFd, unix::net::UnixStream},
    };
    let (mut reader, writer) = UnixStream::pair().map_err(|e| e.to_string())?;
    let stdout: OwnedFd = writer.try_clone().map_err(|e| e.to_string())?.into();
    let stderr: OwnedFd = writer.into();
    command
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));
    managed(command, |mut child, command| {
        // Close the parent's writer copies; only descendants keep the stream.
        command.stdout(Stdio::null()).stderr(Stdio::inherit());
        let thread = std::thread::spawn(move || -> std::io::Result<()> {
            let mut log = log;
            let mut buffer = [0; 65536];
            loop {
                let count = reader.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                log.write_all(&buffer[..count])?;
                let _ = std::io::stderr().write_all(&buffer[..count]);
            }
            log.flush()
        });
        let status = child.wait();
        thread
            .join()
            .map_err(|_| std::io::Error::other("log reader failed"))??;
        status
    })
}

fn managed<T>(
    command: &mut Command,
    wait: impl FnOnce(Child, &mut Command) -> std::io::Result<T>,
) -> Result<T, String> {
    use signal_hook::{
        consts::{SIGINT, SIGTERM},
        iterator::Signals,
    };
    let mut signals = Signals::new([SIGINT, SIGTERM]).map_err(|e| e.to_string())?;
    let handle = signals.handle();
    let interrupted = Arc::new(AtomicI32::new(0));
    // Install handlers before spawning so cancellation cannot strand a child.
    let child = command
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())?;
    let pid = rustix::process::Pid::from_raw(child.id() as i32).expect("child PID");
    let state = interrupted.clone();
    let thread = std::thread::spawn(move || {
        for signal in signals.forever() {
            state.store(signal, Ordering::SeqCst);
            let signal = if signal == SIGINT {
                rustix::process::Signal::INT
            } else {
                rustix::process::Signal::TERM
            };
            let _ = rustix::process::kill_process_group(pid, signal);
        }
    });
    let result = wait(child, command).map_err(|e| e.to_string());
    handle.close();
    thread
        .join()
        .map_err(|_| "signal thread failed".to_string())?;
    if interrupted.load(Ordering::SeqCst) != 0 {
        return Err(rust_i18n::t!("engine.interrupted").into_owned());
    }
    result
}
