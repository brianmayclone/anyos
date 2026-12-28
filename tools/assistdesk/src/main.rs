//! Remote Driver Assistance on the developer's computer: makes tickets, shows
//! the visits and starts a Claude session for each. See
//! `docs/remote-driver-assistance.md`.
mod desk;
mod drivers;
mod net;
mod session;
mod shelf;
mod store;
mod tools;
mod visit;
mod web;
mod work;

use std::{net::TcpListener, path::PathBuf};

const USAGE: &str = "assistdesk --relay firebase --secret FILE --folder FOLDER [--port PORT] [--claude FILE] [--sessions FOLDER]
           [--signer SOCKET --project FOLDER [--drivers FOLDER]]

  --relay    where messages pass through: firebase, or http://127.0.0.1:PORT for tests
  --secret   file with the secret of the desk at the relay
  --folder   where tickets are kept
  --claude   program for the sessions, without it none are started
  --sessions folder inside the project for them, otherwise in FOLDER
  --signer   socket of assistsign, without it no drivers are tried
  --project  checkout of anyOS
  --drivers  checkout of anyos-drivers, for drivers that may stay after a visit";

fn start() -> Result<(), String> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments == ["tools"] {
        tools::serve();
        return Ok(());
    }
    let option = |name: &str| arguments.iter().position(|a| a == name).and_then(|i| arguments.get(i + 1)).cloned();
    let need = |name: &str| option(name).ok_or(USAGE.to_string());
    let secret = std::fs::read_to_string(need("--secret")?).map_err(|e| format!("The secret cannot be read: {e}"))?;
    let relay = net::Relay::new(&need("--relay")?, secret.trim())?;
    let folder = std::path::absolute(need("--folder")?).map_err(|e| e.to_string())?;
    let store = store::Store::new(&folder.join("tickets")).map_err(|e| format!("{}: {e}", folder.display()))?;
    let port = option("--port").map_or(Ok(8793), |p| p.parse().map_err(|_| USAGE.to_string()))?;
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("Port {port}: {e}"))?;
    let address = format!("http://{}", listener.local_addr().map_err(|e| e.to_string())?);
    let inside = option("--sessions").map_or(Ok(folder.join("sessions")), std::path::absolute).map_err(|e| e.to_string())?;
    let sessions = option("--claude").map(|claude| session::Sessions {
        folder: inside,
        claude: PathBuf::from(claude),
        desk: address.clone(),
    });
    let workshop = match (option("--signer"), option("--project")) {
        (Some(signer), Some(project)) => Some(drivers::Workshop { signer: signer.into(), project: project.into(), shelf: option("--drivers").map(PathBuf::from), folder: folder.join("sources") }),
        _ => None,
    };
    println!("{address}");
    web::serve(listener, desk::Desk::new(relay, store, sessions, workshop));
    Ok(())
}

fn main() {
    if let Err(why) = start() {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
