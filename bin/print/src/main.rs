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
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut buf).trim();
    let (cmd, arg) = args.split_once(' ').unwrap_or((args, ""));
    let arg = arg.trim();
    match cmd {
        "auto" | "probe" if !arg.is_empty() => {
            let attrs = if cmd == "auto" {
                printing::configure_ipp(arg)?
            } else {
                printing::probe(arg)?
            };
            println!(
                "PDF {} · PostScript {} · PCL {}",
                attrs.pdf, attrs.postscript, attrs.pcl
            );
            if cmd == "auto" {
                println!("Printer saved")
            }
        }
        "printer" => println!("Default printer: {}", printing::printer()?),
        "setup" if !arg.is_empty() => {
            printing::configure(if arg == "off" { "" } else { arg })?;
            println!("Printer saved")
        }
        "usb" => {
            for id in printing::usb_printers() {
                println!("usb://{:04x}:{:04x}", id >> 16, id & 65535)
            }
        }
        "text" | "submit" if !arg.is_empty() => {
            let mut stat = [0; 7];
            let path = arg.trim_matches('"');
            if fs::stat(path, &mut stat) != 0 || stat[1] as usize > printing::MAX_PDF_BYTES {
                return Err("Cannot read file or file exceeds 8 MiB");
            }
            let fd = fs::open(path, 0);
            if fd == u32::MAX {
                return Err("Cannot open file");
            }
            let mut data = alloc::vec![0;stat[1] as usize];
            let mut pos = 0;
            while pos < data.len() {
                let n = fs::read(fd, &mut data[pos..]) as usize;
                if n == 0 || n > data.len() - pos {
                    break;
                }
                pos += n;
            }
            fs::close(fd);
            let result = if pos != data.len() {
                Err("Cannot read file")
            } else {
                if cmd == "text" {
                    core::str::from_utf8(&data)
                        .map_err(|_| "Expected UTF-8")
                        .and_then(printing::submit_text)
                } else {
                    printing::submit_pdf(&data)
                }
            };
            data.fill(0);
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
        _ => {
            println!("Usage: print printer | usb | setup URI|off | probe IPP_URI | auto IPP_URI");
            println!(
                "       print submit FILE.pdf | text FILE.txt | list | release ID | cancel ID"
            );
        }
    }
    Ok(())
}
