// The ad rule set gets a new name whenever its content changes, so WebKit compiles it again.
fn main() {
    println!("cargo:rerun-if-changed=data/ads.json");
    let mut x: u64 = 0xcbf29ce484222325;
    for b in std::fs::read("data/ads.json").unwrap() { x = (x ^ b as u64).wrapping_mul(0x100000001b3); }
    println!("cargo:rustc-env=HAVEN_ADS_ID={x:016x}");
}
