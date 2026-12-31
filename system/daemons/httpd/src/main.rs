//! The web server of anyOS. The master process starts one worker per port and
//! restarts them when the settings change. Each worker answers its visitors.
#![no_std]
#![no_main]

anyos_std::entry!(main);

mod connections;
mod request;
mod response;
mod sites;

use anyos_std::{format, ipc, net, println, process, Vec};
use libsvc::ServiceLifecycle;
use sites::{RewriteRule, SiteConfig, load_all_sites, parse_global_config};

// ─── Constants ──────────────────────────────────────────────────────

const IPC_PIPE_NAME: &str = "httpd";
const SERVER_NAME: &str = "anyOS-httpd/1.0";
const MAX_REQUEST_SIZE: usize = 8192;
const MAX_RESPONSE_HEADER: usize = 1024;
/// A request has to be complete after this time.
const REQUEST_MS: u32 = 20_000;
const FILE_READ_BUF: usize = 128 * 1024;

// ─── Data Structures ────────────────────────────────────────────────

struct WorkerInfo {
    port: u16,
    tid: u32,
}

// ─── Worker Process ─────────────────────────────────────────────────

fn worker_main(port: u16, sites: Vec<SiteConfig>) -> ! {
    let listener = net::tcp_listen(port, 16);
    if listener == u32::MAX {
        println!("httpd: worker failed to listen on port {}", port);
        process::exit(1);
    }

    // Ports below 1024 need root, visitors do not get its rights.
    if !process::give_up_administrator() {
        println!("httpd: port {} stays closed, the rights of root could not be given up", port);
        process::exit(1);
    }

    println!("httpd: worker listening on port {}", port);
    connections::serve(listener, port, sites)
}

// ─── Master Process ─────────────────────────────────────────────────

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = process::args(&mut args_buf);

    // Check for --help
    if args.contains("--help") || args.contains("-h") {
        println!("httpd - HTTP web server daemon");
        println!("");
        println!("Usage: httpd [OPTIONS]");
        println!("");
        println!("Options:");
        println!("  --foreground   Run in foreground (don't daemonize)");
        println!("");
        println!("Config namespace: services/httpd");
        println!("Manage: svc start httpd / svc stop httpd");
        return;
    }

    let mut lifecycle = ServiceLifecycle::connect("httpd").ok();
    if let Some(lifecycle) = lifecycle.as_mut() {
        let _ = lifecycle.notify_starting();
        let _ = lifecycle.set_health("starting");
    }

    println!("httpd: starting...");

    // Load configuration
    let global_cfg = parse_global_config();
    let sites = load_all_sites(&global_cfg.default_index);

    if sites.is_empty() {
        println!("httpd: no enabled sites found in services/httpd/sites");
        println!("httpd: register or configure a site and try again");
        if let Some(lifecycle) = lifecycle.as_mut() {
            let _ = lifecycle.notify_failed("no_enabled_sites");
        }
        return;
    }

    // Collect unique ports
    let mut ports: Vec<u16> = Vec::new();
    for site in &sites {
        if !ports.contains(&site.port) {
            ports.push(site.port);
        }
    }

    println!("httpd: {} site(s) on {} port(s)", sites.len(), ports.len());
    for site in &sites {
        println!("  {} -> {}:{}", site.name, site.root, site.port);
    }

    // Create IPC pipe for management commands
    let pipe_id = ipc::pipe_create(IPC_PIPE_NAME);
    if pipe_id == 0 || pipe_id == u32::MAX {
        println!("httpd: failed to create control pipe");
        if let Some(lifecycle) = lifecycle.as_mut() {
            let _ = lifecycle.notify_failed("pipe_create_failed");
        }
        return;
    }

    // Fork a worker for each unique port
    let mut workers: Vec<WorkerInfo> = Vec::new();

    for &port in &ports {
        // Collect sites for this port
        let port_sites: Vec<SiteConfig> = sites
            .iter()
            .filter(|s| s.port == port)
            .map(|s| SiteConfig {
                name: s.name.clone(),
                port: s.port,
                root: s.root.clone(),
                index_files: s.index_files.clone(),
                enabled: s.enabled,
                rewrites: s
                    .rewrites
                    .iter()
                    .map(|r| RewriteRule {
                        pattern: r.pattern.clone(),
                        target: r.target.clone(),
                        is_prefix: r.is_prefix,
                    })
                    .collect(),
            })
            .collect();

        let tid = process::fork();
        if tid == 0 {
            // Child process — run worker
            worker_main(port, port_sites);
        } else {
            // Parent — record worker
            workers.push(WorkerInfo { port, tid });
            println!("httpd: forked worker pid {} for port {}", tid, port);
        }
    }

    println!("httpd: ready ({} worker(s))", workers.len());
    if let Some(lifecycle) = lifecycle.as_mut() {
        let _ = lifecycle.notify_ready();
        let _ = lifecycle.set_health("ready");
    }

    // Master loop: handle IPC commands
    let mut cmd_buf = [0u8; 256];
    loop {
        let n = ipc::pipe_read(pipe_id, &mut cmd_buf);
        if n > 0 && n != u32::MAX {
            if let Ok(cmd) = core::str::from_utf8(&cmd_buf[..n as usize]) {
                let cmd = cmd.trim();
                match cmd {
                    "stop" => {
                        println!("httpd: stopping all workers...");
                        for w in &workers {
                            process::kill(w.tid);
                        }
                        ipc::pipe_close(pipe_id);
                        println!("httpd: stopped");
                        return;
                    }
                    "reload" => {
                        println!("httpd: reload requested (restart workers)");
                        // Kill old workers
                        for w in &workers {
                            process::kill(w.tid);
                        }
                        workers.clear();

                        // Reload config
                        let global_cfg = parse_global_config();
                        let sites = load_all_sites(&global_cfg.default_index);
                        let mut new_ports: Vec<u16> = Vec::new();
                        for site in &sites {
                            if !new_ports.contains(&site.port) {
                                new_ports.push(site.port);
                            }
                        }

                        // Fork new workers
                        for &port in &new_ports {
                            let port_sites: Vec<SiteConfig> = sites
                                .iter()
                                .filter(|s| s.port == port)
                                .map(|s| SiteConfig {
                                    name: s.name.clone(),
                                    port: s.port,
                                    root: s.root.clone(),
                                    index_files: s.index_files.clone(),
                                    enabled: s.enabled,
                                    rewrites: s
                                        .rewrites
                                        .iter()
                                        .map(|r| RewriteRule {
                                            pattern: r.pattern.clone(),
                                            target: r.target.clone(),
                                            is_prefix: r.is_prefix,
                                        })
                                        .collect(),
                                })
                                .collect();

                            let tid = process::fork();
                            if tid == 0 {
                                worker_main(port, port_sites);
                            } else {
                                workers.push(WorkerInfo { port, tid });
                            }
                        }
                        println!("httpd: reloaded ({} workers)", workers.len());
                    }
                    "status" => {
                        // Write status back to pipe
                        let status = format!(
                            "running workers={} ports={:?}",
                            workers.len(),
                            workers.iter().map(|w| w.port).collect::<Vec<_>>()
                        );
                        ipc::pipe_write(pipe_id, status.as_bytes());
                    }
                    _ => {
                        println!("httpd: unknown command: {}", cmd);
                    }
                }
            }
        }

        // Check if any workers exited (try_waitpid returns u32::MAX-1 if still running)
        let mut i = 0;
        while i < workers.len() {
            let ret = process::try_waitpid(workers[i].tid);
            if ret != u32::MAX && ret != u32::MAX - 1 {
                println!(
                    "httpd: worker for port {} (pid {}) exited (code {})",
                    workers[i].port, workers[i].tid, ret
                );
                workers.remove(i);
            } else {
                i += 1;
            }
        }

        process::sleep(500);
    }
}
