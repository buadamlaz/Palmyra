use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use rustix::process::{kill_process, Pid, Signal};

use super::listener::{listens_on, BIND_FAILED};

const TIMEOUT: Duration = Duration::from_secs(30);
const TEXT_LIMIT: u64 = 1024 * 1024;
// Fresh ports to try when another process took the chosen one first.
const RELAUNCHES: u32 = 5;

pub struct ServerProcess {
    child: Child,
    port: u16,
    errors: PathBuf,
    logs: PathBuf,
    data_dir: PathBuf,
    env: Vec<(String, OsString)>,
}

impl ServerProcess {
    pub fn spawn(data_dir: &Path) -> Result<Self> {
        Self::spawn_with(data_dir, &[])
    }

    pub fn spawn_with(data_dir: &Path, env: &[(&str, &std::ffi::OsStr)]) -> Result<Self> {
        let env: Vec<(String, OsString)> = env
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        let errors = data_dir.with_extension("server.stderr");
        let logs = data_dir.with_extension("server.stdout");
        let (child, port) = launch(data_dir, &env, &errors, &logs)?;
        Ok(Self {
            child,
            port,
            errors,
            logs,
            data_dir: data_dir.to_path_buf(),
            env,
        })
    }

    pub fn log_text(&self) -> Result<String> {
        read_text(&self.logs)
    }

    pub const fn port(&self) -> u16 {
        self.port
    }

    pub fn kill_hard(mut self) -> Result<ExitStatus> {
        self.child.kill().context("send SIGKILL to palmyra")?;
        self.child.wait().context("reap the killed palmyra")
    }

    pub async fn is_ready(&self) -> bool {
        let url = format!("http://127.0.0.1:{}/health/ready", self.port);
        matches!(
            reqwest::get(&url).await,
            Ok(response) if response.status() == reqwest::StatusCode::OK
        )
    }

    pub async fn wait_ready(&mut self) -> Result<()> {
        let deadline = Instant::now() + TIMEOUT;
        let mut relaunches = 0;
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait()? {
                let errors = read_text(&self.errors)?;
                if relaunches < RELAUNCHES
                    && (errors.contains(BIND_FAILED)
                        || read_text(&self.logs)?.contains(BIND_FAILED))
                {
                    relaunches += 1;
                    (self.child, self.port) =
                        launch(&self.data_dir, &self.env, &self.errors, &self.logs)?;
                    continue;
                }
                bail!("palmyra exited before becoming ready: {status}; {errors}");
            }
            // Only our own child's answer counts: see support/listener.rs.
            if self.is_ready().await && listens_on(self.child.id(), self.port) {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        bail!("palmyra did not become ready within {TIMEOUT:?}")
    }

    pub async fn stop(mut self) -> Result<ExitStatus> {
        let pid = Pid::from_raw(i32::try_from(self.child.id())?).context("child pid")?;
        kill_process(pid, Signal::TERM)?;
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait()? {
                return Ok(status);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        bail!("palmyra did not exit within {TIMEOUT:?}")
    }
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn launch(
    data_dir: &Path,
    env: &[(String, OsString)],
    errors: &Path,
    logs: &Path,
) -> Result<(Child, u16)> {
    let port = free_port()?;
    let mut command = palmyra_command(data_dir, port);
    for (name, value) in env {
        command.env(name, value);
    }
    let child = command
        .env("PALMYRA_LOG_LEVEL", "warn")
        .stdin(Stdio::null())
        .stdout(File::create(logs)?)
        .stderr(File::create(errors)?)
        .spawn()
        .context("spawn palmyra serve")?;
    Ok((child, port))
}

pub fn palmyra_command(data_dir: &Path, port: u16) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_palmyra"));
    command
        .env_clear()
        .env("PALMYRA_DATA_DIR", data_dir)
        .env("PALMYRA_HOST", "127.0.0.1")
        .env("PALMYRA_PORT", port.to_string())
        .env("PALMYRA_BASE_URL", format!("http://127.0.0.1:{port}/"))
        .env("PALMYRA_LOG_FORMAT", "json")
        .env("PALMYRA_SETUP_CODE", super::client::SETUP_CODE);
    command
}

pub fn run_palmyra(data_dir: &Path, port: u16, args: &[&str]) -> Result<Output> {
    palmyra_command(data_dir, port)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("run palmyra {args:?}"))
}

pub fn free_port() -> Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port())
}

pub fn read_text(path: &Path) -> Result<String> {
    Ok(io::read_to_string(File::open(path)?.take(TEXT_LIMIT))?)
}
