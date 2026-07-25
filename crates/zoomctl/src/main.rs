//! Thin CLI over the `zoomwm` IPC socket (magnifier-compositor-plan.md §6).
//! Used directly by the M2 accept test: `zoomctl query state` must return a
//! `RenderPlan` with `K=1`.

use std::env;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::ExitCode;

use zoomcore::Event;
use zoomproto::{QueryKind, Request};

fn socket_path() -> Result<String, String> {
    let dir = env::var("XDG_RUNTIME_DIR").map_err(|_| "XDG_RUNTIME_DIR is not set".to_string())?;
    Ok(format!("{dir}/zoomwm.sock"))
}

fn usage() -> String {
    "usage:\n  zoomctl query state\n  zoomctl query config\n  zoomctl inject '<Event as JSON, e.g. \"ZoomIn\" or {\"ZoomPreset\":2}>'\n  zoomctl reload-config".to_string()
}

fn parse_args(args: &[String]) -> Result<Request, String> {
    match args {
        [cmd, kind] if cmd == "query" && kind == "state" => Ok(Request::Query(QueryKind::State)),
        [cmd, kind] if cmd == "query" && kind == "config" => Ok(Request::Query(QueryKind::Config)),
        [cmd, event_json] if cmd == "inject" => {
            let event: Event =
                serde_json::from_str(event_json).map_err(|e| format!("invalid event JSON: {e}"))?;
            Ok(Request::Inject(event))
        }
        [cmd] if cmd == "reload-config" => Ok(Request::ReloadConfig),
        _ => Err(usage()),
    }
}

fn run(args: &[String]) -> Result<String, String> {
    let request = parse_args(args)?;
    let path = socket_path()?;
    let mut stream = UnixStream::connect(&path).map_err(|e| format!("connect {path}: {e}"))?;

    let line = zoomproto::to_line(&request).map_err(|e| format!("encode request: {e}"))?;
    stream
        .write_all(line.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .map_err(|e| format!("write to socket: {e}"))?;

    let mut reply = String::new();
    BufReader::new(&stream)
        .read_line(&mut reply)
        .map_err(|e| format!("read from socket: {e}"))?;

    let response: zoomproto::Response =
        zoomproto::from_line(reply.trim_end()).map_err(|e| format!("decode response: {e}"))?;
    serde_json::to_string_pretty(&response).map_err(|e| format!("re-encode response: {e}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
