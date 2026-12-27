use std::process::Command;

#[test]
fn worker_reports_the_workspace_version_without_starting_the_editor() {
    let output = Command::new(env!("CARGO_BIN_EXE_oxylayer-tool"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim_end(),
        concat!("OxyLayer ", env!("CARGO_PKG_VERSION"), " portal-v1")
    );
}
