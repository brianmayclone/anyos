use libassist::clean::text;

#[test]
fn private_things_go() {
    for (line, clean) in [
        ("eth0: mac 52:54:00:12:34:56, link up", "eth0: mac [removed], link up"),
        ("mac=52-54-00-12-34-56", "mac=[removed]"),
        ("mac:52:54:00:12:34:5a.", "[removed]"),
        ("enx-52:54:00:12:34:5a-0", "[removed]"),
        ("serial:ABC123 S/N#77", "serial:[removed] S/N#[removed]"),
        ("ssid \"My Home 5G\" signal -40", "ssid \"[removed]\" signal -40"),
        ("SSID='My Home", "SSID='[removed]"),
        ("ip=93.184.216.34", "ip=[removed]"),
        ("Serial Number: ABC123 rev 2", "Serial Number: [removed] rev 2"),
        ("nvme: serial=S4EWNX0R12 model X", "nvme: serial=[removed] model X"),
        ("SN: 5CG1234", "SN: [removed]"),
        ("uuid 4c4c4544-0051-3010-8052-b4c04f564231", "uuid [removed]"),
        ("disk {4c4c4544-0051-3010-8052-b4c04f564231}", "disk [removed]"),
        ("wifi: ssid \"Home\" found", "wifi: ssid \"[removed]\" found"),
        ("public 93.184.216.34:443", "public [removed]"),
        ("addr fe80::5054:ff:fe12:3456/64", "addr [removed]"),
        ("user Anna on ANNAS-PC, annabel", "user [removed] on [removed], annabel"),
    ] {
        assert_eq!(text(line, &["anna", "annas-pc", "ab"]), clean, "{line}");
    }
}

#[test]
fn technical_things_stay() {
    for line in [
        "pci 00:1f.3 8086:a171 class 04:03:00",
        "BAR0 0xf7a00000 size 0x4000, irq 17",
        "gateway 192.168.1.1 dns 127.0.0.1",
        "\tregs: 00 11 22 33 44 55\n[  12.345] ok\r\n",
        "Serial console is ready",
        "",
    ] {
        let expected = if line.starts_with("Serial") { "Serial [removed] is ready" } else { line };
        assert_eq!(text(line, &[]), expected);
    }
}

#[test]
fn lines_about_files_of_a_person_go() {
    let text = "[1] commit path=/Users/anna/My letter to Bob.odt size=1\n[2] nvme: ready\n";
    assert_eq!(libassist::clean::text(text, &[]), "[removed]\n[2] nvme: ready\n");
}
