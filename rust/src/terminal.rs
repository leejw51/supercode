use crate::{
    cli::Input,
    images::{self, Images},
    shutdown::STOP,
};
use anyhow::Result;
use crossterm::{
    cursor::Show,
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode as K, KeyEventKind,
        KeyModifiers as M,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    TerminalOptions, Viewport,
    prelude::*,
    widgets::{Block, Borders, Paragraph},
};
use std::{
    io::{self, IsTerminal},
    sync::{Mutex, mpsc},
    time::Duration,
};
use tui_textarea::TextArea;

const HELP: &str = "  Ctrl+V /paste   attach clipboard    /image PATH  attach file
  Backspace       remove last image on empty prompt
  Ctrl+J          new line            ↑ / ↓        history
  /sessions       list sessions       /new NAME   /switch ID
  /rename NAME    rename session      /cd PATH    change base folder
  /status /diff   Git changes         /review   review the current diff
  /build [TASK]   implement a plan or a new task
  /plan TASK      plan work           /compact  summarize model context
  /context /cost  history and usage   /tasks [N]   recent goals
  /outputs        saved tool results  /output N [OFFSET]   read result
  /search TERMS   search project      /library TERMS   all projects
  /clear          drop attachments    /memory      project notes
  !command        execute Bash        Ctrl+C / Ctrl+Z / /quit  exit";
const MINT: Color = Color::Rgb(137, 240, 200);

fn attach(list: &mut Images, data: Vec<u8>) -> Result<()> {
    list.push(data);
    if let Err(e) = images::validate(list) {
        list.pop();
        return Err(e);
    }
    Ok(())
}

// Never let background requests write into an active editor.
static DEFERRED: Mutex<Option<Vec<String>>> = Mutex::new(None);

pub fn log(message: String) {
    let mut state = DEFERRED.lock().unwrap();
    if let Some(lines) = state.as_mut() {
        if lines.len() < 64 {
            lines.push(message);
        } else if lines.len() == 64 {
            lines.push("[further background messages omitted]".into());
        }
    } else if io::stderr().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb") {
        eprintln!("\r\x1b[2K{message}");
    } else {
        eprintln!("{message}");
    }
}

struct Raw {
    alternate: bool,
}
impl Drop for Raw {
    fn drop(&mut self) {
        if self.alternate {
            let _ = execute!(io::stderr(), LeaveAlternateScreen);
        }
        let _ = execute!(io::stderr(), DisableBracketedPaste, Show);
        let _ = disable_raw_mode();
        let mut state = DEFERRED.lock().unwrap();
        for line in state.take().unwrap_or_default() {
            eprintln!("{line}");
        }
    }
}

pub struct Terminal {
    tui: bool,
    pub interactive: bool,
    one: Option<String>,
    pending: Images,
    history: Vec<String>,
    mode: String,
    lines: Option<mpsc::Receiver<io::Result<String>>>,
}

impl Terminal {
    pub fn new(input: Input) -> Result<Self> {
        let mut pending = vec![];
        for path in input.image {
            attach(&mut pending, images::read(&path)?)?
        }
        if input.paste {
            attach(&mut pending, images::clipboard()?)?
        }
        let interactive = input.words.is_empty();
        let tui = interactive
            && io::stdin().is_terminal()
            && io::stderr().is_terminal()
            && std::env::var("TERM").as_deref() != Ok("dumb");
        Ok(Self {
            tui,
            interactive,
            one: (!interactive).then(|| input.words.join(" ")),
            pending,
            history: vec![],
            mode: String::new(),
            lines: None,
        })
    }

    pub fn welcome(&mut self, mode: &str, cwd: &str) {
        self.mode = mode.to_owned();
        if self.tui {
            eprintln!(
                "\n\x1b[38;5;121m  ╭─────╮    \x1b[1mSUPERCODE\x1b[0m  \x1b[2mv{}\x1b[0m
\x1b[38;5;121m  │ › _ │\x1b[0m    {mode}  ·  Bash  ·  {scope}
\x1b[38;5;121m  ╰───╮ ╯\x1b[0m    {cwd}\n",
                env!("CARGO_PKG_VERSION"),
                scope = if cfg!(target_os = "macos") {
                    "agent folder limits"
                } else {
                    "unrestricted"
                }
            );
        }
    }

    fn compose(&mut self) -> Result<Option<String>> {
        // Crossterm's inline cursor query writes to stdout. Keep redirected output clean.
        let alternate = !io::stdout().is_terminal();
        *DEFERRED.lock().unwrap() = Some(Vec::new());
        let _raw = Raw { alternate };
        enable_raw_mode()?;
        if alternate {
            execute!(io::stderr(), EnterAlternateScreen)?;
        }
        execute!(io::stderr(), EnableBracketedPaste)?;
        let mut screen = ratatui::Terminal::with_options(
            CrosstermBackend::new(io::stderr()),
            TerminalOptions {
                viewport: if alternate {
                    Viewport::Fullscreen
                } else {
                    Viewport::Inline(7)
                },
            },
        )?;
        let mut editor = TextArea::default();
        editor.set_cursor_line_style(Style::default());
        editor.set_cursor_style(Style::default().bg(MINT).fg(Color::Black));
        editor.set_placeholder_text("Describe a task, paste an image or type ! for Bash");
        let mut index = self.history.len();
        let mut draft = String::new();
        let mut notice = String::new();
        let answer = loop {
            screen.draw(|f| {
                let [head, body, foot] = Layout::vertical([
                    Constraint::Length(1),
                    Constraint::Min(2),
                    Constraint::Length(1),
                ])
                .areas(Rect {
                    height: f.area().height.min(7),
                    ..f.area()
                });
                let labels = self
                    .pending
                    .iter()
                    .enumerate()
                    .map(|(i, b)| format!(" [Image #{} · {} KB] ", i + 1, b.len().div_ceil(1024)))
                    .collect::<String>();
                let heading = if labels.is_empty() {
                    format!("  ◇  {}   ·   {} messages", self.mode, self.history.len())
                } else {
                    labels
                };
                f.render_widget(Paragraph::new(heading).fg(MINT), head);
                let block = Block::default()
                    .borders(Borders::TOP | Borders::BOTTOM)
                    .border_style(Style::default().fg(Color::DarkGray));
                let inner = block.inner(body);
                f.render_widget(block, body);
                let [lead, area] =
                    Layout::horizontal([Constraint::Length(3), Constraint::Min(1)]).areas(inner);
                f.render_widget(Paragraph::new(" ❯").fg(MINT), lead);
                f.render_widget(&editor, area);
                let hint = if !notice.is_empty() {
                    notice.as_str()
                } else if !self.pending.is_empty() {
                    "  Backspace on empty removes image  ·  /clear removes all"
                } else if foot.width < 68 {
                    "  ^V image   ^J line   /help"
                } else {
                    "  Enter send   Ctrl+J newline   Ctrl+V image   ↑ history   /help"
                };
                f.render_widget(
                    Paragraph::new(hint).fg(if notice.is_empty() {
                        Color::Gray
                    } else {
                        Color::Yellow
                    }),
                    foot,
                );
            })?;
            notice.clear();
            while !STOP.is_cancelled() && !event::poll(Duration::from_millis(100))? {}
            if STOP.is_cancelled() {
                break None;
            }
            let ev = event::read()?;
            let key = match ev {
                Event::Paste(s) if !s.is_empty() => {
                    editor.insert_str(s);
                    continue;
                }
                Event::Paste(_) => {
                    if let Ok(data) = images::clipboard()
                        && let Err(e) = attach(&mut self.pending, data)
                    {
                        notice = e.to_string()
                    }
                    continue;
                }
                Event::Key(k) if k.kind != KeyEventKind::Release => k,
                _ => continue,
            };
            let ctrl = key.modifiers.contains(M::CONTROL);
            let empty = editor.is_empty();
            match key.code {
                K::Char('d') if ctrl && empty => break None,
                K::Char('c' | 'z') if ctrl => break None,
                K::Char('v' | 'V') if ctrl || key.modifiers.contains(M::SUPER) => {
                    if let Err(e) =
                        images::clipboard().and_then(|data| attach(&mut self.pending, data))
                    {
                        notice = e.to_string()
                    }
                }
                K::Backspace if empty => {
                    self.pending.pop();
                }
                K::Char('j') if ctrl => {
                    editor.insert_newline();
                }
                K::Enter if !key.modifiers.is_empty() => {
                    editor.insert_newline();
                }
                K::Enter => break Some(editor.lines().join("\n")),
                K::Up if editor.cursor().0 == 0 && index > 0 => {
                    if index == self.history.len() {
                        draft = editor.lines().join("\n");
                    }
                    index -= 1;
                    editor.select_all();
                    editor.insert_str(&self.history[index]);
                }
                K::Down
                    if index < self.history.len()
                        && editor.cursor().0 + 1 == editor.lines().len() =>
                {
                    index += 1;
                    editor.select_all();
                    editor.cut();
                    editor.insert_str(self.history.get(index).unwrap_or(&draft));
                }
                _ => {
                    editor.input(key);
                }
            }
        };
        screen.clear()?;
        Ok(answer)
    }

    pub fn read(&mut self) -> Result<Option<(String, Images)>> {
        loop {
            if STOP.is_cancelled() {
                return Ok(None);
            }
            let text = if !self.interactive {
                let Some(line) = self.one.take() else {
                    return Ok(None);
                };
                line
            } else if self.tui {
                let Some(s) = self.compose()? else {
                    return Ok(None);
                };
                s
            } else {
                let lines = self.lines.get_or_insert_with(|| {
                    let (tx, rx) = mpsc::sync_channel(1);
                    std::thread::spawn(move || {
                        for line in io::stdin().lines() {
                            if tx.send(line).is_err() {
                                break;
                            }
                        }
                    });
                    rx
                });
                match lines.recv_timeout(Duration::from_millis(100)) {
                    Ok(line) => line?,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
                }
            };
            let mut line = text.trim();
            if self.interactive {
                match line {
                    "/quit" | "/exit" => return Ok(None),
                    "/help" => {
                        eprintln!("{HELP}");
                        continue;
                    }
                    "/clear" => {
                        self.pending.clear();
                        continue;
                    }
                    "/paste" => {
                        if let Err(e) =
                            images::clipboard().and_then(|data| attach(&mut self.pending, data))
                        {
                            eprintln!("{e}")
                        }
                        continue;
                    }
                    s if s.starts_with("/image ") => {
                        let path = s[7..].trim().trim_matches(['\'', '"']);
                        if let Err(e) = images::read(path.as_ref())
                            .and_then(|data| attach(&mut self.pending, data))
                        {
                            eprintln!("{e}")
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            if line.is_empty() {
                if self.pending.is_empty() {
                    continue;
                }
                line = "Describe the attached image(s).";
            }
            if self.tui {
                self.history.push(line.to_owned());
                eprintln!("\x1b[38;5;121m❯\x1b[0m {line}");
            }
            return Ok(Some((line.to_owned(), std::mem::take(&mut self.pending))));
        }
    }
    pub fn answer(&self, result: Result<String>) -> Result<()> {
        match result {
            Ok(text) => {
                if self.tui {
                    eprintln!("\n\x1b[38;5;121m● SUPERCODE\x1b[0m")
                }
                println!("{text}");
            }
            Err(e) if self.interactive => eprintln!("{e:#}"),
            Err(e) => return Err(e),
        }
        Ok(())
    }
}

// Only foreground terminal requests may paint stderr. A guard clears the bar
// even when the enclosing future is dropped during shutdown.
pub async fn working<T>(request: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    let run = crate::activity::Activity::new(true);
    let request = run.clone().scope(request);
    if !io::stderr().is_terminal() || std::env::var("TERM").as_deref() == Ok("dumb") {
        return request.await;
    }
    struct Bar(mpsc::Sender<()>, Option<std::thread::JoinHandle<()>>);
    impl Drop for Bar {
        fn drop(&mut self) {
            let _ = self.0.send(());
            if let Some(handle) = self.1.take() {
                let _ = handle.join();
            }
        }
    }
    let (tx, rx) = mpsc::channel();
    let _bar = Bar(
        tx,
        Some(std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let mut tick = 0usize;
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                rx.recv_timeout(Duration::from_millis(120))
            {
                let left = (tick % 24).abs_diff(12);
                let label = run.label();
                let short = label
                    .split("  ")
                    .next()
                    .unwrap_or("Working")
                    .chars()
                    .take(30)
                    .collect::<String>();
                eprint!(
                    "\r\x1b[2K[{}===={}] {short} · {}s · Ctrl+C/Z cancel",
                    " ".repeat(left),
                    " ".repeat(12 - left),
                    start.elapsed().as_secs()
                );
                tick += 1;
            }
            if tick > 0 {
                eprint!("\r\x1b[2K");
            }
        })),
    );
    request.await
}
