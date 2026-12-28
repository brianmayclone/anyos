//! Build engine: compiles crates in dependency order using crust.
//!
//! Supports build scripts (build.rs), feature resolution, incremental
//! compilation via mtime fingerprinting, and dependency-ordered compilation.

use crate::build_script;
use crate::fingerprint;
use crate::fs;
use crate::manifest::CrateKind;
use crate::prelude::*;
use crate::resolve::{self, BuildNode};
use crate::workspace;
use anyos_std::collections::HashMap;
use anyos_std::println;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryFormat {
    Elf,
    Bin,
    PFlat,
    Dlib,
    Kdrv,
}

/// Build configuration.
pub struct BuildConfig {
    pub release: bool,
    pub verbose: bool,
    pub jobs: u32,
    /// Cfg flags passed to the compiler (e.g. target_arch="x86_64").
    pub cfg_flags: Vec<String>,
    /// Active feature flags (from --features or default features).
    pub features: Vec<String>,
    /// Linker script path.
    pub linker_script: Option<String>,
    /// Additional linker arguments (object files, etc.).
    pub link_args: Vec<String>,
    /// Environment variables for env!() macro.
    pub env_vars: Vec<(String, String)>,
    /// Target specification (e.g. "x86_64-anyos").
    pub target: Option<String>,
    /// Selected binary target from `--bin`.
    pub bin: Option<String>,
    /// Final binary artifact format. None means target default.
    pub binary_format: Option<BinaryFormat>,
}

/// Build result.
pub struct BuildResult {
    pub success: bool,
    /// Path to the final binary (if bin crate).
    pub bin_path: Option<String>,
    /// Number of crates compiled.
    pub compiled: usize,
}

/// Build all crates in a project.
pub fn build(root_dir: &str, config: &BuildConfig) -> BuildResult {
    let root_dir = fs::absolutize(root_dir);
    let nodes = match resolve::resolve(&root_dir, &config.features) {
        Ok(nodes) => nodes,
        Err(error) => {
            println!("ccargo: error: {}", error);
            return BuildResult {
                success: false,
                bin_path: None,
                compiled: 0,
            };
        }
    };

    let order = resolve::topological_sort(&nodes);
    if order.len() != nodes.len() {
        println!("ccargo: error: dependency graph is not acyclic");
        return BuildResult {
            success: false,
            bin_path: None,
            compiled: 0,
        };
    }

    // Setup output directories
    let target_dir = format!("{}/target", root_dir);
    let profile_dir = if config.release {
        format!("{}/release", target_dir)
    } else {
        format!("{}/debug", target_dir)
    };
    let deps_dir = format!("{}/deps", profile_dir);
    let build_dir = format!("{}/build", profile_dir);
    let fp_dir = format!("{}/.fingerprint", profile_dir);

    fs::mkdir_p(&target_dir);
    fs::mkdir_p(&profile_dir);
    fs::mkdir_p(&deps_dir);
    fs::mkdir_p(&build_dir);
    fs::mkdir_p(&fp_dir);

    // Build cfg flags shared by all crates. Cargo feature cfgs are added per crate.
    let mut all_cfg_flags = config.cfg_flags.clone();
    // Add target_arch cfg if target is specified
    if let Some(ref target) = config.target {
        if target.starts_with("x86_64") {
            all_cfg_flags.push(String::from("target_arch=\"x86_64\""));
            all_cfg_flags.push(String::from("target_pointer_width=\"64\""));
            all_cfg_flags.push(String::from("target_endian=\"little\""));
        } else if target.starts_with("aarch64") {
            all_cfg_flags.push(String::from("target_arch=\"aarch64\""));
            all_cfg_flags.push(String::from("target_pointer_width=\"64\""));
            all_cfg_flags.push(String::from("target_endian=\"little\""));
        }
        if target.contains("anyos") {
            all_cfg_flags.push(String::from("target_os=\"none\""));
        }
    } else {
        // Default to x86_64 on anyOS
        all_cfg_flags.push(String::from("target_arch=\"x86_64\""));
        all_cfg_flags.push(String::from("target_pointer_width=\"64\""));
        all_cfg_flags.push(String::from("target_endian=\"little\""));
        all_cfg_flags.push(String::from("target_os=\"none\""));
    }

    // Track built crates: normalized name -> rlib path
    let mut built_rlibs: HashMap<String, String> = HashMap::new();
    let mut final_bin_path: Option<String> = None;
    let mut compiled = 0usize;
    let mut skipped = 0usize;

    // Accumulate build script outputs
    let mut global_link_args: Vec<String> = config.link_args.clone();
    let mut global_env_vars: Vec<(String, String)> = config.env_vars.clone();
    let mut global_linker_script = config.linker_script.clone();

    for &idx in &order {
        let node = &nodes[idx];
        let resolved_features = node.active_features.clone();
        let is_proc_macro = node.manifest.crate_type == CrateKind::ProcMacro;
        let is_lib = matches!(
            node.manifest.crate_type,
            CrateKind::Lib | CrateKind::ProcMacro
        );
        let norm_name = node.name.replace('-', "_");
        let is_root = node.manifest_dir == root_dir;

        if is_proc_macro {
            if config.verbose {
                println!(
                    "       Skipping proc-macro {} v{} (host compiler input)",
                    node.name, node.manifest.version
                );
            }
            skipped += 1;
            continue;
        }

        let final_format = final_binary_format(config, node);
        let output_path = if is_lib {
            format!("{}/lib{}.rlib", deps_dir, norm_name)
        } else {
            let bin_name = node.manifest.bin_name.as_deref().unwrap_or(&node.name);
            if is_root {
                if let Some(ref selected_bin) = config.bin {
                    if selected_bin != bin_name {
                        println!(
                            "ccargo: error: binary target `{}` not found; available binary target is `{}`",
                            selected_bin,
                            bin_name,
                        );
                        return BuildResult {
                            success: false,
                            bin_path: None,
                            compiled,
                        };
                    }
                }
            }
            let path = binary_output_path(&profile_dir, bin_name, final_format);
            final_bin_path = Some(path.clone());
            path
        };
        let compile_output_path = if !is_lib && final_format != BinaryFormat::Elf {
            format!("{}.elf", output_path)
        } else {
            output_path.clone()
        };

        // Derive source directory for module resolution
        let src_dir = if let Some(pos) = node.src_file.rfind('/') {
            String::from(&node.src_file[..pos])
        } else {
            String::from(".")
        };

        // Check for build script (build.rs) and execute if present
        let build_script_output = build_script::run_build_script(
            &node.manifest_dir,
            &norm_name,
            &node.manifest.version,
            &build_dir,
            config.release,
            &resolved_features,
        );

        // Merge build script outputs into our compile options
        let mut crate_cfg_flags = all_cfg_flags.clone();
        for feat in &resolved_features {
            crate_cfg_flags.push(format!("feature=\"{}\"", feat));
        }
        let mut crate_link_args = Vec::new();
        let mut crate_env_vars = global_env_vars.clone();
        let mut crate_linker_script = global_linker_script.clone();

        if let Some(ref bs_output) = build_script_output {
            for cfg in &bs_output.cfg_flags {
                crate_cfg_flags.push(cfg.clone());
            }
            for arg in &bs_output.link_args {
                // Check if this is a linker script reference
                if arg.starts_with("-T") {
                    crate_linker_script = Some(arg[2..].to_string());
                } else {
                    crate_link_args.push(arg.clone());
                    global_link_args.push(arg.clone());
                }
            }
            for (key, val) in &bs_output.env_vars {
                crate_env_vars.push((key.clone(), val.clone()));
            }
        }

        // Add accumulated global link args for the final binary
        if !is_lib {
            crate_link_args.extend(global_link_args.iter().cloned());
        }

        // Incremental compilation: check fingerprint
        let mut fingerprint_features = resolved_features.clone();
        if !is_lib {
            fingerprint_features.push(format!("binary-format={:?}", final_format));
            fingerprint_features.push(String::from("binary-layout=2"));
        }
        let opt_hash = fingerprint::hash_options(
            if config.release {
                node.manifest.opt_level_release
            } else {
                node.manifest.opt_level_dev
            },
            &crate_cfg_flags,
            &fingerprint_features,
            &crate_env_vars,
            config.release,
        );

        if fingerprint::is_fresh(
            &fp_dir,
            &norm_name,
            &node.src_file,
            &output_path,
            &src_dir,
            opt_hash,
        ) {
            if config.verbose {
                println!("       Fresh {} v{}", node.name, node.manifest.version);
            }
            if is_lib {
                built_rlibs.insert(norm_name, output_path);
            }
            skipped += 1;
            continue;
        }

        // Read source file
        let source = match fs::read_file(&node.src_file) {
            Some(s) => s,
            None => {
                println!("error[E0001]: cannot read `{}`", node.src_file);
                return BuildResult {
                    success: false,
                    bin_path: None,
                    compiled,
                };
            }
        };

        let opt = if config.release {
            node.manifest.opt_level_release
        } else {
            node.manifest.opt_level_dev
        };

        // Collect extern crate references. anyrc currently consumes source
        // interface wrappers, so re-exported APIs need transitive dependency
        // interfaces to be visible to downstream crates.
        let mut externs = Vec::new();
        let mut extern_edges = Vec::new();
        collect_transitive_dep_edges(&nodes, idx, &mut extern_edges);
        for (dep_idx, visible_name) in extern_edges {
            let dep_norm = nodes[dep_idx].name.replace('-', "_");
            if let Some(rlib_path) = built_rlibs.get(&dep_norm) {
                let extern_name = visible_name.replace('-', "_");
                externs.push(anyrc::driver::ExternCrateSpec {
                    name: extern_name,
                    rlib_path: rlib_path.clone(),
                });
            }
        }

        if is_root && !is_lib {
            let implicit_lib_src = format!("{}/src/lib.rs", node.manifest_dir);
            if fs::file_exists(&implicit_lib_src) && !built_rlibs.contains_key(&norm_name) {
                let implicit_lib_output = format!("{}/lib{}.rlib", deps_dir, norm_name);
                let implicit_lib_source = match fs::read_file(&implicit_lib_src) {
                    Some(s) => s,
                    None => {
                        println!("error[E0001]: cannot read `{}`", implicit_lib_src);
                        return BuildResult {
                            success: false,
                            bin_path: None,
                            compiled,
                        };
                    }
                };
                let implicit_lib_src_dir = format!("{}/src", node.manifest_dir);
                if config.verbose {
                    println!(
                        "   Compiling {} v{} (lib)",
                        node.name, node.manifest.version
                    );
                }
                let implicit_lib_options = anyrc::driver::CompileOptions {
                    input: implicit_lib_src.clone(),
                    output: implicit_lib_output.clone(),
                    emit: anyrc::driver::EmitKind::Rlib,
                    opt_level: opt,
                    crate_type: anyrc::driver::CrateType::Lib,
                    crate_name: Some(norm_name.clone()),
                    src_dir: Some(implicit_lib_src_dir),
                    extern_crates: externs.clone(),
                    cfg_flags: crate_cfg_flags.clone(),
                    linker_script: None,
                    link_args: Vec::new(),
                    env_vars: crate_env_vars.clone(),
                    features: resolved_features.clone(),
                };
                match anyrc::driver::compile(
                    &implicit_lib_source,
                    &implicit_lib_src,
                    &implicit_lib_options,
                ) {
                    Ok(bytes) => {
                        fs::write_file(&implicit_lib_output, &bytes);
                        built_rlibs.insert(norm_name.clone(), implicit_lib_output.clone());
                        externs.push(anyrc::driver::ExternCrateSpec {
                            name: norm_name.clone(),
                            rlib_path: implicit_lib_output,
                        });
                        compiled += 1;
                    }
                    Err(diags) => {
                        let source_map = anyrc::diagnostics::SourceMap::new(
                            implicit_lib_src.clone(),
                            implicit_lib_source,
                        );
                        println!("error: could not compile `{}`", node.name);
                        for diag in diags {
                            println!("{}", diag.render(&source_map));
                        }
                        return BuildResult {
                            success: false,
                            bin_path: None,
                            compiled,
                        };
                    }
                }
            }
        }

        if config.verbose {
            println!("   Compiling {} v{}", node.name, node.manifest.version);
        }

        let emit = if is_lib {
            anyrc::driver::EmitKind::Rlib
        } else {
            anyrc::driver::EmitKind::Exe
        };

        let options = anyrc::driver::CompileOptions {
            input: node.src_file.clone(),
            output: compile_output_path.clone(),
            emit,
            opt_level: opt,
            crate_type: if is_lib {
                anyrc::driver::CrateType::Lib
            } else {
                anyrc::driver::CrateType::Bin
            },
            crate_name: Some(norm_name.clone()),
            src_dir: Some(src_dir.clone()),
            extern_crates: externs,
            cfg_flags: crate_cfg_flags,
            linker_script: if !is_lib { crate_linker_script } else { None },
            link_args: if !is_lib { crate_link_args } else { Vec::new() },
            env_vars: crate_env_vars,
            features: resolved_features.clone(),
        };

        match anyrc::driver::compile(&source, &node.src_file, &options) {
            Ok(mut bytes) => {
                if !is_lib {
                    match convert_binary_format(&bytes, final_format) {
                        Ok(converted) => bytes = converted,
                        Err(err) => {
                            println!(
                                "error: could not convert `{}` to {:?}: {}",
                                node.name, final_format, err
                            );
                            return BuildResult {
                                success: false,
                                bin_path: None,
                                compiled,
                            };
                        }
                    }
                }
                fs::write_file(&output_path, &bytes);
                if is_lib {
                    built_rlibs.insert(norm_name.clone(), output_path.clone());
                }
                compiled += 1;

                // Write fingerprint for successful compilation
                fingerprint::write_fingerprint(
                    &fp_dir,
                    &norm_name,
                    &node.src_file,
                    &output_path,
                    opt_hash,
                );
            }
            Err(errors) => {
                let source_map = anyrc::diagnostics::SourceMap::new(node.src_file.clone(), source);
                println!("error: could not compile `{}`", node.name);
                for err in &errors {
                    println!("{}", err.render(&source_map));
                }
                return BuildResult {
                    success: false,
                    bin_path: None,
                    compiled,
                };
            }
        }
    }

    // Summary
    let profile_name = if config.release { "release" } else { "dev" };
    let opt_label = if config.release {
        "optimized"
    } else {
        "unoptimized"
    };
    if skipped > 0 {
        println!(
            "    Finished `{}` profile [{}] target(s) — {} compiled, {} fresh",
            profile_name, opt_label, compiled, skipped
        );
    } else {
        println!(
            "    Finished `{}` profile [{}] target(s) in {} crate(s)",
            profile_name, opt_label, compiled
        );
    }

    BuildResult {
        success: true,
        bin_path: final_bin_path,
        compiled,
    }
}

fn final_binary_format(config: &BuildConfig, node: &BuildNode) -> BinaryFormat {
    if let Some(format) = config.binary_format {
        return format;
    }
    if node.name == "anyos_kernel" {
        return BinaryFormat::Elf;
    }
    if let Some(target) = config.target.as_ref() {
        if target.contains("anyos") {
            return BinaryFormat::Bin;
        }
        return BinaryFormat::Elf;
    }
    if cfg!(feature = "host") {
        BinaryFormat::Elf
    } else {
        BinaryFormat::Bin
    }
}

fn binary_output_path(profile_dir: &str, bin_name: &str, format: BinaryFormat) -> String {
    match format {
        BinaryFormat::Elf => format!("{}/{}", profile_dir, bin_name),
        BinaryFormat::Bin => format!("{}/{}", profile_dir, bin_name),
        BinaryFormat::PFlat => format!("{}/{}.pflat", profile_dir, bin_name),
        BinaryFormat::Dlib => format!("{}/{}.dlib", profile_dir, bin_name),
        BinaryFormat::Kdrv => format!("{}/{}.kdrv", profile_dir, bin_name),
    }
}

fn convert_binary_format(bytes: &[u8], format: BinaryFormat) -> Result<Vec<u8>, String> {
    match format {
        BinaryFormat::Elf => Ok(bytes.to_vec()),
        BinaryFormat::Bin => anyrc::linker::anyos::to_flat_binary(bytes),
        BinaryFormat::PFlat => anyrc::linker::anyos::to_physical_flat_binary(bytes, 0x0010_0000),
        BinaryFormat::Dlib => anyrc::linker::anyos::to_dlib_v3(bytes),
        BinaryFormat::Kdrv => anyrc::linker::anyos::to_kdrv(bytes, 0),
    }
}

fn collect_transitive_dep_edges(nodes: &[BuildNode], idx: usize, out: &mut Vec<(usize, String)>) {
    for &(dep_idx, ref visible_name) in &nodes[idx].dep_aliases {
        if out
            .iter()
            .any(|(idx, name)| *idx == dep_idx && name == visible_name)
        {
            continue;
        }
        collect_transitive_dep_edges(nodes, dep_idx, out);
        out.push((dep_idx, visible_name.clone()));
    }
}
