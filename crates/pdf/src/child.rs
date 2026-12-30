//! The drawing child: opens one file, answers page requests from stdin on stdout, and ends when
//! stdin does. A hostile file can only take this process, which holds no secret and has given up
//! the network, writing files, other programs, the Keychain and the user's other files.

use crate::wire::{self, Message};
use crate::{Pdf, PdfError};
use objc2_core_foundation::{CFBundle, CFMutableDictionary, CFRetained, CFString};
use std::ffi::{CStr, CString, OsString, c_char, c_int};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::path::Path;
use std::ptr;
use std::sync::mpsc;

/// Fonts come from the system's font service, and from the folder where users install them.
const SANDBOX: &str = r#"(version 1)
(allow default)
(deny network*)
(deny file-write*)
(deny process-exec*)
(deny process-fork)
(deny signal (target others))
(deny appleevent-send)
(deny lsopen)
(deny mach-lookup
  (global-name "com.apple.SecurityServer")
  (global-name "com.apple.securityd.xpc")
  (global-name "com.apple.pasteboard.1")
  (global-name "com.apple.coreservices.launchservicesd"))
(deny file-read-data (subpath "/Users") (subpath "/Volumes"))
(allow file-read-data (regex #"^/Users/[^/]+/Library/Fonts(/|$)"))
(allow file-read-data (literal "FILE"))
"#;

pub fn serve(file: Option<OsString>) -> ! {
    crash_quietly();
    stay_in_the_background();
    let served = file.and_then(|file| run(Path::new(&file)));
    leave(if served.is_some() { 0 } else { 1 })
}

/// `None` when it cannot go on.
fn run(file: &Path) -> Option<()> {
    let mut out = answers()?;
    let (ask, asked) = mpsc::channel();
    // On a thread of its own, so that the app's end also ends a drawing that never does.
    std::thread::spawn(move || {
        let mut request = Message::default();
        let mut input = std::io::stdin();
        while input.read_exact(&mut request).is_ok() && ask.send(request).is_ok() {}
        leave(0)
    });
    let refused = |error| match error {
        PdfError::Protected => wire::message(wire::PROTECTED, 0, 0),
        _ => wire::message(wire::BROKEN, 0, 0),
    };
    let opened = file
        .canonicalize()
        .map_err(|_| PdfError::Broken)
        .and_then(|file| {
            give_up_rights(&file).ok_or(PdfError::Broken)?;
            Pdf::open(&file)
        });
    let pdf = match opened {
        Ok(pdf) => pdf,
        Err(error) => return out.write_all(&refused(error)).ok(),
    };
    let pages = u32::try_from(pdf.page_count()).unwrap_or(u32::MAX);
    out.write_all(&wire::message(wire::OPENED, pages, 0)).ok()?;
    while let Ok(request) = asked.recv() {
        let [kind @ (wire::DRAW | wire::DRAW_PICTURE), page, longest] = wire::fields(&request)
        else {
            return None;
        };
        match pdf.render(page as usize, longest) {
            Ok(image) => {
                out.write_all(&wire::message(wire::PAGE, image.width, image.height))
                    .ok()?;
                out.write_all(&image.pixels).ok()?;
                if kind == wire::DRAW_PICTURE {
                    continue;
                }
                // After the pixels, so that a page whose text fails or hangs is still shown.
                match pdf.text(page as usize) {
                    Some(text) => {
                        let length = u32::try_from(text.text.len()).ok()?;
                        let header = wire::message(wire::TEXT, length, text.cut.into());
                        out.write_all(&header).ok()?;
                        out.write_all(text.text.as_bytes()).ok()?;
                    }
                    None => out.write_all(&wire::message(wire::BROKEN, 0, 0)).ok()?,
                }
            }
            Err(error) => out.write_all(&refused(error)).ok()?,
        }
    }
    Some(())
}

/// Stdout for the answers alone: what a framework prints goes where stderr goes.
fn answers() -> Option<File> {
    let own = std::io::stdout().as_fd().try_clone_to_owned().ok()?;
    // SAFETY: two descriptors this process owns.
    (unsafe { libc::dup2(2, 1) } == 1).then(|| File::from(own))
}

/// At once: exit handlers would run beside a drawing that still goes on.
fn leave(code: c_int) -> ! {
    // SAFETY: ends the process, with nothing left to write.
    unsafe { libc::_exit(code) }
}

/// A crash is an ordinary end here. Unhandled, macOS would tell the user that the app quit.
fn crash_quietly() {
    extern "C" fn end(_signal: c_int) {
        leave(1)
    }
    for signal in [
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGTRAP,
        libc::SIGABRT,
        libc::SIGFPE,
    ] {
        // SAFETY: `end` only calls `_exit`, which a handler may. It runs on the spare stack Rust
        // gives each of its threads, since the usual one may have run out.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = end as extern "C" fn(c_int) as usize;
            action.sa_flags = libc::SA_ONSTACK;
            libc::sigaction(signal, &action, ptr::null_mut());
        }
    }
}

/// PDFKit sets up a part of AppKit, which announces the process to the system as what its bundle
/// is: an app, with a Dock icon. As if the bundle's Info.plist said otherwise. The sandbox then
/// refuses the announcement too, which alone would end the process.
fn stay_in_the_background() {
    let info = CFBundle::main_bundle().and_then(|bundle| bundle.info_dictionary());
    let Some(info) = info else { return };
    let (key, yes) = (
        CFString::from_str("LSBackgroundOnly"),
        CFString::from_str("1"),
    );
    // SAFETY: the main bundle's dictionary is a mutable one, which apps rely on for this. It holds
    // objects under string keys and keeps both, and no other thread runs yet.
    unsafe {
        let info: CFRetained<CFMutableDictionary> = CFRetained::cast_unchecked(info);
        CFMutableDictionary::set_value(
            Some(&info),
            CFRetained::as_ptr(&key).as_ptr().cast(),
            CFRetained::as_ptr(&yes).as_ptr().cast(),
        );
    }
}

unsafe extern "C" {
    /// In libSystem. Marked deprecated since 10.8, with no replacement for a plain executable.
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
}

/// Before the file is read. `None` when the system refuses: then nothing is drawn.
fn give_up_rights(file: &Path) -> Option<()> {
    let file = file.to_str()?.replace('\\', "\\\\").replace('"', "\\\"");
    let profile = CString::new(SANDBOX.replace("FILE", &file)).ok()?;
    let mut error = ptr::null_mut();
    // SAFETY: a C string, and a place for the error, which is a C string when set. It is not
    // freed: the process ends.
    let result = unsafe { sandbox_init(profile.as_ptr(), 0, &mut error) };
    if result != 0 && !error.is_null() {
        // SAFETY: as above.
        eprintln!("{}", unsafe { CStr::from_ptr(error) }.to_string_lossy());
    }
    (result == 0).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::process::Command;

    const HERE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    const PROBE_DIR: &str = "SLACK_PDF_PROBE_DIR";

    #[test]
    fn the_child_gives_up_what_it_does_not_need() {
        // The probe gives up the right to delete, so its folder is made and removed here.
        let tmp = tempfile::tempdir().unwrap();
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "child::tests::probe"])
            .env(PROBE_DIR, tmp.path())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("1 passed"), "{said}");
    }

    /// It cannot be undone, so in a process of its own.
    #[test]
    #[ignore = "run by the test above"]
    fn probe() {
        // Run on its own, as `--ignored` does, it has no folder.
        let Some(dir) = std::env::var_os(PROBE_DIR) else {
            return;
        };
        // As awkward as a path gets.
        let name = format!("slack-pdf \"{}\\.pdf", std::process::id());
        let file = Path::new(&dir).join(name);
        std::fs::write(&file, "x").unwrap();
        let file = file.canonicalize().unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        TcpStream::connect(address).unwrap();
        std::fs::read(HERE).unwrap();

        give_up_rights(&file).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"x");
        std::fs::write(&file, "y").unwrap_err();
        std::fs::remove_file(&file).unwrap_err();
        TcpStream::connect(address).unwrap_err();
        Command::new("/usr/bin/true").status().unwrap_err();
        if HERE.starts_with("/Users/") {
            std::fs::read(HERE).unwrap_err();
        }
    }
}
