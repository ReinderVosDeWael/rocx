use std::{
    env, io,
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    process::ExitCode,
};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rocx-web: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<()> {
    let mut port = 8000;
    let mut assets = PathBuf::from("javascript/editor-demo/dist");
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--port") => {
                port = args
                    .next()
                    .and_then(|value| value.to_str()?.parse::<u16>().ok())
                    .ok_or_else(|| io::Error::other("--port must be between 0 and 65535"))?;
            }
            Some("--assets") => {
                assets = args
                    .next()
                    .map(PathBuf::from)
                    .ok_or_else(|| io::Error::other("--assets requires a directory"))?;
            }
            Some("--help" | "-h") => {
                println!(
                    "Serve the local DOCX editor.\nUsage: rocx-web [--port PORT] [--assets DIR]"
                );
                return Ok(());
            }
            _ => return Err(io::Error::other("expected --port or --assets (see --help)")),
        }
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let assets = assets.canonicalize()?;
    if !assets.join("index.html").is_file() {
        return Err(io::Error::other(
            "compiled editor assets are missing index.html",
        ));
    }
    println!("Open http://{}/ (Ctrl-C to stop)", listener.local_addr()?);
    rocx_web::serve(listener, assets)
}
