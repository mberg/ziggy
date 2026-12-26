//! `ziggy allow`: lets another computer log in to a player, by adding that computer's public
//! SSH key to the ones the player accepts.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{Context, bail};
use dialoguer::Input;
use dialoguer::theme::ColorfulTheme;

use crate::remote::{Remote, quote};
use crate::wizard::{connect, ok, say};

/// The kinds of public key a player's SSH server accepts.
const KEY_TYPES: [&str; 7] = [
    "ssh-ed25519",
    "ssh-rsa",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "sk-ssh-ed25519@openssh.com",
    "sk-ecdsa-sha2-nistp256@openssh.com",
];

/// How to get the other computer's key.
const FIND_KEY: &str = "On the computer you want to allow, print its public key:\n\n  \
    cat ~/.ssh/id_ed25519.pub\n\n\
    If there's no such file, make a key first with `ssh-keygen -t ed25519`.\n";

/// One public key, checked.
#[derive(Debug, PartialEq)]
struct PublicKey {
    /// The key as it goes in the player's list: type, key and name.
    line: String,
    /// The key itself, without its type or name.
    data: String,
    /// What ssh-keygen says about it: size, fingerprint, name and type.
    summary: String,
}

impl PublicKey {
    fn parse(text: &str) -> anyhow::Result<Self> {
        if text.contains("PRIVATE KEY") {
            bail!(
                "that's a private key, which should stay on its own computer; \
                 use the public one, in the file ending in .pub"
            );
        }
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let (Some(line), None) = (lines.next(), lines.next()) else {
            bail!("expected one public key, on one line");
        };
        let mut words = line.split_whitespace();
        let (Some(kind), Some(data)) = (words.next(), words.next()) else {
            bail!("that isn't a whole public key; it starts with a type such as ssh-ed25519");
        };
        if !KEY_TYPES.contains(&kind) || line.contains(char::is_control) {
            bail!("that isn't a public key; one starts with a type such as ssh-ed25519");
        }
        Ok(Self {
            line: line.to_string(),
            data: data.to_string(),
            summary: summary(line)?,
        })
    }

    /// The key from the command line: pasted, with or without quotes, or a file holding it.
    fn from_args(args: &[String]) -> anyhow::Result<Self> {
        let text = args.join(" ");
        if text
            .split_whitespace()
            .next()
            .is_some_and(|w| KEY_TYPES.contains(&w))
        {
            return Self::parse(&text);
        }
        let path = PathBuf::from(&text);
        let contents = std::fs::read_to_string(&path).with_context(|| {
            format!("\"{text}\" is neither a public key nor a file that can be read.\n{FIND_KEY}")
        })?;
        Self::parse(&contents).with_context(|| format!("reading {}", path.display()))
    }
}

/// Has ssh-keygen read the key, which fails if any of it is missing or mistyped.
fn summary(line: &str) -> anyhow::Result<String> {
    let mut child = Command::new("ssh-keygen")
        .args(["-l", "-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("running ssh-keygen")?;
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(format!("{line}\n").as_bytes())?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("that public key is damaged or incomplete; copy the whole line again");
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Adds the key unless it's there, then prints `added` or `already` and the username. The new
/// list is written beside the old one and swapped in, so losing power part-way can't lock
/// every computer out.
fn allow_script(key: &PublicKey) -> String {
    format!(
        r#"set -e
umask 077
key={line}
data={data}
file="$HOME/.ssh/authorized_keys"
new="$file.ziggy-new"
mkdir -p "$HOME/.ssh"
if [ -f "$file" ] && awk -v k="$data" '!/^[ \t]*#/ {{ for (i = 1; i <= NF; i++) if ($i == k) found = 1 }} END {{ exit !found }}' "$file"; then
    echo already
else
    rm -f "$new"
    if [ -f "$file" ]; then cp -p "$file" "$new"; else : > "$new"; fi
    if [ -n "$(tail -c 1 "$new")" ]; then echo >> "$new"; fi
    printf '%s\n' "$key" >> "$new"
    sync "$new"
    mv -f "$new" "$file"
    sync
    echo added
fi
whoami
"#,
        line = quote(&key.line),
        data = quote(&key.data),
    )
}

/// The address to use from the other computer. It names the player's user, since the other
/// computer's own username may differ.
fn login(host: &str, user: &str) -> String {
    let address = host.rsplit_once('@').map_or(host, |(_, address)| address);
    format!("{user}@{address}")
}

pub fn allow(host: &str, key: &[String]) -> anyhow::Result<()> {
    let given = if key.is_empty() {
        None
    } else {
        Some(PublicKey::from_args(key)?)
    };
    let ssh = connect(host)?;
    let key = match given {
        Some(key) => key,
        None => {
            say(FIND_KEY);
            let pasted: String = Input::with_theme(&ColorfulTheme::default())
                .with_prompt("Paste the key here")
                .interact_text()?;
            PublicKey::parse(&pasted)?
        }
    };
    let out = ssh.run(&allow_script(&key))?;
    let mut lines = out.lines();
    let (Some(result), Some(user)) = (lines.next(), lines.next()) else {
        bail!("{host} gave an unexpected answer: {out}");
    };
    match result {
        "already" => ok(&format!("{host} already allows this key")),
        _ => ok(&format!("{host} now allows this key")),
    }
    say(&format!("  {}", key.summary));
    let login = login(host, user);
    say(&format!(
        "\nOn that computer, connect once and answer yes to trust the player:\n\n  \
         ssh {login}\n\n\
         After that, `ziggy update {login}` and the other commands work from there."
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Makes a key pair and returns the path of its public half.
    fn keygen(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let made = Command::new("ssh-keygen")
            .args([
                "-q",
                "-t",
                "ed25519",
                "-N",
                "",
                "-C",
                "it's Matt's laptop",
                "-f",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        path.with_extension("pub")
    }

    fn arg(path: &Path) -> [String; 1] {
        [path.to_str().unwrap().to_string()]
    }

    /// Runs the script as the player would, with `home` as the home folder.
    fn run(home: &Path, key: &PublicKey) -> String {
        let out = Command::new("bash")
            .arg("-c")
            .arg(allow_script(key))
            .env("HOME", home)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn reads_a_key_pasted_or_from_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = keygen(dir.path(), "id");
        let text = std::fs::read_to_string(&file).unwrap();
        let key = PublicKey::from_args(&arg(&file)).unwrap();
        assert_eq!(key.line, text.trim());
        assert!(key.summary.contains("SHA256:"), "{}", key.summary);
        assert_eq!(
            PublicKey::from_args(std::slice::from_ref(&text)).unwrap(),
            key
        );
        let words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        assert_eq!(PublicKey::from_args(&words).unwrap(), key);
    }

    #[test]
    fn refuses_what_isnt_one_whole_public_key() {
        let dir = tempfile::tempdir().unwrap();
        let file = keygen(dir.path(), "id");
        let text = std::fs::read_to_string(&file).unwrap();
        let private = PublicKey::from_args(&arg(&dir.path().join("id"))).unwrap_err();
        assert!(
            format!("{private:#}").contains("private key"),
            "{private:#}"
        );
        for bad in [
            String::new(),
            "ssh-ed25519".into(),
            text[..40].to_string(),
            text.replacen("ssh-ed25519", "ssh-rsa", 1),
            format!("command=\"reboot\" {text}"),
            format!("{text}{text}"),
        ] {
            assert!(PublicKey::parse(&bad).is_err(), "accepted {bad:?}");
        }
        assert!(PublicKey::from_args(&["no-such-file.pub".into()]).is_err());
    }

    #[test]
    fn adds_a_key_once_and_keeps_the_others() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir(&home).unwrap();
        let first = PublicKey::from_args(&arg(&keygen(dir.path(), "first"))).unwrap();
        let second = PublicKey::from_args(&arg(&keygen(dir.path(), "second"))).unwrap();
        let list = home.join(".ssh/authorized_keys");

        assert!(run(&home, &first).starts_with("added\n"));
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&list), 0o600);
        assert_eq!(mode(&home.join(".ssh")), 0o700);

        // A list whose last line has no newline, and the second key commented out.
        std::fs::write(&list, format!("#{}\n{}", second.line, first.line)).unwrap();
        assert!(run(&home, &second).starts_with("added\n"));
        let want = format!("#{}\n{}\n{}\n", second.line, first.line, second.line);
        assert_eq!(std::fs::read_to_string(&list).unwrap(), want);

        assert!(run(&home, &second).starts_with("already\n"));
        assert_eq!(std::fs::read_to_string(&list).unwrap(), want);
    }

    #[test]
    fn the_other_computer_is_told_the_players_user() {
        assert_eq!(login("den.local", "ziggy"), "ziggy@den.local");
        assert_eq!(login("pi@den.local", "pi"), "pi@den.local");
    }
}
