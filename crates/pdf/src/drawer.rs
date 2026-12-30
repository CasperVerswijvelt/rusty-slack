//! The app's side of the drawing child: starts it, checks what it says, and ends it when it takes
//! too long or too much.

use crate::wire::{self, Message};
use crate::{Closed, MAX_LONGEST_PX, PageText, PdfError, Rgba, text};
use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_int};
use std::fs::File;
use std::io::{ErrorKind, PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::{Duration, Instant};

/// For one answer, the start of the child included.
const ANSWER_LIMIT: Duration = Duration::from_secs(15);
/// The child's memory as Activity Monitor counts it, in bytes.
const MEMORY_LIMIT: u64 = 1 << 30;
/// Between two looks at the limits.
const LOOK_MS: c_int = 50;

/// An open document in a process of its own, which ends when this is dropped.
pub struct Drawer {
    running: RefCell<Running>,
    program: PathBuf,
    file: PathBuf,
    closed: Closed,
    limit: Duration,
    pages: usize,
    /// A text step ended a child: no later one is asked for text.
    textless: Cell<bool>,
    /// The next page starts another child.
    restart: Cell<bool>,
}

/// The child and the pipes to it.
struct Running {
    child: Child,
    requests: PipeWriter,
    answers: PipeReader,
}

impl Drawer {
    /// Starts `program`, which calls [`crate::child_entry`]. Blocks until the file is open.
    /// `closed` is asked every 50 ms or so: once true, the running call ends the child.
    pub fn open(program: &Path, file: &Path, closed: Closed) -> Result<Self, PdfError> {
        let mut drawer = Self {
            running: RefCell::new(start(program, file).ok_or(PdfError::Broken)?),
            program: program.to_path_buf(),
            file: file.to_path_buf(),
            closed,
            limit: ANSWER_LIMIT,
            pages: 0,
            textless: Cell::new(false),
            restart: Cell::new(false),
        };
        drawer.pages = drawer.opened()?;
        Ok(drawer)
    }

    /// The page count a new child says first.
    fn opened(&self) -> Result<usize, PdfError> {
        match self.header(Instant::now() + self.limit)? {
            [wire::OPENED, pages, _] if pages > 0 => Ok(pages as usize),
            [wire::PROTECTED, ..] => Err(PdfError::Protected),
            _ => Err(PdfError::Broken),
        }
    }

    /// Another time limit for an answer than 15 s.
    pub fn answer_within(&mut self, limit: Duration) {
        self.limit = limit;
    }

    pub fn process_id(&self) -> Option<u32> {
        let running = self.running.borrow();
        running.child.0.get().map(|pid| pid as u32)
    }

    pub fn page_count(&self) -> usize {
        self.pages
    }

    /// As [`crate::Pdf::render`]. Once the child died or was ended, every page is `Broken`, but
    /// for a child lost to a page's text: another one draws on, without text.
    pub fn render(&self, page: usize, longest_px: u32) -> Result<Rgba, PdfError> {
        if page >= self.pages {
            return Err(PdfError::Broken);
        }
        let answer = self.ask(page as u32, longest_px.clamp(1, MAX_LONGEST_PX));
        if answer.is_none() {
            self.end();
        }
        answer.unwrap_or(Err(PdfError::Broken))
    }

    fn end(&self) {
        self.running.borrow().child.end();
    }

    /// `None` when the child is of no more use.
    fn ask(&self, page: u32, longest: u32) -> Option<Result<Rgba, PdfError>> {
        if self.restart.take() {
            *self.running.borrow_mut() = start(&self.program, &self.file)?;
            (self.opened().ok()? == self.pages).then_some(())?;
        }
        self.process_id()?;
        let until = Instant::now() + self.limit;
        let textless = self.textless.get();
        let kind = if textless {
            wire::DRAW_PICTURE
        } else {
            wire::DRAW
        };
        let request = wire::message(kind, page, longest);
        (&self.running.borrow().requests).write_all(&request).ok()?;
        match self.header(until).ok()? {
            [wire::PAGE, width, height]
                if (1..=longest).contains(&width) && (1..=longest).contains(&height) =>
            {
                // At most 64 MB.
                let mut pixels = vec![0; width as usize * height as usize * 4];
                self.read(&mut pixels, until)?;
                // The picture stands without its text; the child is then of no more use.
                let text = match textless {
                    true => None,
                    false => self.text(until).unwrap_or_else(|| {
                        self.end();
                        self.textless.set(true);
                        self.restart.set(true);
                        None
                    }),
                };
                Some(Ok(Rgba {
                    width,
                    height,
                    pixels,
                    text,
                }))
            }
            [wire::BROKEN, ..] => Some(Err(PdfError::Broken)),
            _ => None,
        }
    }

    /// What follows the pixels. `None` when the child is of no more use, `Some(None)` when it
    /// could not read the text.
    fn text(&self, until: Instant) -> Option<Option<PageText>> {
        match self.header(until).ok()? {
            [wire::TEXT, length, cut] if length as usize <= text::MAX_BYTES => {
                let mut bytes = vec![0; length as usize];
                self.read(&mut bytes, until)?;
                let raw = String::from_utf8_lossy(&bytes);
                Some(Some(text::clean(&raw, cut != 0)))
            }
            [wire::BROKEN, ..] => Some(None),
            _ => None,
        }
    }

    fn header(&self, until: Instant) -> Result<[u32; 3], PdfError> {
        let mut header = Message::default();
        self.read(&mut header, until).ok_or(PdfError::Broken)?;
        Ok(wire::fields(&header))
    }

    /// Fills `buffer`; `None` when the child ends or passes a limit, or the view closes.
    fn read(&self, buffer: &mut [u8], until: Instant) -> Option<()> {
        let mut filled = 0;
        let running = self.running.borrow();
        while filled < buffer.len() {
            let too_much = running.child.memory() > MEMORY_LIMIT;
            if too_much || Instant::now() >= until || (self.closed)() {
                return None;
            }
            if !readable(running.answers.as_raw_fd()) {
                continue;
            }
            match (&running.answers).read(&mut buffer[filled..]) {
                Ok(0) => return None,
                Ok(read) => filled += read,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        Some(())
    }
}

/// Waits [`LOOK_MS`] at most. Also true when the other end is gone.
fn readable(fd: RawFd) -> bool {
    let mut poll = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one entry, as said.
    unsafe { libc::poll(&mut poll, 1, LOOK_MS) == 1 }
}

/// A process of ours, until it is ended and its id given back.
struct Child(Cell<Option<libc::pid_t>>);

impl Child {
    /// 0 when it is gone: reading from it then says so.
    fn memory(&self) -> u64 {
        let Some(pid) = self.0.get() else { return 0 };
        // SAFETY: plain numbers, for which zero is valid.
        let mut usage: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        // SAFETY: `usage` is the struct the flavour asks for.
        let result =
            unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut usage).cast()) };
        if result == 0 {
            usage.ri_phys_footprint
        } else {
            0
        }
    }

    fn end(&self) {
        let Some(pid) = self.0.take() else { return };
        // SAFETY: a child nobody has waited for, so the id is still its own.
        unsafe {
            libc::kill(pid, libc::SIGKILL);
            while libc::waitpid(pid, ptr::null_mut(), 0) == -1
                && std::io::Error::last_os_error().kind() == ErrorKind::Interrupted
            {}
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.end();
    }
}

/// `std::process::Command` cannot keep the descriptors other libraries left open from the child.
fn start(program: &Path, file: &Path) -> Option<Running> {
    let (stdin, requests) = std::io::pipe().ok()?;
    let (answers, stdout) = std::io::pipe().ok()?;
    let nowhere = File::options().write(true).open("/dev/null").ok()?;
    let program = CString::new(program.as_os_str().as_bytes()).ok()?;
    let mode = CString::new(wire::CHILD_ARG).ok()?;
    let file = CString::new(file.as_os_str().as_bytes()).ok()?;
    let arguments = [
        program.as_ptr().cast_mut(),
        mode.as_ptr().cast_mut(),
        file.as_ptr().cast_mut(),
        ptr::null_mut(),
    ];
    let environment = [ptr::null_mut()];
    let given = [stdin.as_raw_fd(), stdout.as_raw_fd(), nowhere.as_raw_fd()];
    let mut pid = 0;
    // SAFETY: the actions and attributes are set up before use and destroyed once. The strings and
    // lists outlive the call, and both lists end in a null. With `CLOEXEC_DEFAULT` the child gets
    // the descriptors named here and no other.
    let started = unsafe {
        let mut actions = std::mem::zeroed();
        let mut attributes = std::mem::zeroed();
        if libc::posix_spawn_file_actions_init(&mut actions) != 0 {
            return None;
        }
        if libc::posix_spawnattr_init(&mut attributes) != 0 {
            libc::posix_spawn_file_actions_destroy(&mut actions);
            return None;
        }
        let flags = libc::POSIX_SPAWN_CLOEXEC_DEFAULT as libc::c_short;
        let ready = libc::posix_spawnattr_setflags(&mut attributes, flags) == 0
            && given.iter().zip(0..).all(|(from, to)| {
                libc::posix_spawn_file_actions_adddup2(&mut actions, *from, to) == 0
            });
        let started = ready
            && libc::posix_spawn(
                &mut pid,
                program.as_ptr(),
                &actions,
                &attributes,
                arguments.as_ptr(),
                environment.as_ptr(),
            ) == 0;
        libc::posix_spawnattr_destroy(&mut attributes);
        libc::posix_spawn_file_actions_destroy(&mut actions);
        started
    };
    started.then(|| Running {
        child: Child(Cell::new(Some(pid))),
        requests,
        answers,
    })
}
