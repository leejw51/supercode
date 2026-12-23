// Track only prefixes of these exact commands, never arbitrary input or password text.
const COMMANDS: [&str; 4] = ["sudo su", "sudo su -", "sudo -i", "sudo -s"];
pub struct Sudo {
    prefix: Option<&'static str>,
    waiting: Option<(&'static str, std::time::Instant)>,
    output: Vec<u8>,
}
impl Sudo {
    pub fn new() -> Self {
        Self {
            prefix: Some(""),
            waiting: None,
            output: Vec::new(),
        }
    }
    pub fn input(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.waiting = None;
            self.output.clear();
            if matches!(b, b'\r' | b'\n') {
                if let Some(cmd) = self.prefix
                    && COMMANDS.contains(&cmd)
                {
                    self.waiting = Some((cmd, std::time::Instant::now()));
                }
                self.prefix = Some("");
            } else if b == 3 {
                self.prefix = Some("");
            } else if let Some(prefix) = self.prefix {
                self.prefix = COMMANDS
                    .iter()
                    .find(|cmd| {
                        cmd.starts_with(prefix) && cmd.as_bytes().get(prefix.len()) == Some(&b)
                    })
                    .map(|cmd| &cmd[..prefix.len() + 1]);
            }
        }
    }
    pub fn output(&mut self, bytes: &[u8], user: &str) -> Option<&'static str> {
        let (cmd, when) = self.waiting?;
        if when.elapsed().as_secs() >= 12 || self.output.len() + bytes.len() > 1024 {
            self.waiting = None;
            self.output.clear();
            return None;
        }
        self.output.extend_from_slice(bytes);
        let text = std::str::from_utf8(&self.output).ok()?;
        // Allow the shell to echo the end of the command, then only a single prompt.
        let text = text.replace("\x1b[?2004l", "").replace("\r\n", "\n");
        let (echo, prompt) = text.split_once('\n')?;
        if !cmd.ends_with(echo.trim_matches('\r')) || prompt.contains('\n') {
            self.waiting = None;
            self.output.clear();
            return None;
        }
        let prompt = prompt.trim();
        if !(prompt.eq_ignore_ascii_case("password:")
            || prompt.eq_ignore_ascii_case(&format!("[sudo] password for {user}:"))
            || matches!(prompt, "암호:" | "비밀번호:"))
        {
            return None;
        }
        self.waiting = None;
        self.output.clear();
        Some(cmd)
    }
}

#[test]
fn shell_prompts_are_scoped() {
    let mut s = Sudo::new();
    assert_eq!(s.output(b"\r\nPassword:", "dev"), None);
    s.input(b"echo sudo su\r");
    assert_eq!(s.output(b"\r\nPassword:", "dev"), None);
    s.input(b"sudo ");
    s.input(b"su\r");
    assert_eq!(s.output(b"\r\n\x1b[?2004l\rPass", "dev"), None);
    assert_eq!(s.output(b"word: ", "dev"), Some("sudo su"));
    assert_eq!(s.output(b"\r\nPassword:", "dev"), None);
    s.input(b"sudo -i\r");
    assert_eq!(
        s.output(b"sudo -i\r\n[sudo] password for dev: ", "dev"),
        Some("sudo -i")
    );
    s.input(b"sudo su\r");
    assert_eq!(s.output(b"\r\nroot#\r\nPassword:", "dev"), None);
}
