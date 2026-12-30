//! Direct3D and OpenGL providers (scripts/wxe-mesa) on drive C. They are optional: a
//! program must start without them, and WXE then draws with its own code.
//!
//! Drive C holds links to the files of the system, not copies. A provider is
//! up to 70 MB in size, and a link always leads to the version of the system.
use crate::config::WxeConfig;
use crate::rootfs::{join, path_exists};
use alloc::string::String;
use anyos_std::fs;

struct Provider {
    name: &'static str,
    id: &'static str,
    files: &'static [(&'static str, &'static str)],
}
const PROVIDERS: [Provider; 10] = [
    Provider {
        name: "Direct3D 9",
        id: "/System/share/wxe/d3d9.id",
        files: &[("/System/share/wxe/d3d9.dll", "Windows/SysWOW64/wxe-d3d9.dll")],
    },
    Provider {
        name: "Direct3D 9 for 64-bit programs",
        id: "/System/share/wxe/d3d9_64.id",
        files: &[("/System/share/wxe/d3d9_64.dll", "Windows/System32/wxe-d3d9.dll")],
    },
    Provider {
        name: "Direct3D 11",
        id: "/System/share/wxe/d3d11.id",
        files: &[
            ("/System/share/wxe/d3d11.dll", "Windows/System32/wxe-d3d11.dll"),
            ("/System/share/wxe/vulkan.dll", "Windows/System32/wxe-vulkan.dll"),
            ("/System/share/wxe/vulkan_card.dll", "Windows/System32/wxe-vulkan-card.dll"),
        ],
    },
    Provider {
        name: "Direct3D 11 for 32-bit programs",
        id: "/System/share/wxe/d3d11_32.id",
        files: &[
            ("/System/share/wxe/d3d11_32.dll", "Windows/SysWOW64/wxe-d3d11.dll"),
            ("/System/share/wxe/dxgi_32.dll", "Windows/SysWOW64/wxe-dxgi.dll"),
            ("/System/share/wxe/vulkan_32.dll", "Windows/SysWOW64/wxe-vulkan.dll"),
        ],
    },
    // Programs import Direct3D 12 and OpenGL themselves, so these have their usual
    // names. A library in the folder of a program comes first.
    Provider {
        name: "Direct3D 12",
        id: "/System/share/wxe/d3d12.id",
        files: &[
            ("/System/share/wxe/d3d12.dll", "Windows/System32/d3d12.dll"),
            ("/System/share/wxe/d3d12core.dll", "Windows/System32/d3d12core.dll"),
        ],
    },
    // Programs that use Vulkan themselves. vulkan_registry.rs names the drivers.
    Provider {
        name: "The Vulkan loader",
        id: "/System/share/wxe/vulkan_loader.id",
        files: &[
            ("/System/share/wxe/vulkan_loader.dll", "Windows/System32/vulkan-1.dll"),
            ("/System/share/wxe/wxe-vulkan.json", "Windows/System32/wxe-vulkan.json"),
            ("/System/share/wxe/wxe-vulkan-card.json", "Windows/System32/wxe-vulkan-card.json"),
        ],
    },
    // On its own: a program may have brought a loader for one kind of programs only.
    Provider {
        name: "The Vulkan loader for 32-bit programs",
        id: "/System/share/wxe/vulkan_loader.id",
        files: &[
            ("/System/share/wxe/vulkan_loader_32.dll", "Windows/SysWOW64/vulkan-1.dll"),
            ("/System/share/wxe/wxe-vulkan.json", "Windows/SysWOW64/wxe-vulkan.json"),
        ],
    },
    // The same compiler for both kinds of programs.
    Provider {
        name: "The shader compiler",
        id: "/System/share/wxe/d3dcompiler.id",
        files: &[
            ("/System/share/wxe/d3dcompiler_47.dll", "Windows/System32/d3dcompiler_47.dll"),
            ("/System/share/wxe/d3dcompiler_47_32.dll", "Windows/SysWOW64/d3dcompiler_47.dll"),
        ],
    },
    Provider {
        name: "OpenGL",
        id: "/System/share/wxe/opengl.id",
        files: &[
            ("/System/share/wxe/opengl32.dll", "Windows/System32/opengl32.dll"),
            ("/System/share/wxe/wxe_gallium_wgl.dll", "Windows/System32/wxe_gallium_wgl.dll"),
        ],
    },
    Provider {
        name: "OpenGL for 32-bit programs",
        id: "/System/share/wxe/opengl_32.id",
        files: &[
            ("/System/share/wxe/opengl32_32.dll", "Windows/SysWOW64/opengl32.dll"),
            ("/System/share/wxe/wxe_gallium_wgl_32.dll", "Windows/SysWOW64/wxe_gallium_wgl.dll"),
        ],
    },
];

fn leads_to(link: &str, target: &str) -> bool {
    let mut buf = [0u8; 256];
    let count = fs::readlink(link, &mut buf) as usize;
    buf.get(..count) == Some(target.as_bytes())
}

/// True also for a link whose target is missing.
fn occupied(path: &str) -> bool {
    fs::lstat(path, &mut [0; 7]) == 0
}

impl Provider {
    /// One missing file makes the others useless, so all of them go.
    fn install(&self, config: &WxeConfig) -> Result<(), String> {
        let guest = |file: &str| join(&config.drive_c, file);
        let missing = self.files.iter().find(|(from, _)| !path_exists(from));
        let ours = |from: &str, to: &str| to.contains("/wxe-") || leads_to(to, from);
        // Someone's own library has the same name. Leave it alone.
        if self.files.iter().map(|(from, to)| (from, guest(to))).any(|(from, to)| occupied(&to) && !ours(from, &to)) {
            return Ok(());
        }
        let remove = || {
            for (_, to) in self.files {
                let to = guest(to);
                if occupied(&to) {
                    fs::unlink(&to);
                }
            }
        };
        if let Some((from, _)) = missing {
            remove();
            return if path_exists(self.id) {
                Err(alloc::format!("{} is not available, {} is missing", self.name, from))
            } else {
                Ok(()) // An image without this provider.
            };
        }
        for (from, to) in self.files {
            let to = guest(to);
            if leads_to(&to, from) {
                continue;
            }
            // Earlier versions put a copy here, perhaps an incomplete one.
            if occupied(&to) {
                fs::unlink(&to);
            }
            if fs::symlink(from, &to) != 0 {
                remove();
                return Err(alloc::format!("{} is not available, cannot write {}", self.name, to));
            }
        }
        Ok(())
    }
}

/// Checks the links and repairs them. Every start of a program does this, so
/// a failure is tried again. The errors are for the log only.
pub fn install(config: &WxeConfig) -> impl Iterator<Item = String> + '_ {
    PROVIDERS.iter().filter_map(|provider| provider.install(config).err())
}
