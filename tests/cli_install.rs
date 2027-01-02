#[path = "../src/cli_install.rs"]
mod cli_install;

use std::{
    env, fs,
    io::Write,
    os::unix::fs::{MetadataExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

const APP: &str = "Applications/Alloc Tilt.app/Contents/MacOS/alloc-tilt";

// Exercise the real current_exe and home resolution in a child process.
// Do not mutate environment variables shared with other tests.
#[test]
fn isolated_settings() {
    let Some(root) = env::var_os("ALLOC_TILT_TEST_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let action = env::var("ALLOC_TILT_TEST_ACTION").unwrap();
    assert_eq!(
        env::current_exe().unwrap(),
        root.join(if action == "invalid" {
            "Downloads/alloc-tilt"
        } else {
            APP
        })
    );
    assert_eq!(env::home_dir().unwrap(), root);
    let plan = cli_install::inspect().unwrap();
    match action.as_str() {
        "acl" | "late-acl" | "repair-acl" => {
            let grant = || {
                let user = Command::new("/usr/bin/id").arg("-un").output().unwrap();
                let name = String::from_utf8(user.stdout).unwrap();
                assert!(
                    Command::new("/bin/chmod")
                        .arg("+a")
                        .arg(format!(
                            "user:{} allow read,write,file_inherit",
                            name.trim()
                        ))
                        .arg(&root)
                        .status()
                        .unwrap()
                        .success()
                );
            };
            if action == "acl" {
                grant();
            }
            let error = plan
                .change(false, |_, after| {
                    if action != "acl" && !after {
                        grant();
                    }
                })
                .unwrap_err();
            assert!(format!("{error:#}").contains("ACL"), "{error:#}");
            let file = root.join(plan.name);
            if action == "acl" {
                assert!(!file.exists());
            } else {
                assert_eq!(file.metadata().unwrap().len(), 0);
                assert_eq!(
                    fs::File::open(&file).unwrap_err().kind(),
                    std::io::ErrorKind::PermissionDenied
                );
                assert_eq!(
                    fs::OpenOptions::new()
                        .write(true)
                        .open(&file)
                        .unwrap_err()
                        .kind(),
                    std::io::ErrorKind::PermissionDenied
                );
            }
        }
        "short-write" => {
            plan.apply(false).unwrap_err();
            let meta = root.join(plan.name).metadata().unwrap();
            assert_eq!(meta.len(), 512);
            assert_eq!(meta.mode() & 0o777, 0);
        }
        "install" | "repair" => {
            assert_eq!(plan.managed(), action == "repair");
            assert!(!plan.configured());
            assert_eq!(plan.problem, None);
            let backup = plan.apply(false).unwrap();
            assert_eq!(backup.is_some(), action == "repair");
            let installed = cli_install::inspect().unwrap();
            assert!(installed.configured());
            installed.apply(false).unwrap();
        }
        "remove" => {
            assert!(plan.managed());
            let mut editor = fs::OpenOptions::new()
                .append(true)
                .open(root.join(plan.name))
                .unwrap();
            let backup = plan.apply(true).unwrap().unwrap();
            editor.write_all(b"# late edit").unwrap();
            editor.sync_all().unwrap();
            assert!(fs::read(&backup).unwrap().ends_with(b"# late edit"));
            assert_eq!(backup.metadata().unwrap().mode() & 0o777, 0o600);
            assert_eq!(
                backup.parent().unwrap().metadata().unwrap().mode() & 0o777,
                0o700
            );
            assert!(!cli_install::inspect().unwrap().managed());
        }
        "conflict" | "invalid" => {
            assert!(plan.problem.is_some());
            assert!(plan.apply(false).is_err());
            assert!(plan.apply(true).is_err());
        }
        action if action.starts_with("dangling-") || action.starts_with("copy-") => {
            assert_eq!(plan.managed(), action.ends_with("repair"));
            let dest = root.join(plan.name);
            let target = root.join("user-profile");
            plan.change(false, |path, after| {
                if !after && action.starts_with("dangling-") {
                    symlink("user-profile", path).unwrap();
                } else if after && action.starts_with("copy-") {
                    assert!(
                        Command::new("/bin/cp")
                            .arg("-p")
                            .arg(path)
                            .arg(&target)
                            .status()
                            .unwrap()
                            .success()
                    );
                    fs::rename(&target, path).unwrap();
                }
            })
            .unwrap_err();
            if action.starts_with("dangling-") {
                assert_eq!(fs::read_link(dest).unwrap(), Path::new("user-profile"));
                assert!(!target.exists());
            } else {
                assert!(dest.is_file());
            }
            assert!(!cli_install::inspect().unwrap().managed());
        }
        action if action.starts_with("save-") => {
            assert_eq!(plan.managed(), action.ends_with("repair"));
            assert!(!plan.configured());
            plan.change(false, |dest, after| {
                if after != action.contains("after") {
                    return;
                }
                let save = root.join("editor-save");
                fs::write(&save, "export USER_SETTING=kept\n").unwrap();
                if action.contains("link") {
                    symlink("editor-save", root.join("save-link")).unwrap();
                    fs::rename(root.join("save-link"), dest).unwrap();
                } else {
                    fs::rename(save, dest).unwrap();
                }
            })
            .unwrap_err();
            assert_eq!(
                fs::read(root.join(plan.name)).unwrap(),
                b"export USER_SETTING=kept\n"
            );
        }
        "race" => {
            fs::write(root.join(".zshrc"), "# simultaneous edit").unwrap();
            assert!(plan.apply(false).is_err());
            assert!(plan.apply(true).is_err());
            assert_eq!(
                fs::read(root.join(".zshrc")).unwrap(),
                b"# simultaneous edit"
            );
        }
        _ => panic!(),
    }
}

fn fixture() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let home = home(temp.path());
    fs::create_dir_all(home.join(APP).parent().unwrap()).unwrap();
    let contents = home.join("Applications/Alloc Tilt.app/Contents");
    fs::write(contents.join("Info.plist"), "fixture").unwrap();
    let framework = contents.join("Frameworks/Sparkle.framework");
    fs::create_dir_all(&framework).unwrap();
    fs::write(framework.join("Sparkle"), "fixture").unwrap();
    fs::create_dir(home.join("bin")).unwrap();
    temp
}

fn home(base: &Path) -> PathBuf {
    base.canonicalize().unwrap().join("Mac User's $HOME")
}

fn settings(home: &Path, action: &str) {
    let exe = home.join(if action == "invalid" {
        "Downloads/alloc-tilt"
    } else {
        APP
    });
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    let next = home.join("test executable");
    fs::copy(env::current_exe().unwrap(), &next).unwrap();
    fs::rename(next, &exe).unwrap();
    let mut child = if action == "short-write" {
        // Limit this child only. Ignore SIGXFSZ so write_all gets EFBIG.
        let mut shell = Command::new("/bin/zsh");
        shell
            .args(["-fc", r#"trap "" XFSZ; ulimit -f 1; exec "$@""#, "test"])
            .arg(exe);
        shell
    } else {
        Command::new(exe)
    };
    let output = child
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env("ALLOC_TILT_TEST_ROOT", home)
        .env("ALLOC_TILT_TEST_ACTION", action)
        .args(["--exact", "isolated_settings", "--nocapture"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn inherited_acl_blocks_writes_before_and_after_the_probe() {
    for action in ["acl", "late-acl", "repair-acl"] {
        for name in [".zshrc", ".zlogin"] {
            let temp = fixture();
            let home = home(temp.path());
            if name == ".zlogin" {
                fs::write(home.join(".zshrc"), "# existing").unwrap();
            }
            let dir = if action == "repair-acl" {
                settings(&home, "install");
                let moved = home.with_file_name("Moved User");
                fs::rename(home, &moved).unwrap();
                moved
            } else {
                home
            };
            settings(&dir, action);
            shell(&dir, "! whence alloc-tilt");
        }
    }
}

#[test]
fn partial_script_is_not_sourced() {
    for name in [".zshrc", ".zlogin"] {
        let temp = fixture();
        let original = home(temp.path());
        let long = original.with_file_name("Long Home ".repeat(12));
        fs::rename(original, &long).unwrap();
        if name == ".zlogin" {
            fs::write(long.join(".zshrc"), "# existing").unwrap();
        }
        settings(&long, "short-write");
        let out = Command::new("/bin/zsh")
            .env_clear()
            .env("HOME", &long)
            .env("ZDOTDIR", &long)
            .env("PATH", "/usr/bin:/bin")
            .current_dir(&long)
            .args(["-lic", "print ready; ! whence alloc-tilt"])
            .output()
            .unwrap();
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        assert_eq!(out.stdout, b"ready\n");
    }
}

#[test]
fn never_follow_a_dangling_link_or_adopt_a_copy() {
    for name in [".zshrc", ".zlogin"] {
        for case in ["dangling", "copy"] {
            let temp = fixture();
            let original = home(temp.path());
            if name == ".zlogin" {
                fs::write(original.join(".zshrc"), "# existing").unwrap();
            }
            settings(&original, &format!("{case}-install"));
            fs::remove_file(original.join(name)).unwrap();
            settings(&original, "install");
            let moved = original.with_file_name("Moved User");
            fs::rename(original, &moved).unwrap();
            settings(&moved, &format!("{case}-repair"));
        }
    }
}

#[test]
fn atomic_save_during_install_or_repair_remains_active() {
    for timing in ["before", "after", "before-link", "after-link"] {
        let temp = fixture();
        let original = home(temp.path());
        settings(&original, &format!("save-{timing}-install"));
        assert_eq!(shell(&original, "print -r -- $USER_SETTING"), "kept\n");
        fs::remove_file(original.join(".zshrc")).unwrap();
        settings(&original, "install");
        let moved = original.with_file_name("Moved User");
        fs::rename(original, &moved).unwrap();
        settings(&moved, &format!("save-{timing}-repair"));
        assert_eq!(shell(&moved, "print -r -- $USER_SETTING"), "kept\n");
    }
}

#[test]
fn reject_downloads_and_repair_a_moved_installation() {
    let temp = fixture();
    let original = home(temp.path());
    settings(&original, "invalid");
    assert!(!original.join(".zshrc").exists());
    settings(&original, "install");
    let moved = original.with_file_name("Moved User");
    fs::rename(original, &moved).unwrap();
    settings(&moved, "repair");
    assert_eq!(
        shell(&moved, "whence -p alloc-tilt").trim(),
        moved.join(APP).to_str().unwrap()
    );
    settings(&moved, "remove");
    assert!(!moved.join(".zshrc").exists());
}

fn shell(home: &Path, command: &str) -> String {
    let out = Command::new("/bin/zsh")
        .env_clear()
        .env("HOME", home)
        .env("ZDOTDIR", home)
        .env("PATH", "/usr/bin:/bin")
        .current_dir(home)
        .args(["-lic", command])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn login_shell_tracks_replaced_bundle_and_removal() {
    let temp = fixture();
    let home = home(temp.path());
    fs::write(home.join(".zshrc"), "export EXISTING=kept\n").unwrap();
    settings(&home, "install");
    let exe = home.join(APP);
    let app = home.join("Applications/Alloc Tilt.app");
    if cfg!(sparkle) {
        fs::rename(&app, home.join("old.app")).unwrap();
        assert!(
            Command::new("script/release/bundle.sh")
                .env("SPARKLE_PUBLIC_KEY", "test-only")
                .arg(&app)
                .args([
                    env!("CARGO_BIN_EXE_alloc-tilt"),
                    "1.0.0",
                    "test.alloc-tilt",
                    "https://example.invalid/appcast.xml"
                ])
                .status()
                .unwrap()
                .success()
        );
    } else {
        let replacement = home.join("update");
        fs::copy(env!("CARGO_BIN_EXE_alloc-tilt"), &replacement).unwrap();
        fs::rename(replacement, &exe).unwrap();
    }
    assert_eq!(
        shell(&home, "print -r -- $EXISTING; whence -p alloc-tilt"),
        format!("kept\n{}\n", exe.display())
    );
    let help: serde_json::Value = serde_json::from_str(&shell(&home, "alloc-tilt --help")).unwrap();
    assert!(help["commands"].is_array());
    let moved = home.join("moved.app");
    fs::rename(&app, &moved).unwrap();
    symlink(&moved, &app).unwrap();
    shell(&home, "! whence alloc-tilt");
    fs::remove_file(&app).unwrap();
    fs::rename(moved, &app).unwrap();
    fs::rename(app.join("Contents/Frameworks"), home.join("frameworks")).unwrap();
    shell(&home, "! whence alloc-tilt");
    settings(&home, "remove");
    assert!(!home.join(".zlogin").exists());
    assert_eq!(
        fs::read(home.join(".zshrc")).unwrap(),
        b"export EXISTING=kept\n"
    );
    assert_eq!(
        shell(&home, "print -r -- $EXISTING; ! whence alloc-tilt"),
        "kept\n"
    );
}

#[test]
fn protect_existing_files_links_and_edits() {
    let temp = fixture();
    let home = home(temp.path());
    let frameworks = home.join("Applications/Alloc Tilt.app/Contents/Frameworks");
    fs::rename(&frameworks, home.join("missing")).unwrap();
    settings(&home, "conflict");
    fs::rename(home.join("missing"), frameworks).unwrap();
    let command = home.join("bin/alloc-tilt");
    fs::write(home.join(".zshrc"), "export PATH=\"$HOME/bin:$PATH\"").unwrap();
    fs::write(&command, "mine").unwrap();
    settings(&home, "conflict");
    assert_eq!(fs::read(&command).unwrap(), b"mine");
    fs::remove_file(&command).unwrap();
    symlink("missing", &command).unwrap();
    settings(&home, "conflict");
    assert_eq!(fs::read_link(&command).unwrap(), Path::new("missing"));
    fs::remove_file(command).unwrap();
    let rc = home.join(".zshrc");
    fs::remove_file(&rc).unwrap();
    fs::write(home.join(".zprofile"), "unsetopt RCS").unwrap();
    settings(&home, "conflict");
    fs::remove_file(home.join(".zprofile")).unwrap();
    symlink("missing", &rc).unwrap();
    settings(&home, "conflict");
    fs::remove_file(&rc).unwrap();
    settings(&home, "race");
    fs::remove_file(&rc).unwrap();
    settings(&home, "install");
    settings(&home, "race");
    fs::write(&rc, "alias alloc-tilt=my-own").unwrap();
    settings(&home, "conflict");
    assert_eq!(fs::read(&rc).unwrap(), b"alias alloc-tilt=my-own");
}
