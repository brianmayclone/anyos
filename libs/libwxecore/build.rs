extern crate alloc;
#[path = "../libfont/src/cff.rs"]
mod cff;
#[allow(mismatched_lifetime_syntaxes)]
#[path = "../libfont/src/ttf.rs"]
mod ttf;
mod font_tables;
use std::{env, path::PathBuf, process::Command};

mod compile_jobs;
#[path = "win32/build.rs"]
mod win32;
#[path = "win32/schannel_build.rs"]
mod schannel_build;
mod keyboard_tables;
mod stdole;
mod winmd;
mod root_certificates;
mod routes;
mod anchors;

fn main() {
    routes::generate(&PathBuf::from(env::var_os("OUT_DIR").unwrap()));
    println!("cargo:rerun-if-changed=stdole.rs");
    std::fs::write(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("stdole2.tlb"), stdole::library()).unwrap();
    println!("cargo:rerun-if-changed=win32/clipboard64.h");
    println!("cargo:rerun-if-changed=win32/clipboard_text.h");
    println!("cargo:rerun-if-changed=win32/clipboard_files.h");
    println!("cargo:rerun-if-changed=win32/double_click.h");
    println!("cargo:rerun-if-changed=win32/key_target.h");
    println!("cargo:rerun-if-changed=win32/control_kit.h");
    println!("cargo:rerun-if-changed=win32/header_control.h");
    println!("cargo:rerun-if-changed=win32/combo_ex.h");
    println!("cargo:rerun-if-changed=win32/rebar.h");
    println!("cargo:rerun-if-changed=win32/load_colors.h");
    println!("cargo:rerun-if-changed=win32/print_window.h");
    println!("cargo:rerun-if-changed=win32/status_bar.h");
    println!("cargo:rerun-if-changed=win32/scroll_control.h");
    println!("cargo:rerun-if-changed=win32/placement.h");
    println!("cargo:rerun-if-changed=win32/core_audio_session.h");
    println!("cargo:rerun-if-changed=win32/static_box.h");
    println!("cargo:rerun-if-changed=win32/std_images.h");
    println!("cargo:rerun-if-changed=win32/tool_bar.h");
    println!("cargo:rerun-if-changed=win32/bar_place.h");
    println!("cargo:rerun-if-changed=win32/list_view.h");
    println!("cargo:rerun-if-changed=win32/list_view_model.h");
    println!("cargo:rerun-if-changed=win32/list_view_draw.h");
    println!("cargo:rerun-if-changed=win32/administrator.h");
    println!("cargo:rerun-if-changed=win32/private_fonts.h");
    println!("cargo:rerun-if-changed=win32/private_font_store.h");
    println!("cargo:rerun-if-changed=win32/private_font_files.h");
    println!("cargo:rerun-if-changed=win32/private_security.h");
    println!("cargo:rerun-if-changed=win32/http_headers.h");
    println!("cargo:rerun-if-changed=win32/http_transfer.h");
    println!("cargo:rerun-if-changed=win32/http_pool.h");
    println!("cargo:rerun-if-changed=win32/web_services.h");
    println!("cargo:rerun-if-changed=win32/web_reader.h");
    println!("cargo:rerun-if-changed=win32/web_writer.h");
    println!("cargo:rerun-if-changed=win32/web_types.h");
    println!("cargo:rerun-if-changed=win32/web_soap.h");
    println!("cargo:rerun-if-changed=win32/http_cookies.h");
    println!("cargo:rerun-if-changed=win32/http_internet.h");
    println!("cargo:rerun-if-changed=win32/session.h");
    println!("cargo:rerun-if-changed=win32/session_processes.h");
    println!("cargo:rerun-if-changed=win32/absolute_sd.h");
    println!("cargo:rerun-if-changed=win32/user_environment.h");
    println!("cargo:rerun-if-changed=win32/environment.h");
    println!("cargo:rerun-if-changed=win32/service_dispatch.h");
    println!("cargo:rerun-if-changed=win32/service_config.h");
    println!("cargo:rerun-if-changed=win32/service_recovery.h");
    println!("cargo:rerun-if-changed=win32/dpnhpast.h");
    println!("cargo:rerun-if-changed=win32/winsock_ordinals.h");
    println!("cargo:rerun-if-changed=win32/winsock_messages.h");
    println!("cargo:rerun-if-changed=win32/d3d9_texture32.h");
    println!("cargo:rerun-if-changed=win32/sta_proxy.h");
    println!("cargo:rerun-if-changed=win32/advpack.h");
    println!("cargo:rerun-if-changed=win32/inf.h");
    println!("cargo:rerun-if-changed=win32/authenticode_legacy.h");
    println!("cargo:rerun-if-changed=win32/authenticode_vendor.h");
    println!("cargo:rerun-if-changed=win32/authenticode_root1997.h");
    println!("cargo:rerun-if-changed=win32/shlwapi_urls.h");
    println!("cargo:rerun-if-changed=win32/typeinfo.h");
    println!("cargo:rerun-if-changed=win32/typelib_own.h");
    println!("cargo:rerun-if-changed=win32/msft_library.h");
    println!("cargo:rerun-if-changed=win32/msft_registration.h");
    println!("cargo:rerun-if-changed=win32/bitmap32.h");
    println!("cargo:rerun-if-changed=win32/blit32.h");
    println!("cargo:rerun-if-changed=win32/docfile.h");
    println!("cargo:rerun-if-changed=win32/cfb_writer.h");
    println!("cargo:rerun-if-changed=win32/com_stream.h");
    println!("cargo:rerun-if-changed=msvcrt.asm");
    println!("cargo:rerun-if-changed=win32/profile.rc");
    println!("cargo:rerun-if-changed=registry_notify.h");
    println!("cargo:rerun-if-changed=registry_hive.h");
    println!("cargo:rerun-if-changed=registry_app.h");
    println!("cargo:rerun-if-changed=registry_store.h");
    println!("cargo:rerun-if-changed=registry_security.h");
    println!("cargo:rerun-if-changed=win32/variant_time.h");
    println!("cargo:rerun-if-changed=win32/system_time.h");
    println!("cargo:rerun-if-changed=win32/key_security.h");
    println!("cargo:rerun-if-changed=registry_hardware.h");
    println!("cargo:rerun-if-changed=win32/smbios.h");
    println!("cargo:rerun-if-changed=registry_transaction.h");
    println!("cargo:rerun-if-changed=win32/nt_registry.h");
    println!("cargo:rerun-if-changed=win32/process_heap.h");
    println!("cargo:rerun-if-changed=win32/heap_walk.h");
    println!("cargo:rerun-if-changed=win32/error_report.h");
    println!("cargo:rerun-if-changed=running_table.h");
    println!("cargo:rerun-if-changed=automation_server.h");
    for header in ["automation_abi.h", "automation_late.h", "automation_lookup.h", "automation_wire.h", "automation_proxy.h", "automation_callback.h", "automation_reader.h", "remote.h"] {
        println!("cargo:rerun-if-changed={header}");
    }
    println!("cargo:rerun-if-changed=local_activation.h");
    println!("cargo:rerun-if-changed=bind_context.h");
    println!("cargo:rerun-if-changed=keyboard.h");
    println!("cargo:rerun-if-changed=win32/extended_keys.h");
    println!("cargo:rerun-if-changed=appv_registry.h");
    println!("cargo:rerun-if-changed=appv_files.h");
    println!("cargo:rerun-if-changed=appv_msi.h");
    println!("cargo:rerun-if-changed=appv_language.h");
    println!("cargo:rerun-if-changed=dos_path.h");
    println!("cargo:rerun-if-changed=dos_path_narrow.h");
    println!("cargo:rerun-if-changed=qi_search.h");
    println!("cargo:rerun-if-changed=path_names.h");
    println!("cargo:rerun-if-changed=system_parameters.h");
    println!("cargo:rerun-if-changed=crt_exit.h");
    println!("cargo:rerun-if-changed=gdi_pending.h");
    println!("cargo:rerun-if-changed=gdi_mapping.h");
    println!("cargo:rerun-if-changed=gdi_shapes.h");
    println!("cargo:rerun-if-changed=gdi_curves.h");
    println!("cargo:rerun-if-changed=gdi_frames.h");
    println!("cargo:rerun-if-changed=win32/shell_link.h");
    println!("cargo:rerun-if-changed=win32/shell_shortcut.h");
    println!("cargo:rerun-if-changed=win32/shell_document.h");
    println!("cargo:rerun-if-changed=win32/link_properties.h");
    println!("cargo:rerun-if-changed=win32/propvariant.h");
    println!("cargo:rerun-if-changed=win32/property_keys.h");
    println!("cargo:rerun-if-changed=win32/package_menu.h");
    println!("cargo:rerun-if-changed=gdi_raster.h");
    println!("cargo:rerun-if-changed=monitor.h");
    println!("cargo:rerun-if-changed=display_config.h");
    println!("cargo:rerun-if-changed=gdi_wgl.h");
    println!("cargo:rerun-if-changed=display_name.h");
    println!("cargo:rerun-if-changed=d2d_effects.h");
    println!("cargo:rerun-if-changed=d2d_graph.h");
    println!("cargo:rerun-if-changed=d2d_bitmap.h");
    println!("cargo:rerun-if-changed=d2d_svg.h");
    println!("cargo:rerun-if-changed=d2d_mesh.h");
    println!("cargo:rerun-if-changed=d2d_brush.h");
    println!("cargo:rerun-if-changed=d2d_path.h");
    println!("cargo:rerun-if-changed=d2d_blend.h");
    println!("cargo:rerun-if-changed=d2d_stroke.h");
    println!("cargo:rerun-if-changed=d2d_blur.h");
    println!("cargo:rerun-if-changed=d2d_combine.h");
    println!("cargo:rerun-if-changed=d2d_layer.h");
    println!("cargo:rerun-if-changed=d2d_geometry.h");
    println!("cargo:rerun-if-changed=wic_stream.h");
    println!("cargo:rerun-if-changed=wic_types.h");
    println!("cargo:rerun-if-changed=wic_encode.h");
    println!("cargo:rerun-if-changed=d2d_state.h");
    println!("cargo:rerun-if-changed=dwrite.h");
    println!("cargo:rerun-if-changed=dwrite_factory6.h");
    println!("cargo:rerun-if-changed=dwrite_layout.h");
    println!("cargo:rerun-if-changed=dwrite_inline.h");
    println!("cargo:rerun-if-changed=dwrite_services.h");
    println!("cargo:rerun-if-changed=dwrite_font3.h");
    println!("cargo:rerun-if-changed=dwrite_logfont.h");
    println!("cargo:rerun-if-changed=dwrite_typography.h");
    println!("cargo:rerun-if-changed=dwrite_raster.h");
    println!("cargo:rerun-if-changed=dwrite_fonts.h");
    println!("cargo:rerun-if-changed=dwrite_installed.h");
    println!("cargo:rerun-if-changed=dwrite_fallback.h");
    println!("cargo:rerun-if-changed=dwrite_analysis.h");
    println!("cargo:rerun-if-changed=unicode_text.h");
    println!("cargo:rerun-if-changed=unicode_text.inc");
    println!("cargo:rerun-if-changed=unicode_normal_tables.inc");
    println!("cargo:rerun-if-changed=unicode_script_tables.inc");
    println!("cargo:rerun-if-changed=win32/uia_ids.inc");
    println!("cargo:rerun-if-changed=win32/uri.h");
    println!("cargo:rerun-if-changed=win32/uri_parts.h");
    println!("cargo:rerun-if-changed=dwrite_face.h");
    println!("cargo:rerun-if-changed=dwrite_file.h");
    println!("cargo:rerun-if-changed=dwrite_outline.h");
    println!("cargo:rerun-if-changed=dwrite_custom.h");
    println!("cargo:rerun-if-changed=dwrite_color.h");
    println!("cargo:rerun-if-changed=dwrite_color_runs.h");
    println!("cargo:rerun-if-changed=dwrite_local.h");
    println!("cargo:rerun-if-changed=wic_transform.h");
    println!("cargo:rerun-if-changed=uniscribe.h");
    println!("cargo:rerun-if-changed=../libfont/src/ttf.rs");
    println!("cargo:rerun-if-changed=../libfont/src/cff.rs");
    println!("cargo:rerun-if-changed=d2d_author.h");
    println!("cargo:rerun-if-changed=dxgi_surface.h");
    println!("cargo:rerun-if-changed=d3d11");
    println!("cargo:rerun-if-changed=dcomp");
    println!("cargo:rerun-if-env-changed=WXE_GRAPHICS_STATS");
    println!("cargo:rerun-if-changed=graphics_stats.h");
    println!("cargo:rerun-if-changed=gdi_text.h");
    println!("cargo:rerun-if-changed=text_fallback.h");
    println!("cargo:rerun-if-changed=fixed_font.h");
    println!("cargo:rerun-if-changed=clip_hole.h");
    println!("cargo:rerun-if-changed=win32/list_ansi64.h");
    println!("cargo:rerun-if-changed=gdi_large_text.h");
    println!("cargo:rerun-if-changed=glyph_coverage.h");
    println!("cargo:rerun-if-changed=layer_pixels.h");
    println!("cargo:rerun-if-changed=gdi_draw_ex.h");
    println!("cargo:rerun-if-changed=gdi_ellipsis.h");
    println!("cargo:rerun-if-changed=win32/currency_format.h");
    println!("cargo:rerun-if-changed=win32/common_dialog.h");
    println!("cargo:rerun-if-changed=gdi_selected.h");
    println!("cargo:rerun-if-changed=gdi_font_files.h");
    println!("cargo:rerun-if-changed=gdi_mono_metrics.h");
    println!("cargo:rerun-if-changed=gdi_ext_text.h");
    println!("cargo:rerun-if-changed=gdi_record.h");
    println!("cargo:rerun-if-changed=gdi_dib_brush.h");
    println!("cargo:rerun-if-changed=gdi_record_text.h");
    println!("cargo:rerun-if-changed=win32/metafile/hooks.h");
    println!("cargo:rerun-if-changed=win32/metafile/metafile.h");
    println!("cargo:rerun-if-changed=shell_folders.h");
    println!("cargo:rerun-if-changed=folder_paths.h");
    println!("cargo:rerun-if-changed=known_folder_data.h");
    println!("cargo:rerun-if-changed=taskbar_com.h");
    println!("cargo:rerun-if-changed=known_folder_com.h");
    println!("cargo:rerun-if-changed=free_marshaler.h");
    println!("cargo:rerun-if-changed=global_table.h");
    println!("cargo:rerun-if-changed=agile.h");
    println!("cargo:rerun-if-changed=win32/gdiplus_types.h");
    println!("cargo:rerun-if-changed=win32/gdiplus_font.h");
    println!("cargo:rerun-if-changed=win32/gdiplus_text.h");
    println!("cargo:rerun-if-changed=custom_marshal.h");
    println!("cargo:rerun-if-changed=com_log.h");
    println!("cargo:rerun-if-changed=context_threading.h");
    println!("cargo:rerun-if-changed=moniker.h");
    println!("cargo:rerun-if-changed=textmetrics.h");
    println!("cargo:rerun-if-changed=shell_items.h");
    println!("cargo:rerun-if-changed=shell_properties.h");
    println!("cargo:rerun-if-changed=window_store.h");
    println!("cargo:rerun-if-changed=storage_probe.h");
    println!("cargo:rerun-if-changed=win32/storage/storage.h");
    for header in ["shapes", "objects", "brush", "graphics", "image", "emfplus"] {
        println!("cargo:rerun-if-changed=win32/gdiplus/{header}.h");
    }
    println!("cargo:rerun-if-changed=win32/gdiplus_types.h");
    println!("cargo:rerun-if-changed=win32/storage/storage_com.h");
    println!("cargo:rerun-if-changed=open_dialog.h");
    println!("cargo:rerun-if-changed=win32/item_array.h");
    println!("cargo:rerun-if-changed=win32/hlink.h");
    println!("cargo:rerun-if-changed=identity.h");
    println!("cargo:rerun-if-env-changed=NASM");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("msvcrt.bin");
    let status = Command::new(env::var_os("NASM").unwrap_or_else(|| "nasm".into()))
        .args(["-f", "bin", "msvcrt.asm", "-o"])
        .arg(out)
        .status()
        .expect("assembling the Win64 CRT requires NASM");
    assert!(status.success(), "failed to assemble WXE CRT");
    keyboard_tables::generate();
    build_lzx();
    write_bitmap_font();
    build_graphics();
    win32::build();
    describe_files();
}

/// font.h for gdi.c of both widths, which draw with it without a font host.
fn write_bitmap_font() {
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let font = "../../kernel/src/graphics/font_8x16.bin";
    println!("cargo:rerun-if-changed={font}");
    let glyphs = std::fs::read(font).expect("reading the anyOS bitmap font");
    assert_eq!(glyphs.len(), 95 * 16);
    let bytes = glyphs
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",");
    std::fs::write(
        dir.join("font.h"),
        format!("static const unsigned char glyphs[] = {{{bytes}}};"),
    )
    .unwrap();
}

/// Tells builds of WXE apart by the files that they put on drive C.
fn describe_files() {
    use std::hash::Hasher;
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|kind| ["dll", "exe", "winmd"].iter().any(|k| kind == *k)))
        .collect();
    files.sort();
    let mut hash = std::hash::DefaultHasher::new();
    for file in files {
        hash.write(file.file_name().unwrap().as_encoded_bytes());
        hash.write(&std::fs::read(file).unwrap());
    }
    println!("cargo:rustc-env=WXE_RUNTIME_FILES={:016x}", hash.finish());
}

// A normal PE DLL keeps painting, bitmap storage and per-process handles
// in the Windows process. Build private import libraries from our own WXE
// exports. Neither a Windows SDK nor any Microsoft DLLs are involved.
fn build_graphics() {
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    winmd::generate(&dir);
    println!("cargo:rerun-if-changed=win32/appmodel.h");
    println!("cargo:rerun-if-changed=win32/package_identity.h");
    println!("cargo:rerun-if-changed=win32/msix_archive.h");
    println!("cargo:rerun-if-changed=win32/msix_deploy.h");
    println!("cargo:rerun-if-changed=win32/xml_query.h");
    println!("cargo:rerun-if-changed=win32/trust_store.h");
    println!("cargo:rerun-if-changed=win32/package_inventory.h");
    println!("cargo:rerun-if-changed=win32/package_manager.h");
    println!("cargo:rerun-if-changed=win32/event_trace.c");
    println!("cargo:rerun-if-changed=win32/property_value.h");
    println!("cargo:rerun-if-changed=win32/app_settings.h");
    println!("cargo:rerun-if-changed=win32/app_folders.h");
    println!("cargo:rerun-if-changed=win32/view_settings.h");
    println!("cargo:rerun-if-changed=win32/network_profile.h");
    println!("cargo:rerun-if-changed=win32/composition.h");
    println!("cargo:rerun-if-changed=win32/visual.h");
    println!("cargo:rerun-if-changed=win32/composition_device.h");
    println!("cargo:rerun-if-changed=win32/composition_surface.h");
    println!("cargo:rerun-if-changed=win32/surface_brush.h");
    println!("cargo:rerun-if-changed=win32/core_application.h");
    println!("cargo:rerun-if-changed=win32/api_information.h");
    println!("cargo:rerun-if-changed=win32/ro_error.h");
    println!("cargo:rerun-if-changed=win32/ndr_object.h");
    println!("cargo:rerun-if-changed=win32/ndr_com.h");
    println!("cargo:rerun-if-changed=win32/user_marshal.h");
    println!("cargo:rerun-if-changed=win32/dispatch_rpc.h");
    println!("cargo:rerun-if-changed=win32/system_proxy.h");
    println!("cargo:rerun-if-changed=win32/proxy32.asm");
    println!("cargo:rerun-if-changed=proxy64.asm");
    println!("cargo:rerun-if-changed=win32/registry_api.h");
    println!("cargo:rerun-if-changed=win32/registry_shell.h");
    println!("cargo:rerun-if-changed=win32/process_names32.h");
    println!("cargo:rerun-if-changed=process_names.h");
    println!("cargo:rerun-if-changed=processor_caches.h");
    println!("cargo:rerun-if-changed=win32/nt_object.h");
    println!("cargo:rerun-if-changed=win32/device_notify.h");
    println!("cargo:rerun-if-changed=win32/raw_input.h");
    println!("cargo:rerun-if-changed=win32/window64.h");
    println!("cargo:rerun-if-changed=win32/window_icon64.h");
    println!("cargo:rerun-if-changed=win32/raw_buffer.h");
    println!("cargo:rerun-if-changed=win32/mdi64.h");
    println!("cargo:rerun-if-changed=win32/number_format.h");
    println!("cargo:rerun-if-changed=win32/property_sheet64.h");
    println!("cargo:rerun-if-changed=win32/static_image64.h");
    println!("cargo:rerun-if-changed=win32/date_text.h");
    println!("cargo:rerun-if-changed=win32/apc.h");
    println!("cargo:rerun-if-changed=win32/menu_info64.h");
    println!("cargo:rerun-if-changed=win32/user_helpers64.h");
    println!("cargo:rerun-if-changed=win32/ansi_user.h");
    println!("cargo:rerun-if-changed=win32/dialog_items.h");
    println!("cargo:rerun-if-changed=win32/dialog_arrows.h");
    println!("cargo:rerun-if-changed=win32/shell_files.h");
    println!("cargo:rerun-if-changed=win32/process_state.h");
    println!("cargo:rerun-if-changed=win32/oem_text.h");
    println!("cargo:rerun-if-changed=win32/shlwapi_urls.h");
    println!("cargo:rerun-if-changed=gdi_extra.h");
    println!("cargo:rerun-if-changed=win32/erase64.h");
    println!("cargo:rerun-if-changed=gdi_rop.h");
    println!("cargo:rerun-if-changed=shell_drop.h");
    println!("cargo:rerun-if-changed=win32/locale_regions.h");
    println!("cargo:rerun-if-changed=win32/safearray.h");
    println!("cargo:rerun-if-changed=win32/record_info.h");
    println!("cargo:rerun-if-changed=win32/typelib_file.h");
    println!("cargo:rerun-if-changed=win32/typelib_format.h");
    println!("cargo:rerun-if-changed=win32/create_error.h");
    println!("cargo:rerun-if-changed=win32/crt_names.h");
    println!("cargo:rerun-if-changed=win32/narrow_environ.h");
    println!("cargo:rerun-if-changed=win32/focus64.h");
    println!("cargo:rerun-if-changed=win32/dispatch64.h");
    println!("cargo:rerun-if-changed=win32/extract_icon.h");
    println!("cargo:rerun-if-changed=win32/system_cursors.h");
    println!("cargo:rerun-if-changed=win32/resource_cursor.h");
    println!("cargo:rerun-if-changed=win32/stock_icons.h");
    println!("cargo:rerun-if-changed=win32/window_info64.h");
    println!("cargo:rerun-if-changed=win32/power_notify.h");
    println!("cargo:rerun-if-changed=win32/power_caps.h");
    println!("cargo:rerun-if-changed=win32/web_document.h");
    println!("cargo:rerun-if-changed=win32/web_view.h");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    println!("cargo:rerun-if-env-changed=LLD_LINK");
    println!("cargo:rerun-if-env-changed=CLANG");
    build_msi_host(&dir);
    font_tables::generate(&dir);
    root_certificates::generate(&dir);
    anchors::generate(&dir);
    println!("cargo:rerun-if-changed=../libhttps/https.c");
    println!("cargo:rerun-if-changed=win32/tls_chain.h");
    println!("cargo:rerun-if-changed=win32/server_check.h");
    println!("cargo:rerun-if-changed=win32/tls_revocation.h");
    println!("cargo:rerun-if-changed=win32/cert_store.h");
    let nls = Command::new("python3")
        .arg("win32/nls.py")
        .arg(dir.join("nls.inc"))
        .status()
        .expect("generating shared Unicode properties");
    assert!(nls.success(), "WXE Unicode property generator failed");
    println!("cargo:rerun-if-changed=win32/codepages.py");
    println!("cargo:rerun-if-changed=win32/codepages.h");
    println!("cargo:rerun-if-changed=win32/codepages.c");
    let pages = Command::new("python3")
        .arg("win32/codepages.py")
        .arg(dir.join("codepages.inc"))
        .status()
        .expect("generating code pages");
    assert!(pages.success(), "WXE code page generator failed");
    // Ordinal comparisons map one UTF-16 code unit at a time. Never expand
    // a character into multiple units or consult the build host's locale.
    let mut uppercase = String::new();
    let mut lowercase = String::new();
    for code in 128..=u16::MAX as u32 {
        let Some(ch) = char::from_u32(code) else {
            continue;
        };
        let mut lower = ch.to_lowercase();
        let first = lower.next().unwrap();
        if first != ch && first.len_utf16() == 1 && lower.next().is_none() {
            lowercase.push_str(&format!("{{{code},{}}},\n", first as u32));
        }
        let mut mapped = ch.to_uppercase();
        let upper = mapped.next().unwrap();
        if upper != ch && upper.len_utf16() == 1 && mapped.next().is_none() {
            uppercase.push_str(&format!("{{{code},{}}},\n", upper as u32));
        }
    }
    std::fs::write(dir.join("uppercase.inc"), uppercase).unwrap();
    std::fs::write(dir.join("lowercase.inc"), lowercase).unwrap();
    let mut link = Command::new(&linker);
    link.current_dir(&dir).args([
        "/dll",
        "/noentry",
        "/nodefaultlib",
        "/machine:x64",
        "/timestamp:0",
        "/base:0x230000000",
        "/out:wxegdi.dll",
        "/map:wxegdi.map", // names the places that error_report.c reports
        "/ignore:4217",
    ]);
    for (dll, names) in [
        (
            "kernel32",
            "LockFile UnlockFile CreateFileA GetLongPathNameW GetVolumeInformationW GetOverlappedResult SetFileTime ExitThread CreateToolhelp32Snapshot Process32FirstW Process32NextW Thread32First Thread32Next SetFileInformationByHandle WxePeers WxeDesktopLanguage WxeProcessQuery WxeProcessTimes WxeSuspend WxeDebug WxeStackGuard WxeListDirectory WxeFileInformation WxeSystemTimes WxeConsoleScreen WxeConsoleOpen WxeConsoleClose WxeConsoleKeys WxeConsoleLine GetConsoleMode WxeConsoleBytes WxeConsoleProcesses WxeConsoleEvents GetConsoleOutputCP WriteConsoleW SetStdHandle GetDiskFreeSpaceExW AcquireSRWLockExclusive ReleaseSRWLockExclusive VirtualProtect WxeResumeThread WxeRemoteMemory WxePriorityClass WxeRestrict VirtualFree ReleaseSemaphore ReleaseMutex OpenThread HeapDestroy CreateMutexW WxeLookupAddress WxeObjectInfo WxeEnvironmentBlock GetFinalPathNameByHandleW GetProcessId DuplicateHandle VirtualAlloc VirtualFree PostQueuedCompletionStatus WaitForMultipleObjectsEx GetLogicalDrives GetACP GetOEMCP GetModuleHandleExA GetModuleHandleW GetFileInformationByHandle VirtualQuery WxeFindResource WxeFindResourceLanguage IsBadReadPtr GetModuleFileNameA GetModuleFileNameW GetCurrentProcess GetCurrentProcessId GetProcessId GetSystemInfo MultiByteToWideChar WideCharToMultiByte WxeToWide WxeFromWide SetFilePointer SetFilePointerEx SetEndOfFile FlushFileBuffers GetStdHandle ExitProcess WxeExitProcess WriteFile CreateDirectoryW MoveFileExW DeleteFileW RemoveDirectoryW GetTempFileNameW GetTempPathW GetCurrentDirectoryW GetFullPathNameW HeapAlloc HeapFree HeapReAlloc MapViewOfFile UnmapViewOfFile GetProcessHeap WxeHeapSize WxeRawAlloc WxeRawFree WxeRawSize WxeRawNext WxeRawRealloc WxeRpc WxeService WxeGlobalAtom WxeRestartList GetComputerNameW GetFileAttributesA GetFileAttributesW GetFileAttributesExW SetFileAttributesW FindFirstFileW FindNextFileW FindClose GetFileSizeEx CreateFileW ReadFile CloseHandle SetLastError GetLastError GetCurrentThreadId EnterCriticalSection LeaveCriticalSection WxeKeyboardLayout WxeCurrentPrincipal WxeBoundFile WxeActivation InitializeCriticalSectionEx DeleteCriticalSection WxeNamedPrincipal WxeMakeDirectory WxeFileRights WxeObjectSecurity WxeCurrentProcessQuery WxeProcessPrincipal WxeNativeExitCode OpenProcess WxeNativeProcessId WxeNativeDuplicate WxeExpandProfileEnvironment WxeRandomStrong WxeCpuAffinity WxeMapViewAt CreateFileMappingW SetCurrentDirectoryW SetEnvironmentVariableW WxeMemoryStats WxeSmbios WxePowerQuery WxeUserKey LocalFree WxePlayback WxeLocalHostName WxeLocalUserName FlsAlloc FlsGetValue FlsSetValue FlsFree QueryPerformanceCounter QueryPerformanceFrequency GetSystemTimeAsFileTime CreateThread CreateEventW SetEvent ResetEvent WxeLicenseStart WxeHttpStart WxeOpenPage WxeNetworkInfo ExpandEnvironmentStringsW GetStartupInfoW GetThreadTimes WxeSpawnChild WxeLoadLibraryA WxeLoadLibraryW WxeFreeLibrary WxePollIdle WxePollChild WxeTerminateChild WxeMsiStart WxePipe WxeNamedPipe WxeDescriptor WxePeek WxeReadFile WxeWriteFile GetFileType WxeCloseHandle WxeWaitForSingleObject WxeWaitAll WxeWaitAny WxeWaitNews WxeRegistryWatch WxeRegistryStore WxeWaitWord WxeWakeWord WxeTell WxeLookupAddress WxeInetCall GetCommandLineA GetCommandLineW LoadLibraryA LoadLibraryW FreeLibrary SwitchToThread LoadLibraryExW GetProcAddress Sleep GetEnvironmentVariableW OutputDebugStringA Module32FirstW Module32NextW WxeSnapshotHeap WxePower CreateSemaphoreW GetThreadPriority SetThreadPriority",
        ),
        ("user32", "RegisterClipboardFormatW WxeNativeSetTextW WxeNativeSetTextA WxeNativeGetTextW WxeNativeGetTextA WxeNativeTextLengthW WxeNativeTextLengthA AddClipboardFormatListener RemoveClipboardFormatListener WxeNativeClientRect WxeNativeWindowRect WxeNativeClientToScreen WxeNativeScreenToClient MessageBoxW GetDpiForWindow SetWindowTextW SetWindowTextA GetWindowTextW GetWindowTextA GetWindowTextLengthW GetWindowTextLengthA WxeRelatedWindow LoadStringW GetClipboardFormatNameW LoadAcceleratorsW GetSysColor GetForegroundWindow GetCursorPos WxeNativeCursorPos WxeSetWindowPos WxeRaiseWindow WxeCreateWindowExA WxeCreateWindowExW WxeGetParent WxeGetKeyState GetNextDlgTabItem WxeGetFocus WxeSetFocus GetDlgItem WxeClipboardSequenceNumber WxeClipboardText WxeEnableWindow WxeShowWindow WxeDeviceChange WxeIsWindowEnabled WxeSendMessageA WxeSendMessageW WxeControlFont TranslateMessage WxeDispatchMessageA WxeDispatchMessageW WxePrimaryInsets WxeClientFrame IsProcessDPIAware SetProcessDpiAwarenessContext GetDpiForSystem GetSystemMetrics GetSystemMetricsForDpi WxeGetSurface ClientToScreen ScreenToClient GetClientRect GetWindowRect IsWindowVisible RegisterWindowMessageW WxeDestroyWindow WxeWindowOwner WxeUpdateRegion WxeValidateRect WxeTryMessage WxePostQuit WxeSetCursorVisible WxeRegisterClassA WxeRegisterClassW WxeWindowClassAtom WxeLookupClassW WxeGpuFill WxeVenusCaps WxeWindowRegion WxeChildLayer WxeChildSprites WxeSvgRender WxeWindowIcon WxeWindowMenu WxeWindowStyle WxeWindowRelation WxeLayerPixels WxeWindowProgress WxeControlPixels WxeReparentChild WxeTranslateResourceAcceleratorW WxeInvalidateRect WxeNotifyIcon"),
        ("ntdll", "WxeNtQueryInformationProcess WxeNtQuerySystemInformation NtTerminateProcess RtlGetVersion RtlGetCurrentPeb WxeNtClose WxeNtCreateFile NtOpenKeyEx NtCreateKey NtClose NtDeleteKey NtFlushKey NtSetValueKey NtDeleteValueKey NtQueryValueKey NtQueryKey NtEnumerateValueKey NtEnumerateKey NtNotifyChangeKey"),
        ("comdlg32", "WxeOpenFileNameW WxeSaveFileNameW WxeDialogError"),
        ("advapi32", "RegOpenKeyExW RegQueryValueExW RegCloseKey RegCreateKeyExW RegSetValueExW RegDeleteValueW"),
        ("ole32", "CoCreateGuid CoTaskMemAlloc CoTaskMemFree"),
        ("gdi32", "SetDIBitsToDevice WxeGetDisplayCaps WxeDrawTextMask"),
        ("api-ms-win-crt-locale-l1-1-0", "___mb_cur_max_func WxeDecimalPoint"),
        ("ucrtbase", "_get_osfhandle __p__fmode _errno memcpy memset memcmp memmove malloc realloc free calloc __acrt_iob_func _wfindfirst64 _wfindnext64"),
    ] {
        let def = format!("{dll}.def");
        let lib = format!("{dll}.lib");
        std::fs::write(
            dir.join(&def),
            format!("LIBRARY {dll}.dll\nEXPORTS\n{}\n", names.replace(' ', "\n")),
        )
        .unwrap();
        let status = Command::new(&linker)
            .current_dir(&dir)
            .args([
                "/lib",
                "/machine:x64",
                &format!("/def:{def}"),
                &format!("/out:{lib}"),
            ])
            .status()
            .expect("WXE requires lld-link");
        assert!(status.success(), "creating {lib}");
        if dll != "advapi32" {
            link.arg(lib);
        }
    }
    println!("cargo:rerun-if-changed=win32/managed_host.c");
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding",
               "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/managed_host.c", "-o"])
        .arg(dir.join("managed_host.obj"))
        .status().expect("compiling managed startup").success());
    assert!(Command::new(&linker).current_dir(&dir)
        .args(["/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console", "/timestamp:0",
               "/out:wxemanaged.exe", "managed_host.obj", "kernel32.lib"])
        .status().expect("linking managed startup").success());
    println!("cargo:rerun-if-changed=schtasks.asm");
    assert!(Command::new(env::var_os("NASM").unwrap_or_else(|| "nasm".into()))
        .args(["-f", "win64", "schtasks.asm", "-o"])
        .arg(dir.join("schtasks.obj"))
        .status().expect("assembling schtasks").success());
    assert!(Command::new(&linker).current_dir(&dir)
        .args(["/nodefaultlib", "/entry:start", "/subsystem:console", "/timestamp:0",
               "/out:schtasks.exe", "schtasks.obj", "kernel32.lib"])
        .status().expect("linking schtasks").success());
    println!("cargo:rerun-if-changed=win32/stdio_files.h");
    println!("cargo:rerun-if-changed=win32/lowio.h");
    println!("cargo:rerun-if-changed=win32/descriptor_mode.h");
    println!("cargo:rerun-if-changed=win32/stdio_more64.h");
    println!("cargo:rerun-if-changed=win32/shell_files.h");
    println!("cargo:rerun-if-changed=win32/directory_watch.h");
    println!("cargo:rerun-if-changed=exception64.asm");
    println!("cargo:rerun-if-changed=unwind64.h");
    println!("cargo:rerun-if-changed=threadpool_timer.h");
    println!("cargo:rerun-if-changed=dbghelp.h");
    println!("cargo:rerun-if-changed=cxxframe.h");
    println!("cargo:rerun-if-changed=rtti64.h");
    let gate = dir.join("exception64.obj");
    let status = Command::new(env::var_os("NASM").unwrap_or_else(|| "nasm".into()))
        .args(["-f", "win64", "exception64.asm", "-o"])
        .arg(&gate)
        .status()
        .expect("assembling the Win64 exception entry requires NASM");
    assert!(status.success(), "assembling the WXE exception entry");
    link.args(win32::inflater(&dir, "x86_64-pc-windows-msvc", "64"));
    link.args(schannel_build::schannel(&dir));
    link.args(win32::verification(&dir, "x86_64-pc-windows-msvc", "64"));
    let proxy = dir.join("proxy64.obj");
    let status = Command::new(env::var_os("NASM").unwrap_or_else(|| "nasm".into()))
        .args(["-f", "win64", "proxy64.asm", "-o"])
        .arg(&proxy)
        .status()
        .expect("assembling the COM proxy entries requires NASM");
    assert!(status.success(), "assembling the COM proxy entries");
    link.arg(proxy);
    link.arg(gate).args([
        "/export:RtlCaptureContext",
        "/export:RtlRestoreContext",
        "/export:KiUserExceptionDispatcher",
        "/export:RtlRaiseException",
        "/export:RaiseException",
        "/export:_CxxThrowException",
    ]);
    let mut jobs = compile_jobs::Jobs::new();
    for source in [
        "exception",
        "error_report",
        "resource_write",
        "rtti_throw",
        "dispatcher",
        "process",
        "completion",
        "messages",
        "scroll_state",
        "tree_view",
        "header_control",
        "combo_ex",
        "rebar",
        "print_window",
        "folder_dialog",
        "dialog_owner",
        "priority_boost",
        "dialog_controls",
        "print_dialogs",
        "network_places",
        "console_line",
        "image_list_stream",
        "clipboard_chain",
        "font_families64",
        "drag_image",
        "color_dialog",
        "font_dialog",
        "status_bar",
        "scroll_control",
        "shell_text",
        "static_box",
        "std_images",
        "tool_bar",
        "list_view",
        "pointer",
        "input_method",
        "message_beep64",
        "caret64",
        "token",
        "sddl",
        "sddl_text",
        "math",
        "strtod",
        "random",
        "menu",
        "hls",
        "licensing",
        "memory_status",
        "heap_size",
        "rpc",
        "ndr",
        "nt_string",
        "nt_avl",
        "crypt",
        "cert_usage",
        "authenticode",
        "wintrust",
        "schannel",
        "server_check",
        "rstrtmgr",
        "msdelta",
        "bcrypt",
        "bcrypt_ecdsa",
        "cng_functions",
        "nls",
        "ldr",
        "draw_state",
        "hid",
        "find",
        "private_profile",
        "cabinet",
        "setup_inf",
        "calendar",
        "version",
        "resource",
        "actctx",
        "program_manifest",
        "icons",
        "icon_bits",
        "png",
        "glyph_text",
        "metafile/file",
        "metafile/play",
        "metafile/record",
        "gdiplus",
        "gdiplus_window",
        "gdiplus_font",
        "gdiplus_format",
        "gdiplus_text",
        "gdiplus/codecs",
        "crypt_text",
        "gdiplus/attributes",
        "gdiplus/blend",
        "gdiplus/brush",
        "gdiplus/draw",
        "gdiplus/emfplus_objects",
        "gdiplus/emfplus_record",
        "gdiplus/region_data",
        "gdiplus/image_palette",
        "gdiplus/metafile",
        "gdiplus/gradient",
        "gdiplus/image_draw",
        "gdiplus/image_format",
        "gdiplus/image_info",
        "gdiplus/matrix",
        "gdiplus/path",
        "gdiplus/path_api",
        "gdiplus/path_iterator",
        "gdiplus/pen",
        "gdiplus/raster",
        "gdiplus/region",
        "gdiplus/region_api",
        "gdiplus/state",
        "gdiplus/stroke",
        "window_class",
        "pipes",
        "children",
        "http",
        "httpapi",
        "property",
        "stream",
        "adapter",
        "address_pairs",
        "tcp_table",
        "netlist",
        "autocomplete",
        "url_zones",
        "pipe_identity",
        "text_services",
        "text_context",
        "text_compartment",
        "app_activation",
        "text_profiles",
        "shell_link",
        "link_properties",
        "propvariant",
        "property_convert",
        "file_info",
        "shell_ansi64",
        "tabbed_text64",
        "recent_documents",
        "crt64",
        "system64",
        "legacy_files64",
        "open_file",
        "attributes_ansi",
        "nt_information",
        "ribbon64",
        "taskdialog64",
        "winspool64",
        "popup_menu64",
        "wbem",
        "msvcrt64",
        "msvcrt_names64",
        "crt_files64",
        "fibers",
        "input64",
        "core_audio",
        "toolhelp",
        "display_driver",
        "multimedia_tasks",
        "video_capture",
        "media_foundation",
        "text_cache",
        "dib_mirror",
        "urls",
        "timer",
        "timer_queue",
        "wer",
        "scrollbar",
        "sax",
        "sax_attributes",
        "sax_reader",
        "sax_writer",
        "crt_checked",
        "crt_checked64",
        "crt_status64",
        "crt_multibyte64",
        "crt_exec64",
        "crt_stream64",
        "remote_thread64",
        "system_calls64",
        "file_security",
        "file_rights",
        "privileges",
        "object_list",
        "shell_calls64",
        "ole_clipboard64",
        "storage/storage_tree",
        "storage/storage_file",
        "storage/storage_store",
        "storage/storage_object",
        "storage/storage_api",
        "storage/storage_types",
        "event_trace",
        "gdi_more64",
        "gdi_drawing64",
        "font_embedding",
        "embedded_opentype",
        "gradient_fill64",
        "input_context64",
        "uia_events64",
        "dde64",
        "theme_calls64",
        "image_list64",
        "ole_values64",
        "threadpool",
        "kernel64",
        "events",
        "event_log",
        "slist",
        "gdi",
        "d2d",
        "wic",
        "wic_encode",
        "d3d11/adapter",
        "d3d11/card",
        "d3d11/context",
        "d3d11/cpu_surface",
        "d3d11/d2d_access",
        "d3d11/device",
        "d3d11/device10",
        "d3d11/dxgi_device",
        "d3d11/factory",
        "d3d11/object",
        "d3d11/provider",
        "d3d11/queue_buffers",
        "d3d11/state",
        "d3d11/swap_buffers",
        "d3d11/swap_create",
        "d3d11/swap_fullscreen",
        "d3d11/swap_present",
        "d3d11/swapchain",
        "d3d11/texture",
        "d3d11/view",
        "dcomp/device",
        "dcomp/draw",
        "dcomp/matrix",
        "dcomp/scene",
        "dcomp/surface",
        "dcomp/surface_factory",
        "dcomp/target",
        "dcomp/value",
        "dcomp/visual",
        "d3d9",
        "profile",
        "crt_exit",
        "strings",
        "services",
        "registry",
        "cfgmgr32",
        "device_info",
        "once",
        "rtl_bitmap",
        "aligned",
        "stdio",
        "typeinfo",
        "apartment",
        "winrt",
        "winrt/object",
        "winrt/async",
        "winrt/text",
        "winrt/streams",
        "winrt/headers",
        "winrt/content",
        "winrt/message",
        "winrt/client",
        "winrt/key_credentials",
        "ro_metadata",
        "lsa",
        "url_cache",
        "power",
        "appmodel",
        "trust_store",
        "msix_archive",
        "msix_deploy",
        "package_menu",
        "xml_query",
        "package_identity",
        "package_inventory",
        "package_manager",
        "packages",
        "format",
        "com",
        "automation_reader64",
        "atl",
        "accprop",
        "departing",
        "window_text",
        "device_callback",
        "decimal64",
        "clr_runtime",
        "paths_ansi",
        "processors",
        "buffered_paint",
        "pe_resources",
        "resource_update",
        "theme_queries",
        "flat_scrollbars",
        "text_extents64",
        "ansi_dialogs64",
        "serial_port64",
        "session_windows",
        "stock_icon_info",
        "image_list_object",
        "edit_lines",
        "path_prepare",
        "kernel_calls64",
        "property_memory",
        "auth_identity",
        "gdi_calls64",
        "user_calls64",
        "file_assoc64",
        "url_features64",
        "account_calls64",
        "optional_services64",
        "credential_prompt64",
        "media_type",
        "hlink_text",
        "hlink",
        "hlink_browse",
        "hlink_calls",
        "rpc_names64",
        "media_calls64",
        "uia_lookup",
        "uri",
        "uri_parts",
        "item_array",
        "normalize",
        "item_lists",
        "text_scripts",
        "path_cch",
        "file_changes",
        "scattered_files",
        "binary_type",
        "audio_compression",
        "hardware_profile",
        "display_mode",
        "file_streams",
        "winrt_iid",
        "xml_parser",
        "xml_edit",
        "xmllite",
        "web_services",
        "codepages",
        "ntapi64",
        "remote64",
        "debugging64",
        "dnsquery",
        "ndr_register",
        "user_marshal",
        "dispatch_rpc",
        "system_proxy",
        "service_provider_rpc",
        "persist_rpc",
        "platform64",
        "urlmon64",
        "processor64",
        "console",
        "console_window",
        "console_input",
        "console_events",
        "window_station",
        "directory64",
        "nls_search64",
        "async64",
        "math_hyperbolic",
        "crt_numbers",
        "crt_time32",
        "program_files64",
        "mlang",
        "webbrowser",
        "ole_embed",
        "ole_create",
        "ole_data",
        "credentials",
        "data_protection",
        "access_check",
        "property_keys",
        "property_description",
        "protected_memory",
        "account_admin",
        "safer",
        "placeholder",
        "xml_dom",
        "automation64",
        "automation_strings64",
        "crt_printf",
        "typelib_format",
        "typelib_info",
        "typelib_library",
        "typelib_register",
        "typelib_invoke",
        "typelib_proxy",
        "typelib_record",
        "shlwapi64",
        "indirect_string",
        "keyboard_dll",
        "key_map",
        "automation",
        "secur32",
        "locale",
        "ws2_32",
        "wldap32",
        "wave_out",
        "multimedia_timers",
        "winmm",
        "msi",
    ] {
        let file = match source {
            "rtti_throw" => "rtti_throw.cpp".to_owned(),
            "completion" | "stdio" | "timer" | "timer_queue" | "events" | "messages" | "token" | "sddl" | "event_log" | "sddl_text" | "nls" | "crt_checked" | "ldr" | "draw_state" | "hid" | "find" | "cabinet" | "setup_inf" | "calendar" | "version"
            | "glyph_text" | "resource" | "actctx" | "program_manifest" | "icons" | "icon_bits" | "png" | "gdiplus" | "gdiplus_window" | "gdiplus_font" | "gdiplus_format" | "gdiplus_text" | "crypt_text" | "pipes" | "children" | "http" | "stream" | "adapter" | "address_pairs" | "tcp_table" | "netlist" | "url_zones" | "pipe_identity" | "shell_link" | "link_properties" | "propvariant" | "property_convert" | "file_info" | "shell_ansi64" | "tabbed_text64" | "recent_documents" | "urls" | "winrt" | "ro_metadata" | "lsa" | "url_cache" | "power" | "winrt_iid" | "packages" | "appmodel" | "package_identity" | "package_inventory" | "package_manager" | "msix_archive" | "msix_deploy" | "package_menu" | "xml_query" | "trust_store" | "format" | "autocomplete"
            | "private_profile" | "scroll_state" | "tree_view" | "header_control" | "combo_ex" | "rebar" | "print_window" | "folder_dialog" | "dialog_controls" | "print_dialogs" | "network_places" | "console_line" | "image_list_stream" | "clipboard_chain" | "font_families64" | "drag_image" | "color_dialog" | "font_dialog" | "status_bar" | "static_box" | "std_images" | "tool_bar" | "list_view" | "pointer" | "input_method" | "message_beep64" | "caret64" | "departing" | "window_text" | "device_callback" | "text_services" | "text_context" | "text_compartment" | "app_activation" | "text_profiles" | "decimal64" | "scroll_control" | "shell_text" | "dialog_owner" | "priority_boost"
            | "embedded_opentype" | "font_embedding" | "crypt" | "cert_usage" | "authenticode" | "wintrust" | "schannel" | "server_check" | "rstrtmgr" | "event_trace" | "msdelta" | "bcrypt" | "bcrypt_ecdsa" | "cng_functions"
            | "math" | "strtod" | "random" | "hls" | "menu" | "licensing" | "memory_status" | "heap_size" | "rpc" | "ndr" | "nt_string" | "nt_avl" | "access_check" | "property_keys" | "property_description"
            | "window_station"
            | "toolhelp" | "display_driver" | "multimedia_tasks" | "video_capture" | "media_foundation" | "text_cache" | "paths_ansi" | "wave_out" | "multimedia_timers" | "indirect_string" | "keyboard_dll" | "key_map" | "xml_parser" | "xml_edit" | "xmllite" | "web_services" | "codepages" | "ntapi64" | "remote64" | "debugging64" | "dnsquery" | "ndr_register" | "user_marshal" | "platform64" | "urlmon64" | "processor64" | "console" | "console_window" | "directory64" | "nls_search64" | "async64" | "math_hyperbolic" | "crt_numbers" | "crt_time32" | "program_files64" | "mlang" | "webbrowser" | "ole_embed" | "ole_create" | "ole_data" | "credentials" | "data_protection" | "protected_memory" | "account_admin" | "xml_dom" | "automation" | "automation64" | "automation_strings64" | "window_class" | "accprop" | "clr_runtime" | "processors" | "crt64" | "system64" | "legacy_files64" | "open_file" | "attributes_ansi" | "nt_information" | "ribbon64" | "taskdialog64" | "winspool64" | "popup_menu64" | "wbem" | "msvcrt64" | "msvcrt_names64" | "crt_files64" | "fibers" | "input64" | "core_audio" | "wer" | "scrollbar" | "sax" | "sax_attributes" | "sax_reader" | "sax_writer" | "crt_checked64" | "crt_status64" | "crt_multibyte64" | "crt_exec64" | "crt_stream64" | "remote_thread64" | "system_calls64" | "file_security" | "shell_calls64" | "ole_clipboard64" | "gdi_more64" | "gdi_drawing64" | "gradient_fill64" | "input_context64" | "uia_events64" | "dde64" | "theme_calls64" | "image_list64" | "ole_values64" | "dispatch_rpc" | "system_proxy" | "service_provider_rpc" | "persist_rpc" | "crt_printf" | "typelib_format" | "typelib_info" | "typelib_library" | "typelib_register" | "typelib_invoke" | "typelib_proxy" | "typelib_record" | "resource_write" | "placeholder" | "safer" | "file_rights" | "privileges" | "object_list" | "console_input" | "console_events" | "error_report" | "buffered_paint" | "dib_mirror" | "theme_queries" | "flat_scrollbars" | "session_windows" | "stock_icon_info" | "image_list_object" | "path_prepare" | "path_cch" | "kernel_calls64" | "property_memory" | "uia_lookup" | "auth_identity" | "gdi_calls64" | "user_calls64" | "file_assoc64" | "url_features64" | "account_calls64" | "optional_services64" | "credential_prompt64" | "media_type" | "hlink_text" | "hlink" | "hlink_browse" | "hlink_calls" | "rpc_names64" | "media_calls64" | "uri" | "uri_parts" | "item_array" | "normalize" | "item_lists" | "text_scripts" | "pe_resources" | "resource_update" | "edit_lines" | "text_extents64" | "ansi_dialogs64" | "serial_port64" | "file_changes" | "file_streams" | "scattered_files" | "binary_type" | "hardware_profile" | "display_mode" | "audio_compression" => {
                format!("win32/{source}.c")
            }
            name if ["storage/", "winrt/", "gdiplus/", "metafile/"].iter().any(|dir| name.starts_with(dir)) => format!("win32/{source}.c"),
            _ => format!("{source}.c"),
        };
        let obj = format!("{}.obj", source.replace('/', "_"));
        println!("cargo:rerun-if-changed={file}");
        let mut compile = Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()));
        compile
            .args(env::var_os("WXE_GRAPHICS_STATS").filter(|v| v == "1").map(|_| "-DWXE_GRAPHICS_STATS"))
            .args(match source {
                // Libraries of their own have no error report.
                "secur32" | "locale" | "ws2_32" | "wldap32" | "winmm" | "msi" | "automation" | "atl" | "error_report" => None,
                _ => Some("-DSetLastError=WxeSetLastError"),
            })
            .args(match source {
                // A failed reference cast unwinds through both the C++
                // throw site and the C implementation of __RTDynamicCast.
                "rtti_throw" => &["-fexceptions", "-fno-rtti", "-fno-sized-deallocation"][..],
                "wintrust" | "schannel" | "authenticode" | "bcrypt" | "bcrypt_ecdsa" | "crypt" | "cert_usage" | "package_identity" | "msix_archive" | "msix_deploy" | "credentials" | "data_protection" | "protected_memory" | "winrt_iid" => &[
                    "-I../../third_party/bearssl/inc", "-idirafter", "../libc64/include",
                ],
                _ => &[],
            })
            .args([
                "--target=x86_64-pc-windows-msvc",
                "-ffreestanding",
                "-fno-stack-protector",
                "-fwrapv",
                // Win64 requires unwind data for every non-leaf function. An
                // exception has to cross WXE frames, for example from a
                // failed RPC or a window procedure, to reach its handler.
                "-funwind-tables",
                "-O2",
                "-Wall",
                "-Wextra",
                "-I",
            ])
            .arg(&dir)
            .arg("-c")
            .arg(&file)
            .arg("-o")
            .arg(dir.join(&obj));
        jobs.start(file, &mut compile);
        let base = match source {
            "secur32" => "/base:0x231000000",
            "locale" => "/base:0x232000000",
            "ws2_32" => "/base:0x233000000",
            "wldap32" => "/base:0x237000000",
            "winmm" => "/base:0x236000000",
            "wave_out" => continue, // part of winmm.dll
            "msi" => "/base:0x234000000",
            "automation" => "/base:0x235000000",
            "atl" => "/base:0x239000000",
            _ => {
                link.arg(obj);
                continue;
            }
        };
        jobs.finish(); // this library is linked right away
        let source = if source == "automation" { "oleaut32" } else { source };
        let mut dll = Command::new(&linker);
        dll.current_dir(&dir).args([
            "/dll",
            "/noentry",
            "/nodefaultlib",
            "/machine:x64",
            "/timestamp:0",
            base,
            &format!("/out:{source}.dll"),
            &obj,
        ]);
        if source == "secur32" {
            for name in ["InitSecurityInterfaceA", "InitSecurityInterfaceW",
                "EnumerateSecurityPackagesA", "EnumerateSecurityPackagesW",
                "QuerySecurityPackageInfoA", "QuerySecurityPackageInfoW",
                "AcquireCredentialsHandleA", "AcquireCredentialsHandleW", "FreeCredentialsHandle",
                "InitializeSecurityContextA", "InitializeSecurityContextW", "DeleteSecurityContext",
                "QueryContextAttributesA", "QueryContextAttributesW", "FreeContextBuffer",
                "EncryptMessage", "DecryptMessage", "ApplyControlToken",
                "SspiEncodeStringsAsAuthIdentity", "SspiEncodeAuthIdentityAsStrings", "SspiCopyAuthIdentity",
                "SspiZeroAuthIdentity", "SspiFreeAuthIdentity", "SspiLocalFree", "SspiPrepareForCredWrite"] {
                dll.arg(format!("/export:{name}=wxegdi.{name}"));
            }
        }
        if source == "winmm" {
            println!("cargo:rerun-if-changed=win32/timer_period.h");
            println!("cargo:rerun-if-changed=win32/sound_mixer.h");
            dll.arg("wave_out.obj");
            dll.args(["/export:timeSetEvent=wxegdi.timeSetEvent", "/export:timeKillEvent=wxegdi.timeKillEvent"]);
            for name in ["waveInGetNumDevs", "waveInOpen", "mciSendStringW", "mciGetErrorStringW", "mmioOpenW", "mmioClose", "mmioDescend", "waveInClose", "waveInStart", "waveInStop", "waveInReset", "waveInPrepareHeader", "waveInUnprepareHeader", "waveInAddBuffer"] {
                dll.arg(format!("/export:{name}=wxegdi.{name}"));
            }
            // Both APIs expose the low 32 bits of monotonic milliseconds.
            dll.arg("/export:timeGetTime=kernel32.GetTickCount");
        }
        if source == "secur32" {
            link.arg("secur32.lib"); // GetUserNameW for LookupAccountSidW
        }
        if matches!(source, "secur32" | "locale" | "winmm") {
            dll.arg("kernel32.lib");
        }
        if matches!(source, "ws2_32" | "wldap32" | "msi" | "oleaut32" | "atl") {
            if source == "msi" {
                dll.arg("advapi32.lib");
                println!("cargo:rerun-if-changed=msi_database.h");
                println!("cargo:rerun-if-changed=msi_session.h");
                println!("cargo:rerun-if-changed=msi_properties.h");
                println!("cargo:rerun-if-changed=msi_condition.h");
                println!("cargo:rerun-if-changed=msi_ansi.h");
                println!("cargo:rerun-if-changed=msi_message.h");
                println!("cargo:rerun-if-changed=msi_action.h");
                println!("cargo:rerun-if-changed=msi_cost.h");
                println!("cargo:rerun-if-changed=msi_dirs.h");
                println!("cargo:rerun-if-changed=msi_install.h");
                println!("cargo:rerun-if-changed=msi_interactive.h");
                println!("cargo:rerun-if-changed=msi_registry.h");
                println!("cargo:rerun-if-changed=msi_legacy.h");
                println!("cargo:rerun-if-changed=msi_selfreg.h");
                println!("cargo:rerun-if-changed=msi_list_value.h");
                println!("cargo:rerun-if-changed=msi_signature.h");
                println!("cargo:rerun-if-changed=msi_program.h");
                println!("cargo:rerun-if-changed=msi_readonly.h");
                println!("cargo:rerun-if-changed=msi_schedule.h");
                println!("cargo:rerun-if-changed=msi_assembly.h");
            }
            println!("cargo:rerun-if-changed={source}.def");
            let def = std::fs::canonicalize(format!("{source}.def")).unwrap();
            dll.arg(format!("/def:{}", def.display()));
            if source == "oleaut32" {
                dll.arg("ucrtbase.lib");
                link.arg("oleaut32.lib");
            } else {
                dll.arg("kernel32.lib");
            }
        }
        assert!(dll.status().expect("linking WXE runtime library").success());
    }
    jobs.finish();
    build_msi_service(&dir);
    build_programs(&dir);
    build_service_starter(&dir);
    build_native_images(&dir);
    build_package_installer(&dir);
    build_dism(&dir);
    build_powershell(&dir);
    build_mscoree(&dir);
    build_xinput(&dir);
    // Export-only DLL. Forwarding to WS2_32 keeps one startup count and
    // socket table when an application mixes both generations of Winsock.
    println!("cargo:rerun-if-changed=win32/winsock32.h");
    println!("cargo:rerun-if-changed=win32/winsock_accept.h");
    println!("cargo:rerun-if-changed=win32/winsock_transfer.h");
    println!("cargo:rerun-if-changed=win32/winsock_lookup.h");
    // CABINET.dll has fixed ordinals and shares its code with SetupAPI. Programs
    // import ACTIVEDS.dll by ordinal.
    for (name, base) in [("wsock32", "0x238000000"), ("cabinet", "0x23a000000"), ("activeds", "0x23b000000")] {
        println!("cargo:rerun-if-changed={name}.def");
        let def = std::fs::canonicalize(format!("{name}.def")).unwrap();
        let status = Command::new(&linker)
            .current_dir(&dir)
            .args([
                "/dll", "/noentry", "/nodefaultlib", "/machine:x64", "/timestamp:0",
                &format!("/base:{base}"), &format!("/out:{name}.dll"), "ws2_32.lib",
                &format!("/def:{}", def.display()),
            ])
            .status()
            .expect("linking an export-only DLL");
        assert!(status.success());
    }
    assert!(link.status().expect("linking wxegdi.dll").success());
}

fn build_lzx() {
    println!("cargo:rerun-if-changed=src/msi/lzx.c");
    println!("cargo:rerun-if-changed=win32/cabinet_lzx.h");
    println!("cargo:rustc-check-cfg=cfg(wxe_native_lzx)");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let mut cc = Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()));
    if env::var("HOST") != env::var("TARGET") {
        cc.arg(format!("--target={arch}-unknown-none"));
    }
    let status = cc
        .args([
            "-O2",
            "-ffreestanding",
            "-fno-stack-protector",
            "-fPIC",
            "-c",
            "src/msi/lzx.c",
            "-o",
        ])
        .arg(dir.join("lzx.o"))
        .status()
        .expect("building native MSI LZX decoder");
    assert!(status.success());
    let status = Command::new("llvm-ar")
        .current_dir(&dir)
        .args(["rcs", "libwxelzx.a", "lzx.o"])
        .status()
        .expect("archiving MSI LZX decoder");
    assert!(status.success());
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=wxelzx");
    println!("cargo:rustc-cfg=wxe_native_lzx");
}

// A fixed PE32 process entry and normal import descriptors. Package data
// never becomes executable code in the PE64 caller or the native worker.
fn build_msi_host(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/msi_host.asm");
    println!("cargo:rerun-if-changed=msi_host.h");
    println!("cargo:rerun-if-changed=msi_io.h");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    println!("cargo:rerun-if-changed=win32/msi_host_action.s");
    for (dll, name) in [
        ("kernel32", "ExitProcess"),
        ("msi", "WxeMsiActionHost"),
    ] {
        let def = format!("host-{dll}.def");
        std::fs::write(dir.join(&def), format!("LIBRARY {dll}.dll\nEXPORTS\n{name}\n")).unwrap();
        assert!(Command::new(&linker)
            .current_dir(dir)
            .args(["/lib", "/machine:x86", &format!("/def:{def}"), &format!("/out:host-{dll}.lib")])
            .status().expect("linking the PE32 MSI host imports").success());
    }
    assert!(Command::new(env::var_os("NASM").unwrap_or_else(|| "nasm".into()))
        .args(["-f", "win32", "win32/msi_host.asm", "-o"])
        .arg(dir.join("host.obj"))
        .status().expect("assembling the PE32 MSI host").success());
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=i686-pc-windows-msvc", "-c", "win32/msi_host_action.s", "-o"])
        .arg(dir.join("host-action.obj"))
        .status().expect("assembling the PE32 MSI host Action.dll import").success());
    assert!(Command::new(&linker)
        .current_dir(dir)
        .args(["/machine:x86", "/nodefaultlib", "/entry:entry", "/safeseh:no",
               "/timestamp:0", "/subsystem:console",
               "/out:host.exe", "host.obj", "host-action.obj", "host-msi.lib", "host-kernel32.lib"])
        .status().expect("linking the PE32 MSI host").success());
    let bytes = std::fs::read(dir.join("host.exe")).unwrap();
    let data = bytes.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
    std::fs::write(dir.join("msi_host.inc"), format!("static const Byte host32[] = {{{data}}};")).unwrap();
}

// System programs for both widths. Setup programs start them by name, and
// code from a 32-bit package needs the 32-bit one.
fn build_programs(dir: &std::path::Path) {
    build_program(dir, "msiexec", &[
        ("kernel32", "GetCommandLineW ExitProcess CreateThread CloseHandle CreateFileW WriteFile WideCharToMultiByte"),
        ("msi", "MsiInstallProductW MsiSetInternalUI MsiConfigureProductExW MsiOpenPackageW MsiGetPropertyW MsiCloseHandle"),
        ("user32", "RegisterClassExW CreateWindowExW DefWindowProcW GetMessageW DispatchMessageW PostMessageW DestroyWindow MessageBoxW GetSystemMetrics BeginPaint EndPaint FillRect DrawTextW InvalidateRect SetTimer"),
        ("gdi32", "CreateSolidBrush SetBkMode SetTextColor"),
    ]);
    build_program(dir, "cmd", &[
        ("kernel32", "GetCommandLineW ExitProcess CreateFileW ReadFile WriteFile CloseHandle GetFileSizeEx SetFilePointer CreateProcessW WaitForSingleObject GetExitCodeProcess GetEnvironmentVariableW SetEnvironmentVariableW GetEnvironmentStringsW FreeEnvironmentStringsW GetCurrentDirectoryW SetCurrentDirectoryW GetFullPathNameW GetFileAttributesW GetLastError GetProcessHeap HeapAlloc HeapFree GetStdHandle MultiByteToWideChar WideCharToMultiByte FindFirstFileW FindNextFileW FindClose DeleteFileW CreateDirectoryW RemoveDirectoryW CopyFileW MoveFileExW GetLocalTime GetTickCount Sleep SetConsoleCtrlHandler"),
        ("shell32", "ShellExecuteW"),
    ]);
    build_program(dir, "explorer", &[
        ("kernel32", "GetCommandLineW ExitProcess"),
        ("shell32", "ShellExecuteW"),
        ("user32", "MessageBoxW"),
    ]);
    build_program(dir, "regsvr32", &[
        ("kernel32", "GetCommandLineW ExitProcess LoadLibraryExW GetProcAddress GetLastError CloseHandle CreateProcessW WaitForSingleObject GetExitCodeProcess"),
        ("ole32", "OleInitialize OleUninitialize"),
        ("user32", "MessageBoxW"),
    ]);
}

fn build_program(dir: &std::path::Path, name: &str, imports: &[(&str, &str)]) {
    println!("cargo:rerun-if-changed=win32/{name}.c");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    for (bits, target, machine) in [
        ("32", "i686-pc-windows-msvc", "/machine:x86"),
        ("64", "x86_64-pc-windows-msvc", "/machine:x64"),
    ] {
        let object = format!("{name}{bits}.obj");
        let mut args = vec![object.clone()];
        for (dll, names) in imports {
            let def = format!("{name}{bits}-{dll}.def");
            std::fs::write(dir.join(&def), format!("LIBRARY {dll}.dll\nEXPORTS\n{}\n", names.replace(' ', "\n"))).unwrap();
            let library = format!("{name}{bits}-{dll}.lib");
            assert!(Command::new(&linker).current_dir(dir)
                .args(["/lib", machine, &format!("/def:{def}"), &format!("/out:{library}")])
                .status().expect("linking system program imports").success());
            args.push(library);
        }
        assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
            .args([&format!("--target={target}"), "-Os", "-ffreestanding", "-fshort-wchar", "-fno-builtin",
                   "-fno-stack-protector", "-mno-stack-arg-probe", "-Wall", "-Wextra", "-Werror",
                   "-c", &format!("win32/{name}.c"), "-o"])
            .arg(dir.join(&object))
            .status().expect("compiling system program").success());
        assert!(Command::new(&linker).current_dir(dir)
            .args([machine, "/nodefaultlib", "/entry:mainCRTStartup", if name == "cmd" { "/subsystem:console" } else { "/subsystem:windows" },
                   "/safeseh:no", "/timestamp:0", &format!("/out:{name}{bits}.exe")])
            .args(&args)
            .status().expect("linking system program").success());
    }
}

fn build_msi_service(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/msi_service.c");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    for (dll, names) in [
        ("advapi32", "StartServiceCtrlDispatcherW RegisterServiceCtrlHandlerW SetServiceStatus"),
        ("msi", "MsiEnumProductsW MsiInstallProductW MsiConfigureProductExW"),
    ] {
        let def = format!("service-{dll}.def");
        std::fs::write(dir.join(&def), format!("LIBRARY {dll}.dll\nEXPORTS\n{}\n", names.replace(' ', "\n"))).unwrap();
        assert!(Command::new(&linker)
            .current_dir(dir)
            .args(["/lib", "/machine:x64", &format!("/def:{def}"), &format!("/out:service-{dll}.lib")])
            .status().expect("linking WXE Installer service imports").success());
    }
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding",
               "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/msi_service.c", "-o"])
        .arg(dir.join("msi_service.obj"))
        .status().expect("compiling Installer service").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
               "/timestamp:0", "/out:wxeinst.exe", "msi_service.obj",
               "service-msi.lib", "service-advapi32.lib", "kernel32.lib"])
        .status().expect("linking Installer service").success());
}

// mscoree.dll for both widths. The ordinals are part of the interface.
fn build_mscoree(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/mscoree.c");
    println!("cargo:rerun-if-changed=win32/mscoree_exports.h");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    let list = std::fs::read_to_string("win32/mscoree_exports.h").unwrap();
    for (bits, target, machine) in [
        (64, "x86_64-pc-windows-msvc", "/machine:x64"),
        (32, "i686-pc-windows-msvc", "/machine:x86"),
    ] {
        let mut def = String::from("LIBRARY mscoree.dll\nEXPORTS\n");
        for line in list.lines().filter_map(|l| l.strip_prefix("X(")?.strip_suffix(')')) {
            let mut fields = line.split(", ");
            let (ordinal, name) = (fields.next().unwrap(), fields.next().unwrap());
            let hidden = if ordinal == "24" { " NONAME" } else { "" };
            def.push_str(&format!("{name}=shim_{name} @{ordinal}{hidden}\n"));
        }
        def.push_str(if bits == 32 { "ordinal_142=_shim_version@4 @142 NONAME\n" }
                     else { "ordinal_142=shim_version @142 NONAME\n" });
        let sizes: [&str; 4] = if bits == 32 { ["@0", "@20", "@8", "@4"] } else { [""; 4] };
        for (i, name) in ["ExeMain", "ExeMain2", "ValidateImage", "ImageUnloading"].iter().enumerate() {
            let lead = if bits == 32 { "_" } else { "" };
            def.push_str(&format!("_Cor{name}={lead}shim_Cor{name}{} @{}\n", sizes[i], 143 + i));
        }
        let object = format!("mscoree{bits}.obj");
        std::fs::write(dir.join(format!("mscoree{bits}.def")), def).unwrap();
        let mut link = Command::new(&linker);
        link.current_dir(dir).args([machine, "/dll", "/nodefaultlib", "/entry:DllMain", "/timestamp:0",
            &format!("/def:mscoree{bits}.def"), &format!("/out:mscoree{bits}.dll"), &object]);
        if bits == 32 {
            link.arg("/safeseh:no");
        }
        for (dll, names) in [
            ("kernel32", "LoadLibraryExW@12 GetProcAddress@8 GetCurrentThreadId@0 Sleep@4 GetVersionExW@4 GetStdHandle@4 WriteFile@20 ExitProcess@4"),
            ("advapi32", "RegOpenKeyExW@20 RegQueryValueExW@24 RegEnumValueW@32 RegCloseKey@4"),
        ] {
            let names = names.split(' ').map(|n| if bits == 32 { n } else { n.split('@').next().unwrap() })
                .collect::<Vec<_>>().join("\n");
            let def = format!("mscoree{bits}-{dll}.def");
            let lib = format!("mscoree{bits}-{dll}.lib");
            std::fs::write(dir.join(&def), format!("LIBRARY {dll}.dll\nEXPORTS\n{names}\n")).unwrap();
            assert!(Command::new(env::var_os("LLVM_DLLTOOL").unwrap_or_else(|| "llvm-dlltool".into()))
                .current_dir(dir)
                .args(["-k", "-m", if bits == 32 { "i386" } else { "i386:x86-64" }, "-d", &def, "-l", &lib])
                .status().expect("creating runtime shim imports").success());
            link.arg(lib);
        }
        assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
            .args([&format!("--target={target}"), "-Os", "-ffreestanding", "-fshort-wchar", "-fms-extensions",
                   "-fno-stack-protector", "-Wall", "-Wextra", "-Werror", "-c", "win32/mscoree.c", "-o"])
            .arg(dir.join(&object))
            .status().expect("compiling runtime shim").success());
        assert!(link.status().expect("linking runtime shim").success());
    }
}

fn build_dism(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/dism.c");
    println!("cargo:rerun-if-changed=win32/cbs_xml.h");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    let mut args = vec![String::from("dism.obj")];
    for (dll, names) in [
        ("kernel32", "GetCommandLineW GetStdHandle WriteFile ReadFile CreateFileW CloseHandle GetFileSizeEx SetFilePointer MoveFileExW CopyFileW DeleteFileW CreateDirectoryW RemoveDirectoryW GetFileAttributesW SetFileAttributesW GetWindowsDirectoryW GetCurrentProcessId GetLastError VirtualAlloc MultiByteToWideChar WideCharToMultiByte ExitProcess"),
        ("advapi32", "RegCreateKeyExW RegOpenKeyExW RegSetValueExW RegQueryValueExW RegDeleteValueW RegDeleteKeyExW RegCloseKey"),
        ("setupapi", "SetupIterateCabinetW"),
        ("wintrust", "WinVerifyTrust"),
        ("bcrypt", "BCryptOpenAlgorithmProvider BCryptCreateHash BCryptHashData BCryptFinishHash BCryptDestroyHash"),
        ("ntdll", "RtlGetVersion"),
    ] {
        let def = format!("dism-{dll}.def");
        std::fs::write(dir.join(&def), format!("LIBRARY {dll}.dll\nEXPORTS\n{}\n", names.replace(' ', "\n"))).unwrap();
        assert!(Command::new(&linker).current_dir(dir)
            .args(["/lib", "/machine:x64", &format!("/def:{def}"), &format!("/out:dism-{dll}.lib")])
            .status().expect("linking package installer imports").success());
        args.push(format!("dism-{dll}.lib"));
    }
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fshort-wchar",
               "-fno-builtin", "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/dism.c", "-o"])
        .arg(dir.join("dism.obj"))
        .status().expect("compiling package installer").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
               "/timestamp:0", "/out:dism.exe"])
        .args(&args)
        .status().expect("linking package installer").success());
}

fn build_powershell(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/powershell.c");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    let mut args = vec![String::from("powershell.obj")];
    for (dll, names) in [
        ("kernel32", "GetCommandLineW GetStdHandle WriteFile GetFileAttributesW GetEnvironmentVariableW SetEnvironmentVariableW GetStartupInfoW CreateProcessW WaitForSingleObject GetExitCodeProcess CloseHandle ExitProcess"),
        ("user32", "MessageBoxW"),
    ] {
        let def = format!("powershell-{dll}.def");
        std::fs::write(dir.join(&def), format!("LIBRARY {dll}.dll\nEXPORTS\n{}\n", names.replace(' ', "\n"))).unwrap();
        assert!(Command::new(&linker).current_dir(dir)
            .args(["/lib", "/machine:x64", &format!("/def:{def}"), &format!("/out:powershell-{dll}.lib")])
            .status().expect("linking the PowerShell starter imports").success());
        args.push(format!("powershell-{dll}.lib"));
    }
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fshort-wchar",
               "-fno-builtin", "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/powershell.c", "-o"])
        .arg(dir.join("powershell.obj"))
        .status().expect("compiling the PowerShell starter").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
               "/timestamp:0", "/out:powershell.exe"])
        .args(&args)
        .status().expect("linking the PowerShell starter").success());
}

fn build_service_starter(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/services.c");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    std::fs::write(dir.join("starter.def"), "LIBRARY advapi32.dll\nEXPORTS\nRegOpenKeyExW\nRegEnumKeyExW\nRegQueryValueExW\nRegCloseKey\nOpenSCManagerW\nOpenServiceW\nStartServiceW\nCloseServiceHandle\nQueryServiceConfig2W\n").unwrap();
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/lib", "/machine:x64", "/def:starter.def", "/out:starter.lib"])
        .status().expect("linking WXE service starter imports").success());
    let base = "WxeService GetLastError GetTickCount64 Sleep CreateProcessW CloseHandle CreateMutexW ExitProcess";
    std::fs::write(dir.join("starter-base.def"), format!("LIBRARY kernel32.dll\nEXPORTS\n{}\n", base.replace(' ', "\n"))).unwrap();
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/lib", "/machine:x64", "/def:starter-base.def", "/out:starter-base.lib"])
        .status().expect("linking WXE service starter imports").success());
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding",
               "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/services.c", "-o"])
        .arg(dir.join("starter.obj"))
        .status().expect("compiling service starter").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
               "/timestamp:0", "/out:services.exe", "starter.obj", "starter.lib", "starter-base.lib"])
        .status().expect("linking service starter").success());
}

fn build_native_images(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/native_images.c");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    for (name, library, exports) in [
        ("images-advapi32", "advapi32", "RegOpenKeyExW\nRegQueryValueExW\nRegCloseKey\n"),
        ("images-kernel32", "kernel32", "GetCurrentProcess\nSetPriorityClass\nGetWindowsDirectoryW\nGetFileAttributesW\nCreateProcessW\nWaitForSingleObject\nGetExitCodeProcess\nCloseHandle\nExitProcess\n"),
    ] {
        std::fs::write(dir.join(format!("{name}.def")), format!("LIBRARY {library}.dll\nEXPORTS\n{exports}")).unwrap();
        assert!(Command::new(&linker).current_dir(dir)
            .args(["/lib", "/machine:x64", &format!("/def:{name}.def"), &format!("/out:{name}.lib")])
            .status().expect("linking the imports of nativeimages").success());
    }
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fshort-wchar",
               "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/native_images.c", "-o"])
        .arg(dir.join("nativeimages.obj"))
        .status().expect("compiling nativeimages").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console", "/timestamp:0",
               "/out:nativeimages.exe", "nativeimages.obj", "images-advapi32.lib", "images-kernel32.lib"])
        .status().expect("linking nativeimages").success());
}

fn build_package_installer(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/appxdeploy.c");
    let linker = env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into());
    std::fs::write(dir.join("appxdeploy.def"), "LIBRARY wxegdi.dll\nEXPORTS\nWxeDescribePackage\nWxeAddPackage\nWxeRemovePackage\n").unwrap();
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/lib", "/machine:x64", "/def:appxdeploy.def", "/out:appxdeploy.lib"])
        .status().expect("linking MSIX installer imports").success());
    assert!(Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-Os", "-ffreestanding", "-fshort-wchar",
               "-fno-builtin", "-fno-stack-protector", "-Wall", "-Wextra", "-Werror",
               "-c", "win32/appxdeploy.c", "-o"])
        .arg(dir.join("appxdeploy.obj"))
        .status().expect("compiling MSIX installer").success());
    assert!(Command::new(&linker).current_dir(dir)
        .args(["/machine:x64", "/nodefaultlib", "/entry:mainCRTStartup", "/subsystem:console",
               "/timestamp:0", "/out:appxdeploy.exe", "appxdeploy.obj", "appxdeploy.lib", "kernel32.lib"])
        .status().expect("linking MSIX installer").success());
}

// Share slot handling with PE32, but expose each Win64 DLL's own API.
fn build_xinput(dir: &std::path::Path) {
    let source = "win32/xinput32.c";
    println!("cargo:rerun-if-changed={source}");
    let object = dir.join("xinput.obj");
    let status = Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["--target=x86_64-pc-windows-msvc", "-ffreestanding", "-O2", "-c", source, "-o"])
        .arg(&object).status().unwrap();
    assert!(status.success(), "compile {source}");
    for (i, version) in ["1_1", "1_2", "1_3", "1_4", "9_1_0"].iter().copied().enumerate() {
        let mut link = Command::new(env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into()));
        link.current_dir(dir).args(["/dll", "/noentry", "/nodefaultlib", "/machine:x64", "/timestamp:0",
            "xinput.obj", "/merge:.text=.wxexi", "/export:XInputGetState,@2", "/export:XInputSetState,@3",
            "/export:XInputGetCapabilities,@4"])
            .arg(format!("/base:0x{:x}", 0x23c000000u64 + i as u64 * 0x1000000))
            .arg(format!("/out:xinput{version}.dll"));
        if version != "9_1_0" {
            link.arg("/export:XInputEnable,@5");
        }
        if version == "1_4" {
            link.arg("/export:XInputGetAudioDeviceIds,@10");
        } else {
            link.arg("/export:XInputGetDSoundAudioDeviceGuids,@6");
        }
        if matches!(version, "1_3" | "1_4") {
            link.args(["/export:XInputGetBatteryInformation,@7", "/export:XInputGetKeystroke,@8"]);
        }
        assert!(link.status().unwrap().success(), "link xinput{version}.dll");
    }
}
