use alloy_primitives::{Address, Signature, hex};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ml_dsa::{EncodedVerifyingKey, MlDsa65, VerifyingKey};
use serde_json::Value;
use sha3::{Digest, Sha3_256};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    time::{Duration, Instant},
};

fn random() -> String {
    hex::encode(rand::random::<[u8; 24]>())
}
fn settings(path: &PathBuf) -> Result<(Option<Address>, Option<String>)> {
    let mut owner = None;
    let mut pin = None;
    if path.try_exists()? {
        for entry in dotenvy::from_path_iter(path)? {
            let (k, v) = entry?;
            match k.as_str() {
                "OWNER_WALLET" if !v.trim().is_empty() => owner = Some(v.trim().parse()?),
                "OWNER_PQ_KEY" if !v.trim().is_empty() => pin = Some(v),
                _ => {}
            }
        }
    }
    Ok((owner, pin))
}

pub struct Auth {
    desktop: Option<String>,
    file: PathBuf,
    owner: Option<Address>,
    pin: Option<String>,
    setup: Option<(String, Option<tempfile::NamedTempFile>)>,
    challenges: HashMap<String, Instant>,
    sessions: HashMap<String, Instant>,
}
impl Auth {
    pub fn workspace(&self) -> Result<Option<crate::workspace::Workspace>> {
        if self.desktop.is_some() {
            return Ok(Some(crate::workspace::Workspace::desktop()?));
        }
        self.owner.map(crate::workspace::Workspace::new).transpose()
    }
    pub fn has_owner(&self) -> bool {
        self.owner.is_some()
    }
    pub fn desktop(token: String) -> Self {
        Self {
            desktop: Some(token),
            file: PathBuf::new(),
            owner: None,
            pin: None,
            setup: None,
            challenges: HashMap::new(),
            sessions: HashMap::new(),
        }
    }
    pub fn new(file: PathBuf) -> Result<Self> {
        let (owner, pin) = settings(&file)?;
        ensure!(
            owner != Some(Address::ZERO),
            "OWNER_WALLET cannot be the zero address"
        );
        let setup = if owner.is_none() || pin.is_none() {
            let code = random()[..16].to_owned();
            let private = if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                eprintln!("One-time owner setup code: {code}");
                None
            } else {
                let mut f = tempfile::Builder::new()
                    .prefix("setup-")
                    .tempfile_in(file.parent().context("home")?)?;
                writeln!(f, "{code}")?;
                eprintln!("Owner setup file: {}", f.path().display());
                Some(f)
            };
            Some((code, private))
        } else {
            None
        };
        Ok(Self {
            desktop: None,
            file,
            owner,
            pin,
            setup,
            challenges: HashMap::new(),
            sessions: HashMap::new(),
        })
    }
    pub fn challenge(&mut self, origin: &str) -> Value {
        self.challenges.retain(|_, t| *t > Instant::now());
        if self.challenges.len() >= 256 {
            self.challenges.clear()
        }
        let challenge = format!(
            "Supercode login v1\nAuthorize Bash access at {origin}\nNonce: {}",
            random()
        );
        self.challenges
            .insert(challenge.clone(), Instant::now() + Duration::from_secs(120));
        serde_json::json!({"challenge":challenge,"setup":self.setup.is_some()})
    }
    pub fn valid(&self, token: &str) -> bool {
        if let Some(capability) = &self.desktop {
            return token == capability;
        }
        self.sessions
            .get(token)
            .is_some_and(|t| *t > Instant::now())
    }
    pub fn logout(&mut self, token: &str) {
        self.sessions.remove(token);
    }
    pub fn login(&mut self, v: Value) -> Result<String> {
        ensure!(self.desktop.is_none(), "desktop has no login");
        let field = |k: &str| v[k].as_str().context("missing proof");
        let challenge = field("challenge")?;
        ensure!(
            self.challenges
                .remove(challenge)
                .is_some_and(|t| t > Instant::now()),
            "expired"
        );
        if let Some((code, _)) = &self.setup {
            ensure!(field("code")? == code, "invalid setup code");
        }
        let key = B64.decode(field("key")?)?;
        let pin = hex::encode(Sha3_256::digest(&key));
        ensure!(
            self.pin.as_ref().is_none_or(|k| k == &pin),
            "wrong login key"
        );
        let msg = format!("{challenge}\nML-DSA-65: {pin}");
        let wallet = Signature::from_raw(&B64.decode(field("wallet")?)?)?
            .recover_address_from_msg(msg.as_bytes())?;
        ensure!(self.owner.is_none_or(|a| a == wallet), "wrong owner");
        let enc = EncodedVerifyingKey::<MlDsa65>::try_from(key.as_slice())
            .map_err(|_| anyhow::anyhow!("bad key"))?;
        let sig = ml_dsa::Signature::<MlDsa65>::try_from(B64.decode(field("proof")?)?.as_slice())
            .map_err(|_| anyhow::anyhow!("bad proof"))?;
        ensure!(
            VerifyingKey::<MlDsa65>::decode(&enc).verify_with_context(
                msg.as_bytes(),
                b"supercode/login/v1",
                &sig
            ),
            "invalid signature"
        );
        if self.setup.is_some() {
            let dir = self.file.parent().context("missing settings directory")?;
            let lock = fs::File::open(dir)?;
            lock.lock()?;
            ensure!(
                settings(&self.file)? == (self.owner, self.pin.clone()),
                "settings changed"
            );
            let old = if self.file.try_exists()? {
                fs::read_to_string(&self.file)?
            } else {
                String::new()
            };
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))?;
            for line in old.lines() {
                let name = line
                    .split('=')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_start_matches("export ")
                    .trim();
                if !matches!(name, "OWNER_WALLET" | "OWNER_PQ_KEY") {
                    writeln!(tmp, "{line}")?;
                }
            }
            writeln!(tmp, "OWNER_WALLET={wallet}\nOWNER_PQ_KEY={pin}")?;
            tmp.persist(&self.file)?;
            self.owner = Some(wallet);
            self.pin = Some(pin);
            self.setup = None;
            self.challenges.clear();
        }
        self.sessions.retain(|_, t| *t > Instant::now());
        let token = random();
        self.sessions
            .insert(token.clone(), Instant::now() + Duration::from_secs(3600));
        Ok(token)
    }
}
