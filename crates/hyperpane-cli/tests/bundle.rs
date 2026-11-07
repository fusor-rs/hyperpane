use std::{fs, process::Command};
use tempfile::TempDir;

/// A directory as `fusor build` writes it, with one page.
fn tiny_site() -> TempDir {
    let dist = tempfile::tempdir().expect("a temporary directory can be created");
    fs::write(
        dist.path().join(".fusor-output.json"),
        r#"{"version":1,"generation":"g-1","base_path":"/"}"#,
    )
    .expect("the temporary directory is writable");
    fs::write(dist.path().join("index.html"), "home").expect("the temporary directory is writable");
    dist
}

#[test]
fn refuses_an_output_directory_inside_the_bundled_one() {
    let dist = tiny_site();
    let out = dist.path().join("ios");
    let output = Command::new(env!("CARGO_BIN_EXE_hyperpane"))
        .args(["bundle", "--ios", "--name", "Nested", "--dist"])
        .arg(dist.path())
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("which the bundle copies"), "{stderr}");
    assert!(!out.join("Nested.app").exists());
}

#[test]
fn links_the_host_with_entitlement_sections() {
    let dist = tiny_site();
    let out = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_hyperpane"))
        .args(["bundle", "--ios", "--name", "Linked", "--dist"])
        .arg(dist.path())
        .arg("--out")
        .arg(out.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let load_commands = Command::new("otool")
        .arg("-l")
        .arg(out.path().join("Linked.app/hyperpane-host"))
        .output()
        .unwrap();
    let sections: Vec<_> = String::from_utf8_lossy(&load_commands.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("sectname __ent"))
        .map(str::to_owned)
        .collect();
    assert_eq!(sections, ["sectname __entitlements", "sectname __ents_der"]);
}

#[test]
fn device_bundle_is_ad_hoc_signed_and_packaged() {
    let dist = tiny_site();
    let out = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_hyperpane"))
        .args([
            "bundle", "--ios", "--device", "--ipa", "--name", "Signed", "--dist",
        ])
        .arg(dist.path())
        .arg("--out")
        .arg(out.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let verify = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(out.path().join("Signed.app"))
        .output()
        .unwrap();
    assert!(
        verify.status.success(),
        "{}",
        String::from_utf8_lossy(&verify.stderr)
    );
    let listing = Command::new("unzip")
        .arg("-Z1")
        .arg(out.path().join("Signed.ipa"))
        .output()
        .unwrap();
    let names = String::from_utf8_lossy(&listing.stdout);
    assert!(
        names
            .lines()
            .any(|name| name == "Payload/Signed.app/Info.plist"),
        "{names}"
    );
}
