use std::net::TcpListener;
use std::process::ExitCode;
use std::sync::Arc;

use pklab_relay::store::SocialStore;
use pklab_relay::{http, stream};

const USAGE: &str = "usage: pklab-relay [-h] --db DB [--port PORT] [--stream-port STREAM_PORT]";

struct Args {
    db: String,
    port: u16,
    stream_port: Option<u16>,
}

fn parse(args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let (mut db, mut port, mut stream_port) = (None, 8790, None);
    let mut args = args;
    while let Some(arg) = args.next() {
        if matches!(arg.as_str(), "-h" | "--help") {
            return Ok(None);
        }
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value.to_string())),
            None => (arg, None),
        };
        if !matches!(name.as_str(), "--db" | "--port" | "--stream-port") {
            return Err(format!("unrecognized arguments: {name}"));
        }
        let value = value
            .or_else(|| args.next())
            .ok_or_else(|| format!("argument {name}: expected one argument"))?;
        let number = || {
            value
                .trim()
                .parse()
                .map_err(|_| format!("argument {name}: invalid int value: '{value}'"))
        };
        match name.as_str() {
            "--db" => db = Some(value),
            "--port" => port = number()?,
            _ => stream_port = Some(number()?),
        }
    }
    match db {
        Some(db) => Ok(Some(Args {
            db,
            port,
            stream_port,
        })),
        None => Err("the following arguments are required: --db".to_string()),
    }
}

fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    let store = Arc::new(SocialStore::open(&args.db)?);
    let listener = TcpListener::bind(("127.0.0.1", args.port))?;
    let Some(port) = args.stream_port else {
        http::serve(&listener, &store);
        return Ok(());
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let shared = store.clone();
    let started = move || http::serve(&listener, &shared);
    runtime.block_on(tokio::task::LocalSet::new().run_until(async move {
        stream::stream_server(store, port, || {
            std::thread::spawn(started);
        })
        .await
    }))?;
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("{USAGE}\npklab-relay: error: {error}");
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pklab-relay: {error}");
            ExitCode::FAILURE
        }
    }
}
