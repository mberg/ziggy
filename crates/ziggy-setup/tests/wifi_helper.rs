//! Runs the Pi's Wi-Fi helper (`deploy/ziggy-wifi`) against a stand-in `nmcli` that records
//! what it's asked and keeps profiles in a folder.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};

/// One file per profile, named by UUID, holding its network name; `open` lists the UUIDs of open
/// networks. `up` fails for the UUIDs
/// and network names in `bad`, with the text in `error`.
const NMCLI: &str = r#"#!/bin/sh
echo "$*" >> "$FAKE/log"
all="$*"
case "$all" in
    "-t -f UUID,TYPE connection show")
        for f in "$FAKE"/profiles/*; do echo "${f##*/}:802-11-wireless"; done
        echo "eth-1:802-3-ethernet" ;;
    "-t -f UUID,DEVICE connection show --active") echo "$(cat "$FAKE/active"):wlan0" ;;
    "--escape no -g 802-11-wireless.ssid connection show uuid "*)
        cat "$FAKE/profiles/${all##* }" ;;
    "-g 802-11-wireless-security.key-mgmt connection show uuid "*)
        grep -qx "${all##* }" "$FAKE/open" || echo wpa-psk ;;
    "connection add "*)
        while [ $# -gt 0 ]; do
            case "$1" in
                ssid) ssid=$2 ;;
                connection.uuid) uuid=$2 ;;
            esac
            shift
        done
        echo "$ssid" > "$FAKE/profiles/$uuid"
        case "$all" in *key-mgmt*) ;; *) echo "$uuid" >> "$FAKE/open" ;; esac ;;
    "connection delete uuid "*) rm "$FAKE/profiles/${all##* }" ;;
    "--wait 45 connection up uuid "*)
        name=$(cat "$FAKE/profiles/${all##* }") || exit 10
        if [ "$name" = "$(cat "$FAKE/bad")" ]; then cat "$FAKE/error"; exit 4; fi
        echo "${all##* }" > "$FAKE/active" ;;
    *"device wifi list"*) printf '*:80:WPA2:Home\n :50:WPA2:Next\\: Door\n' ;;
    *) exit 99 ;;
esac
"#;

struct Pi(tempfile::TempDir);

impl Pi {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        std::fs::create_dir_all(path.join("profiles")).unwrap();
        std::fs::write(path.join("profiles/home-1"), "Home\n").unwrap();
        std::fs::write(path.join("profiles/cabin-1"), "Cabin\n").unwrap();
        std::fs::write(path.join("active"), "home-1").unwrap();
        std::fs::write(path.join("bad"), "").unwrap();
        std::fs::write(path.join("open"), "").unwrap();
        std::fs::write(path.join("nmcli"), NMCLI).unwrap();
        std::fs::set_permissions(path.join("nmcli"), PermissionsExt::from_mode(0o755)).unwrap();
        Pi(dir)
    }

    fn refuse(&self, network: &str, error: &str) {
        std::fs::write(self.0.path().join("bad"), format!("{network}\n")).unwrap();
        std::fs::write(self.0.path().join("error"), error).unwrap();
    }

    fn run(&self, verb: &str, input: &str) -> (i32, String) {
        let dir = self.0.path();
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../deploy/ziggy-wifi");
        let mut child = Command::new("sh")
            .args([script, verb])
            .env("FAKE", dir)
            .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stdout).unwrap(),
        )
    }

    fn active(&self) -> String {
        let uuid = std::fs::read_to_string(self.0.path().join("active")).unwrap();
        self.name(uuid.trim())
    }

    fn name(&self, uuid: &str) -> String {
        std::fs::read_to_string(self.0.path().join("profiles").join(uuid))
            .unwrap()
            .trim_end()
            .to_string()
    }

    /// The names of the saved networks, sorted.
    fn saved(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.0.path().join("profiles"))
            .unwrap()
            .map(|f| self.name(f.unwrap().file_name().to_str().unwrap()))
            .collect();
        names.sort();
        names
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.0.path().join("log")).unwrap()
    }
}

const WRONG: &str = "Error: Connection activation failed: Secrets were required, but not provided.";

#[test]
fn list_prints_networks_then_saved_names() {
    let (code, out) = Pi::new().run("list", "");
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "*:80:WPA2:Home\n :50:WPA2:Next\\: Door\n--- saved\npassword:Cabin\npassword:Home\n"
    );
}

#[test]
fn an_open_network_with_a_saved_ones_name_leaves_its_login_alone() {
    let pi = Pi::new();
    assert_eq!(pi.run("join", "Cabin\nopen\n\n").0, 0);
    assert_eq!(pi.saved(), ["Cabin", "Cabin", "Home"]);
    assert!(pi.0.path().join("profiles/cabin-1").exists());
    let (_, out) = pi.run("list", "");
    assert!(out.contains("open:Cabin\n") && out.contains("password:Cabin\n"));
    // Joined again, the open login is replaced and the one with a password still isn't.
    assert_eq!(pi.run("join", "Cabin\nopen\n\n").0, 0);
    assert_eq!(pi.saved(), ["Cabin", "Cabin", "Home"]);
    // Back to the one with a password, by its saved login.
    assert_eq!(pi.run("join", "Cabin\nwpa\n\n").0, 0);
    let active = std::fs::read_to_string(pi.0.path().join("active")).unwrap();
    assert_eq!(active.trim(), "cabin-1");
}

#[test]
fn names_keep_their_accents() {
    let pi = Pi::new();
    assert_eq!(pi.run("join", "John’s café 📶\nwpa\npassword\n").0, 0);
    assert_eq!(pi.active(), "John’s café 📶");
    let script = include_str!("../../../deploy/ziggy-wifi");
    // Plain C makes nmcli print `?` for anything that isn't ASCII.
    assert!(script.contains("export LC_ALL=C.UTF-8\n"));
}

#[test]
fn a_new_network_is_joined_and_saved_with_its_exact_password() {
    let pi = Pi::new();
    let (code, _) = pi.run("join", "It's \"mine\" $HOME\nwpa\n pa\\ss `w` $x \n");
    assert_eq!(code, 0);
    assert_eq!(pi.active(), "It's \"mine\" $HOME");
    assert_eq!(pi.saved().len(), 3);
    assert!(
        pi.log()
            .contains("wifi-sec.key-mgmt wpa-psk wifi-sec.psk  pa\\ss `w` $x \n"),
        "{}",
        pi.log()
    );
}

#[test]
fn a_wrong_password_goes_back_and_saves_nothing() {
    let pi = Pi::new();
    pi.refuse("Next Door", WRONG);
    let (code, _) = pi.run("join", "Next Door\nwpa\nwrong password\n");
    assert_eq!(code, 2);
    assert_eq!(pi.active(), "Home");
    assert_eq!(pi.saved(), ["Cabin", "Home"]);
    assert!(
        pi.log()
            .trim_end()
            .ends_with("--wait 45 connection up uuid home-1")
    );
}

#[test]
fn a_new_password_that_fails_keeps_the_saved_login() {
    let pi = Pi::new();
    pi.refuse("Cabin", WRONG);
    assert_eq!(pi.run("join", "Cabin\nsae\nnew password\n").0, 2);
    assert_eq!(pi.name("cabin-1"), "Cabin");
    assert_eq!(pi.saved(), ["Cabin", "Home"]);
}

#[test]
fn a_new_password_that_works_replaces_the_saved_login() {
    let pi = Pi::new();
    assert_eq!(pi.run("join", "Cabin\nsae\nnew password\n").0, 0);
    assert_eq!(pi.active(), "Cabin");
    assert_eq!(pi.saved(), ["Cabin", "Home"]);
    assert!(!pi.0.path().join("profiles/cabin-1").exists());
}

#[test]
fn a_saved_network_joins_with_its_saved_login() {
    let pi = Pi::new();
    assert_eq!(pi.run("join", "Cabin\nwpa\n\n").0, 0);
    assert_eq!(pi.active(), "Cabin");
    assert!(!pi.log().contains("connection add"));
    // Not saved after all: ask for the password.
    assert_eq!(pi.run("join", "Next Door\nwpa\n\n").0, 2);
}

#[test]
fn an_open_network_joins_without_a_password_and_too_far_is_not_a_wrong_password() {
    let pi = Pi::new();
    assert_eq!(pi.run("join", "Cafe\nopen\n\n").0, 0);
    assert_eq!(pi.active(), "Cafe");
    pi.refuse("Cabin", "Error: The Wi-Fi network could not be found.");
    assert_eq!(pi.run("join", "Cabin\nwpa\n\n").0, 1);
    assert_eq!(pi.active(), "Cafe");
    assert_eq!(pi.run("anything", "").0, 64);
}
