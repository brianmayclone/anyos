// SPDX-License-Identifier: MIT
#![no_std]
#![no_main]
use anyos_std::{fs, printing, println};
anyos_std::entry!(main);

fn main() {
    if let Err(reason) = run() {
        println!("print: {}", reason);
        anyos_std::process::exit(1);
    }
}
fn run() -> Result<(), &'static str> {
    let mut buf = [0; 512];
    let args = anyos_std::process::args(&mut buf).trim();
    let (cmd, arg) = args.split_once(' ').unwrap_or((args, ""));
    let arg = arg.trim();
    match cmd {
        "submit" if !arg.is_empty() => {
            let mut stat = [0; 7];
            let path = arg.trim_matches('"');
            if fs::stat(path, &mut stat) != 0 || stat[1] as usize > printing::MAX_PDF_BYTES {
                return Err("Cannot read PDF or file exceeds 8 MiB");
            }
            let fd = fs::open(path, 0);
            if fd == u32::MAX {
                return Err("Cannot open PDF");
            }
            let mut pdf = alloc::vec![0;stat[1] as usize];
            let mut pos = 0;
            while pos < pdf.len() {
                let n = fs::read(fd, &mut pdf[pos..]) as usize;
                if n == 0 || n > pdf.len() - pos {
                    break;
                }
                pos += n;
            }
            fs::close(fd);
            let result = if pos != pdf.len() {
                Err("Cannot read PDF")
            } else {
                printing::submit_pdf(&pdf)
            };
            pdf.fill(0);
            println!("Held job {}", result?);
        }
        "list" => {
            let jobs = printing::jobs()?;
            if jobs.is_empty() {
                println!("No print jobs");
            }
            for job in jobs {
                println!("{}  {:?}  {} bytes", job.id, job.state, job.size);
            }
        }
        "cancel" | "release" => {
            let id = arg.parse().map_err(|_| "Invalid job ID")?;
            if cmd == "cancel" {
                printing::cancel(id)?;
                println!("Removed job {}", id);
            } else {
                printing::release(id)?;
                println!("Queued job {}", id);
            }
        }
        _ => println!("Usage: print submit FILE.pdf | list | release ID | cancel ID"),
    }
    Ok(())
}
