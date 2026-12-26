//! rustc --edition 2021 --test tests/avm_manager.rs -o /tmp/avm-manager && /tmp/avm-manager
extern crate alloc;

#[path = "../apps/avmmanager/src/model.rs"]
mod model;
#[path = "../libs/libavm/src/media.rs"]
mod media;
#[path = "../libs/libavm/src/systems.rs"]
mod systems;
#[path = "../apps/avmmanager/src/plain.rs"]
mod plain;
use model::*;

#[test]
fn terminal_codes_do_not_show_up_in_the_text() {
    let read = |pieces: &[&str]| {
        let (mut plain, mut out) = (plain::Plain::default(), String::new());
        pieces.iter().for_each(|piece| plain.push(piece, &mut out));
        out
    };
    let firmware = "\x1b[2J\x1b[001;001H\x1b[=3h\x1b[8;056;240tBdsDxe: failed\r\n";
    assert_eq!(read(&[firmware]), "BdsDxe: failed\n");
    assert_eq!(read(&["a\x1b[0", "1;3", "2mb\x1b]0;name\x07c\x1b(Bd\x1b[H\x1b[1;1He"]), "abcd\ne");
    assert_eq!(read(&["a\x1b[24;95Hb\x1b]x\x1b\\c\x1b[99999999999999m\x08d"]), "abcd");
}

fn from_iso() -> Machine {
    Machine {
        source: Source::CustomIso,
        system: "debian".into(),
        name: "Debian".into(),
        medium: "/Images/Alpine Linux.ISO".into(),
        disk: "/Machines/Alpine.avm/Disk.avmdisk".into(),
        ram: 2048,
        cpus: 2,
        iso_first: true,
        uefi: false,
        secure: false,
        ..Machine::new()
    }
}

#[test]
fn free_names_ignore_case_and_count_up() {
    let mut vm = from_iso();
    vm.name = "ubuntu desktop".into();
    assert_eq!(Machine::free_name("Ubuntu Desktop", &[]), "Ubuntu Desktop");
    let second = Machine::free_name("Ubuntu Desktop", &[vm.clone()]);
    assert_eq!(second, "Ubuntu Desktop 2");
    vm.name = second;
    let mut all = vec![vm.clone(), from_iso()];
    all[1].name = "Ubuntu Desktop".into();
    assert_eq!(Machine::free_name("Ubuntu Desktop", &all), "Ubuntu Desktop 3");
}

#[test]
fn only_windows_gets_the_time_of_day() {
    let mut vm = from_iso();
    for system in systems::SYSTEMS {
        vm.system = system.id.into();
        let local = vm.boot_config().unwrap().contains("\nclock=local\n");
        assert_eq!(local, system.id.starts_with("windows"));
        let virtio = vm.boot_config().unwrap().contains("\ngraphics=virtio\n");
        assert_eq!(virtio, !local);
    }
}

#[test]
fn fast_devices_are_a_choice_that_older_profiles_do_not_have() {
    let mut vm = from_iso();
    assert!(!vm.boot_config().unwrap().contains("disks="));
    assert!(!encode(&[vm.clone()]).contains(":v"));
    vm.fast_devices = true;
    assert!(!vm.boot_config().unwrap().contains("clipboard="));
    assert!(Machine { clipboard: true, ..vm.clone() }.boot_config().unwrap().contains("\nclipboard=yes\n"));
    assert!(vm.boot_config().unwrap().contains("\ndisks=virtio\nnetwork=virtio\n"));
    for (uefi, secure, clipboard) in [(false, false, false), (true, false, true), (true, true, false), (false, false, true)] {
        let vm = Machine { uefi, secure, clipboard, ..vm.clone() };
        assert_eq!(decode(&encode(&[vm.clone()])).unwrap(), [vm]);
    }
    for system in systems::SYSTEMS {
        assert!(!system.family.fast_devices() || system.family.virtio_graphics());
        assert!(!system.id.starts_with("windows") || !system.family.fast_devices());
    }
}

#[test]
fn sound_settings_survive_saving() {
    let vm = Machine { clipboard: true, uefi: true, ..from_iso() };
    let config = vm.boot_config().unwrap();
    assert!(!config.contains("microphone=") && !config.contains("volume="));
    for (volume, microphone, fast_devices) in [(0, false, true), (5, true, false), (99, true, true), (100, true, false)] {
        let vm = Machine { volume, microphone, fast_devices, ..vm.clone() };
        assert_eq!(decode(&encode(&[vm.clone(), vm.clone()])).unwrap(), [vm.clone(), vm.clone()]);
        assert_eq!(vm.boot_config().unwrap().contains("microphone=yes\n"), microphone);
        assert_eq!(vm.boot_config().unwrap().contains(&format!("volume={volume}\n")), volume != 100);
    }
    let saved = encode(&[Machine { volume: 50, ..vm }]);
    assert!(decode(&saved.replace(":l50", ":l101")).is_none());
    assert!(decode(&saved.replace(":l50", ":l-1")).is_none());
}

#[test]
fn acceleration_needs_the_virtio_graphics_card() {
    let vm = Machine { acceleration: true, volume: 50, clipboard: true, ..from_iso() };
    for (fast_devices, microphone) in [(false, true), (true, false)] {
        let vm = Machine { fast_devices, microphone, ..vm.clone() };
        assert_eq!(decode(&encode(&[vm.clone()])).unwrap(), [vm]);
    }
    assert!(vm.boot_config().unwrap().contains("graphics=virtio\nacceleration=yes\n"));
    assert!(!from_iso().boot_config().unwrap().contains("acceleration"));
    let windows = Machine { system: "windows-server-2022".into(), ..vm };
    assert!(!windows.boot_config().unwrap().contains("acceleration"));
}

#[test]
fn installers_need_an_iso_and_a_disk() {
    let mut vm = from_iso();
    let config = vm.boot_config().unwrap();
    assert!(config.contains("boot=iso\niso=/Images/Alpine Linux.ISO\n"));
    vm.medium = "/Images/not-a-dvd.img".into();
    assert!(vm.validate().is_err());
    let mut vm = from_iso();
    vm.disk.clear();
    assert!(vm.validate().is_err());
    assert_eq!(Source::from_index(0), Some(Source::Kernel));
    assert_eq!(Source::from_index(3), Some(Source::CustomIso));
}

#[test]
fn the_system_is_saved_and_older_profiles_still_open() {
    let vm = from_iso();
    let encoded = encode(&[vm.clone(), direct()]);
    assert!(encoded.starts_with("avm1/3:"));
    assert_eq!(decode(&encoded), Some(vec![vm.clone(), direct()]));
    let old = encoded.replace(":sdebian", "");
    assert_eq!(decode(&old).unwrap()[0].system, "");
    assert!(decode(&encoded.replace(":sdebian", ":s")).is_none());
    assert!(decode(&encoded.replace(":sdebian", ":sDeb ian")).is_none());
    let mut full = vm;
    full.disk2 = "/b.img".into();
    full.disk3 = "/c.img".into();
    full.nics = [2, 3];
    assert_eq!(decode(&encode(&[full.clone()])), Some(vec![full]));
}

fn direct() -> Machine {
    Machine {
        name: "Küche α : + 2".into(),
        medium: "/Boot/vmlinuz".into(),
        initrd: "/Boot/Test image.cpio".into(),
        append: "root=/dev/sda1 console=ttyS0,115200".into(),
        ..Machine::new()
    }
}
fn installer() -> Machine {
    Machine {
        source: Source::Windows,
        name: "Windows".into(),
        medium: "/Volumes/disk1/Installer.iso".into(),
        iso_first: true,
        uefi: false,
        secure: false,
        disk: "/Lab/System.avm/Disk.avmdisk".into(),
        disk2: "/Lab/Data.img".into(),
        ram: 2048,
        cpus: 4,
        ..Machine::new()
    }
}

#[test]
fn saved_settings_round_trip_utf8() {
    let machines = vec![direct(), installer()];
    let data = encode(&machines);
    assert!(data.is_ascii() && !data.contains(' '));
    assert_eq!(decode(&data), Some(machines));
    assert_eq!(decode("avm1"), Some(vec![]));
}

#[test]
fn uefi_is_saved_and_keeps_its_settings_beside_the_disk() {
    let vm = Machine { uefi: true, disk: "/v.1/Win.avm/Disk.avmdisk".into(), ..installer() };
    assert!(vm.boot_config().unwrap().contains("\nuefi=/v.1/Win.avm/Disk.nvram\n"));
    for vm in [vm.clone(), Machine { system: String::new(), ..vm.clone() }] {
        assert_eq!(decode(&encode(&[vm.clone()])), Some(vec![vm]));
    }
    assert!(!installer().boot_config().unwrap().contains("uefi"));
    let vm = Machine { secure: true, ..vm };
    assert!(vm.boot_config().unwrap().contains("\nsecure=yes\ntpm=/v.1/Win.avm/Disk.tpm\n"));
    assert_eq!(decode(&encode(&[vm.clone()])).unwrap(), [vm]);
    assert!(Machine { secure: true, ..installer() }.validate().is_err());
    assert!(Machine { uefi: true, ..direct() }.validate().is_err());
}

#[test]
fn anyos_keeps_a_quarter_of_the_memory() {
    assert_eq!(ram_choices(4096).last(), Some(&3072));
    assert_eq!(ram_choices(16384).last(), Some(&12288));
    assert_eq!(ram_choices(100), [256]);
    assert_eq!(ram_choices(1 << 20), RAM);
}

#[test]
fn a_direct_kernel_stays_below_the_devices() {
    let vm = Machine { ram: 3072, ..direct() };
    assert!(vm.boot_config().is_ok());
    assert!(Machine { ram: 4096, ..vm }.boot_config().is_err());
}

#[test]
fn memory_choices_round_trip_through_saved_profiles() {
    for ram in RAM.into_iter().chain([MIN_RAM, MAX_RAM]) {
        let vm = Machine { ram, ..installer() };
        assert!(vm
            .boot_config()
            .unwrap()
            .starts_with(&format!("memory={ram}\n")));
        assert_eq!(decode(&encode(&[vm.clone()])), Some(vec![vm]));
    }
}

#[test]
fn corrupted_settings_fail_closed() {
    let data = encode(&[direct()]);
    for bad in [
        "old".into(),
        format!("{data}/"),
        format!("{data}:"),
        format!("{data}0"),
        data.replace("avm1/0:", "avm1/4:"),
        data.replace(":256:", ":42:"),
        data.replace(":1:0:", ":1:3:"),
        data.replace("4b", "xx"),
    ] {
        assert_eq!(decode(&bad), None, "{bad}");
    }
    assert!(decode(&encode(&vec![direct(); MAX_MACHINES + 1])).is_none());
}

#[test]
fn boot_profiles_preserve_all_choices() {
    let mut vm = installer();
    assert_eq!(vm.source.label(), "Windows");
    assert_eq!(vm.boot_config().unwrap(),
        "memory=2048\ncpus=4\ndisk=/Lab/System.avm/Disk.avmdisk\ndisk2=/Lab/Data.img\nboot=iso\niso=/Volumes/disk1/Installer.iso\ngraphics=virtio\n");
    vm.iso_first = false;
    assert!(vm
        .boot_config()
        .unwrap()
        .ends_with("boot=disk\niso=/Volumes/disk1/Installer.iso\ngraphics=virtio\n"));
    vm.medium.clear();
    assert!(vm.boot_config().unwrap().ends_with("boot=disk\ngraphics=virtio\n"));
    vm.disk.clear();
    assert!(vm.boot_config().is_err());
    vm.source = Source::Linux;
    vm.medium = "/Test.iso".into();
    vm.iso_first = true;
    assert!(vm.boot_config().is_err()); // secondary without primary
    vm.disk2.clear();
    assert!(vm.boot_config().is_ok()); // a live ISO can run diskless
    assert_eq!(direct().boot_config().unwrap(),
        "memory=256\ncpus=1\nkernel=/Boot/vmlinuz\ninitrd=/Boot/Test image.cpio\nappend=root=/dev/sda1 console=ttyS0,115200\n");
}

#[test]
fn installer_ejection_persists_a_disk_only_cold_boot() {
    for source in [Source::Linux, Source::Windows, Source::CustomIso] {
        for iso_first in [true, false] {
            let original = Machine {
                source,
                iso_first,
                ..installer()
            };
            let mut changed = original.clone();
            assert!(changed.can_eject_and_boot());
            assert!(changed.eject_and_boot());
            let saved = decode(&encode(&[direct(), changed])).unwrap();
            assert_eq!(saved[0], direct());
            assert_eq!(
                saved[1],
                Machine {
                    medium: String::new(),
                    iso_first: false,
                    uefi: false,
                    secure: false,
                    ..original
                }
            );
            assert_eq!(
                saved[1].boot_config().unwrap(),
                "memory=2048\ncpus=4\ndisk=/Lab/System.avm/Disk.avmdisk\ndisk2=/Lab/Data.img\nboot=disk\ngraphics=virtio\n"
            );
        }
    }
}

#[test]
fn only_dvd_guests_with_a_system_disk_can_eject_and_boot() {
    let mut kernel = direct();
    kernel.disk = "/Linux.raw".into();
    let mut live = installer();
    live.disk.clear();
    live.disk2.clear();
    let mut installed = installer();
    installed.medium.clear();
    installed.iso_first = false;
    for vm in [kernel, live, installed] {
        let mut unchanged = vm.clone();
        assert!(!unchanged.can_eject_and_boot());
        assert!(!unchanged.eject_and_boot());
        assert_eq!(unchanged, vm);
    }
}

#[test]
fn invalid_options_never_launch() {
    for cpus in [0, 17, u32::MAX] {
        assert!(Machine {
            cpus,
            ..installer()
        }
        .boot_config()
        .is_err());
    }
    for ram in [0, 127, 2049, u32::MAX] {
        assert!(Machine { ram, ..direct() }.boot_config().is_err());
    }
    for path in [
        "relative",
        "/dev/disk1",
        "/x/../y",
        "//test",
        "/test\ncpus=8",
        "/test\0",
        "/test\r",
    ] {
        assert!(Machine {
            medium: path.into(),
            ..direct()
        }
        .boot_config()
        .is_err());
    }
    for path in ["/Lab/DATA.img", "/file.iso", "/notes.txt", "/etc/passwd"] {
        assert!(Machine {
            disk: path.into(),
            ..installer()
        }
        .boot_config()
        .is_err());
    }
    assert!(Machine {
        append: "\ncpus=5".into(),
        ..direct()
    }
    .boot_config()
    .is_err());
    assert!(Machine {
        initrd: "/RAM".into(),
        ..installer()
    }
    .boot_config()
    .is_err());
    assert!(Machine {
        iso_first: true,
        uefi: false,
        secure: false,
        ..direct()
    }
    .boot_config()
    .is_err());
}

#[test]
fn sparse_disk_layout() {
    for gib in [1, 32, 64, 128] {
        let header = disk_header(gib).unwrap();
        assert_eq!(&header[..8], b"AVMDISK1");
        assert_eq!(&header[8..16], &((gib as u64) << 30).to_le_bytes());
        assert_eq!(header.len(), 512);
        assert!(header[16..].iter().all(|b| *b == 0));
    }
    for gib in [0, 129, u32::MAX] {
        assert_eq!(disk_header(gib), None);
    }
}

#[test]
fn installer_paths() {
    assert_eq!(
        installer_destination("/Volumes/disk1/", "My Linux.ISO").unwrap(),
        "/Volumes/disk1/My Linux.ISO"
    );
    assert_eq!(
        installer_destination("/", "Linux.iso").unwrap(),
        "/Linux.iso"
    );
    for bad in ["/dev", "..", "/a/../b", "/a\nb", "/a\"b", ""] {
        assert!(installer_destination(bad, "x.iso").is_err());
    }
    for bad in ["", "a.txt", ".iso", "a/b.iso", "x\".iso"] {
        assert!(installer_destination("/", bad).is_err());
    }
    assert!(installer_destination("/", &format!("{}.iso", "x".repeat(230))).is_err());
}

#[path = "../apps/avmmanager/src/viewport.rs"]
mod viewport;

#[test]
fn guest_pixels_use_the_visible_area() {
    use viewport::Viewport;
    const WIDTH: u32 = 822;
    const HEIGHT: u32 = 451;
    // The logical canvas fits the image. anyUI scales to physical pixels.
    for (w, h) in [
        (640, 400),
        (800, 600),
        (1024, 768),
        (1280, 720),
        (1920, 1080),
        (600, 900),
    ] {
        let v = Viewport::fit(w, h, (WIDTH, HEIGHT)).unwrap();
        let (left, top) = v.origin();
        assert!((WIDTH - v.width).abs_diff(2 * left as u32) <= 1);
        assert!((HEIGHT - v.height).abs_diff(2 * top as u32) <= 1);
        assert!((v.width * h).abs_diff(v.height * w) <= w.max(h) / 2);
        assert_eq!(v.position(-1, -1), (0, 0));
        assert_eq!(v.absolute((-1, -1)), [0xfd, 0, 0, 0, 0]);
        assert_eq!(
            v.absolute(v.position(3000, 3000)),
            [0xfd, 255, 127, 255, 127]
        );
        assert_eq!(
            v.position(v.width as i32 - 1, v.height as i32 - 1),
            ((w - 1) as i32, (h - 1) as i32)
        );
        assert_eq!(v.position(3000, 3000), ((w - 1) as i32, (h - 1) as i32));
        let p = v.position(v.width as i32 / 2, v.height as i32 / 2);
        assert!(p.0.abs_diff((w / 2) as i32) <= 1);
        assert!(p.1.abs_diff((h / 2) as i32) <= 1);
    }
    for (w, h) in [
        (0, 1),
        (1, 0),
        (1921, 1080),
        (1920, 1081),
        (u32::MAX, u32::MAX),
    ] {
        assert!(Viewport::fit(w, h, (WIDTH, HEIGHT)).is_none());
    }
}

#[test]
fn fast_mouse_drags_keep_distance_and_buttons() {
    use viewport::{mouse_packets, PACKET_BYTES};
    let mut buffer = [0; PACKET_BYTES];
    for (x, y) in [(0, 0), (1, -1), (-128, 10), (1919, -1079), (-1919, 1079)] {
        let packets = mouse_packets(&mut buffer, (0, 0), (x, y), 3);
        let mut dx = 0;
        let mut dy = 0;
        assert!(packets.len() >= 4);
        for packet in packets.chunks_exact(4) {
            assert_eq!(packet[..2], [0xfe, 3]);
            dx += packet[2] as i8 as i32;
            dy += packet[3] as i8 as i32;
        }
        assert_eq!((dx, dy), (x, y));
    }
}

#[test]
fn a_guest_is_asked_to_fill_its_window() {
    use viewport::{size_packet, wanted_size, Viewport};
    for (area, size) in [
        ((940, 600), (936, 600)),
        ((1920, 1080), (1920, 1080)),
        ((3840, 2160), (1920, 1080)),
        ((7680, 1080), (1920, 480)),
        ((2000, 4000), (640, 1080)),
        ((1, 1), (640, 480)),
    ] {
        assert_eq!(wanted_size(area), Some(size), "{area:?}");
        assert!(Viewport::fit(size.0, size.1, area).is_some());
    }
    assert_eq!(wanted_size((0, 600)), None);
    assert_eq!(size_packet((1920, 1080)), [0xfa, 0x80, 7, 0x38, 4]);
}

#[test]
fn wheel_packets_preserve_buttons_and_reverse_host_direction() {
    use viewport::wheel_packet;
    assert_eq!(wheel_packet(2, 1), [0xfe, 0xf2, 0, 0]);
    assert_eq!(wheel_packet(5, -1), [0xfe, 0x15, 0, 0]);
    assert_eq!(wheel_packet(1, i32::MIN), [0xfe, 0x71, 0, 0]);
    assert_eq!(wheel_packet(0, i32::MAX), [0xfe, 0x80, 0, 0]);
}

#[path = "../apps/avmmanager/src/disc.rs"]
mod disc;

#[test]
fn import_disc_keeps_original_joliet_names_and_shared_extents() {
    use disc::BLOCK;
    let files = [("Zürich.md".into(), 5), ("App.txt".into(), 2049)];
    let (mut bytes, size) = disc::build(&files, 128 * 1024).unwrap();
    assert_eq!(size, disc::HEADER + 3 * BLOCK);
    assert_eq!(&bytes[16 * BLOCK + 1..16 * BLOCK + 6], b"CD001");
    assert_eq!(&bytes[17 * BLOCK + 88..17 * BLOCK + 91], b"%/E");
    let plain = &bytes[23 * BLOCK + 68..];
    let joliet = &bytes[24 * BLOCK + 68..];
    assert_eq!(plain[2], 25);
    assert_eq!(joliet[2], 26);
    assert_eq!(&joliet[33..39], &[0, b'A', 0, b'p', 0, b'p']);
    if let Some(output) = std::env::var_os("AVM_TEST_DISC") {
        bytes.resize(size, 0);
        bytes[disc::HEADER..disc::HEADER + 5].copy_from_slice(b"hello");
        std::fs::write(output, bytes).unwrap();
    }
}

#[test]
fn import_disc_rejects_bad_names_duplicates_and_overflow() {
    for name in ["", "../file", "a:b", "test.", "test ", "f\n", "📁"] {
        assert!(disc::build(&[(name.into(), 0)], usize::MAX).is_none());
    }
    assert!(disc::build(&[("a".into(), 0), ("A".into(), 0)], usize::MAX).is_none());
    assert!(disc::build(&[("a".into(), usize::MAX)], usize::MAX).is_none());
    assert!(disc::build(&[("a".into(), 1)], disc::HEADER).is_none());
    let names = (0..disc::MAX_FILES)
        .map(|n| (format!("{n:064}"), 1))
        .collect::<Vec<_>>();
    assert!(disc::build(&names, 1024 * 1024).is_some());
}

#[path = "../bin/avm/src/transfer.rs"]
mod transfer;

#[test]
fn import_transfer_is_atomic_bounded_and_cancelable() {
    use transfer::*;
    let mut buffer = vec![0u32; SIZE / 4];
    let slot = unsafe { Slot::new(buffer.as_mut_ptr()) };
    let mut receiver = Receiver::default();
    for size in [0, 100, LIMIT + 2048] {
        slot.set(REQUEST | size as u32);
        receiver.step(&slot, |_| panic!());
        assert_eq!(slot.state(), FAILED);
    }
    for cancel in [true, false] {
        slot.set(REQUEST | (CHUNK + 2048) as u32);
        receiver.step(&slot, |_| panic!());
        assert_eq!(slot.state(), READY);
        slot.send(&vec![5; CHUNK]);
        receiver.step(&slot, |_| panic!());
        assert_eq!(slot.state(), READY);
        if cancel {
            slot.set(CANCEL);
            receiver.step(&slot, |_| panic!());
            assert_eq!(slot.state(), IDLE);
        } else {
            slot.send(&[7; 2048]);
            receiver.step(&slot, |v| {
                v.len() == CHUNK + 2048
                    && v[..CHUNK].iter().all(|b| *b == 5)
                    && v[CHUNK..].iter().all(|b| *b == 7)
            });
            assert_eq!(slot.state(), INSERTED);
        }
    }
}

#[test]
fn expanded_display_tracks_monitor_and_maps_corners() {
    use viewport::Viewport;
    for area in [(1024, 644), (1440, 900), (1920, 1080)] {
        let v = Viewport::fit(1024, 768, area).unwrap();
        let (x, y) = v.origin();
        assert_eq!(v.position(0, 0), (0, 0));
        assert_eq!(
            v.position(v.width as i32 - 1, v.height as i32 - 1),
            (1023, 767)
        );
        assert!(x >= 0 && y >= 0);
        assert!(v.width == area.0 || v.height == area.1);
        assert_eq!(x as u32, (area.0 - v.width) / 2);
        assert_eq!(y as u32, (area.1 - v.height) / 2);
    }
    assert!(Viewport::fit(1024, 768, (0, 500)).is_none());
    assert!(Viewport::fit(1024, 768, (u32::MAX, 500)).is_none());
}

#[path = "../apps/avmmanager/src/shortcuts.rs"]
mod shortcuts;

#[test]
fn desktop_shortcuts_send_guest_scans_and_release_modifiers_in_reverse() {
    fn events(index: u32) -> Vec<(u8, bool)> {
        let mut keys = Vec::new();
        shortcuts::send(index, |sc, down| keys.push((sc, down)));
        keys
    }
    assert_eq!(
        events(0),
        [
            (0x1d, true),
            (0x38, true),
            (0xd3, true),
            (0xd3, false),
            (0x38, false),
            (0x1d, false)
        ]
    );
    assert_eq!(
        events(1),
        [
            (0x1d, true),
            (0x2a, true),
            (1, true),
            (1, false),
            (0x2a, false),
            (0x1d, false)
        ]
    );
    assert_eq!(
        events(5),
        [(0xdb, true), (0x13, true), (0x13, false), (0xdb, false)]
    );
    assert!(events(u32::MAX).is_empty());
}

#[path = "../bin/avm/src/profile.rs"]
mod profile;

#[test]
fn profiles_preserve_two_distinct_network_adapters() {
    for first in 0..4 {
        for second in 0..4 {
            let vm = Machine {
                nics: [first, second],
                ..installer()
            };
            let encoded = encode(&[vm.clone()]);
            if first == second && first != 0 {
                assert!(vm.boot_config().is_err());
                assert!(decode(&encoded).is_none());
                continue;
            }
            assert_eq!(decode(&encoded), Some(vec![vm.clone()]));
            assert_eq!(
                profile::Profile::parse(&vm.boot_config().unwrap())
                    .unwrap()
                    .nics,
                vm.nics
            );
        }
    }
    for value in ["1,1", "3,3", "2,4", "", "2,0,1", "NAT"] {
        assert!(profile::Profile::parse(&format!("disk=/d\nnics={value}")).is_err());
    }
}

#[test]
fn third_disk_survives_reload_and_detaches_without_reordering() {
    let mut vm = installer();
    vm.disk3 = "/Lab/Données.avmdisk".into();
    vm.nics = [2, 1];
    let cfg = vm.boot_config().unwrap();
    let p = profile::Profile::parse(&cfg).unwrap();
    assert_eq!(
        (p.disk, p.disk2, p.disk3),
        (vm.disk.as_str(), vm.disk2.as_str(), vm.disk3.as_str())
    );
    assert_eq!(decode(&encode(&[vm.clone()])), Some(vec![vm.clone()]));
    vm.disk2.clear();
    vm.nics = [1, 0];
    assert_eq!(decode(&encode(&[vm.clone()])), Some(vec![vm.clone()]));
    vm.disk3 = vm.disk.to_ascii_uppercase();
    assert!(vm.validate().is_err());
    vm.disk3.clear();
    assert!(vm.validate().is_ok());
    assert!(!vm.boot_config().unwrap().contains("disk3="));
    assert!(profile::Profile::parse("disk=/a.img\ndisk3=/A.img").is_err());
    assert!(profile::Profile::parse("boot=iso\niso=/a.iso\ndisk3=/d.img").is_err());
}
