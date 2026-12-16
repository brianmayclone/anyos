// SPDX-License-Identifier: MIT
//! Host-only recorder. Save a single synthetic exchange for offline replay
//! inside the disposable anyOS guest. The OpenSSL server never opens a socket.
const FIXTURE_SCRIPT: &str = env!("WIFI_FIXTURE_SCRIPT");
include!("host.rs");

fn main() {
    let dst = PathBuf::from(std::env::args_os().nth(1).unwrap());
    let data = Fixtures::new();
    let ca = data.read("ca.der");
    let leaf = data.read("rsa.der");
    let key = Zeroizing::new(data.read("rsa.pk8"));
    let chain = &[leaf.as_slice()];
    for name in ["ca.der", "unrelated.der", "rsa.der", "rsa.pk8"] {
        fs::copy(data.0.join(name), dst.join(name)).unwrap();
    }
    for mutual in [true, false] {
        let cfg = config(&ca, chain, &key);
        let mut client = BearSslClient::new(cfg).unwrap();
        let mut server = data.peer(mutual);
        let hello = client.exchange(&[]).unwrap();
        let (challenge, _) = server.feed(&hello);
        let proof = client.exchange(&challenge).unwrap();
        let (finished, expected) = server.feed(&proof);
        if mutual {
            assert!(client.exchange(&finished).unwrap().is_empty());
            let mut out = Zeroizing::new([0; 64]);
            client.export_msk(&mut out).unwrap();
            let exporter = expected.unwrap();
            assert!(*out == *exporter);
            fs::write(dst.join("hello"), hello).unwrap();
            fs::write(dst.join("proof"), proof).unwrap();
            fs::write(dst.join("server"), challenge).unwrap();
            fs::write(dst.join("finish"), finished).unwrap();
            fs::write(dst.join("msk"), *exporter).unwrap();
        } else {
            assert!(client.exchange(&finished).is_err());
            fs::write(dst.join("oneway"), challenge).unwrap();
            fs::write(dst.join("endone"), finished).unwrap();
        }
    }
}
